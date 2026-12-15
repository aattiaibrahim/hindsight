//! Capturing one monitor or app window. A monitor is captured by Desktop Duplication
//! (duplication.rs), as OBS does, or by Windows Graphics Capture where that can't
//! (a turned screen, a driver that keeps losing it); a window always by the latter.
//! Each new frame is copied (GPU to GPU) into `latest`, stamped with the time
//! it was captured on the shared high-precision clock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus;
use windows::Win32::Graphics::Direct3D11::{D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, Result, factory};

use super::duplication::{self, Duplication};
use super::gpu::{self, Gpu};

/// What Windows said about hiding its border, for the diagnostics report.
static METHOD: Mutex<String> = Mutex::new(String::new());
static PERMISSION: Mutex<String> = Mutex::new(String::new());
static BORDER: Mutex<String> = Mutex::new(String::new());
/// Whether the recorded screen has HDR on, and how its picture is converted (hdr.rs).
static HDR: Mutex<String> = Mutex::new(String::new());

/// For the diagnostics report: HDR on the recorded screen, and what's done about it.
pub fn hdr_report() -> String {
    let h = HDR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if h.is_empty() { "not known (Desktop Duplication: HDR off)".into() } else { h }
}

fn note(slot: &Mutex<String>, text: String) {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = text;
}

/// How the screen is being captured, for the diagnostics.
pub fn method() -> String {
    let m = METHOD.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if m.is_empty() { "not capturing".into() } else { m }
}

/// The recorder's screen capture is Windows Graphics Capture, the backup.
static BACKUP: AtomicBool = AtomicBool::new(false);

pub fn on_backup() -> bool {
    BACKUP.load(Ordering::Relaxed)
}

/// The last capture ended because it showed something else than the screen (watch.rs).
static WRONG: AtomicBool = AtomicBool::new(false);

/// This capture shows something else than the screen: its users start over.
pub fn end_wrong(latest: &Mutex<Latest>) {
    WRONG.store(true, Ordering::Relaxed);
    latest.lock().unwrap_or_else(|e| e.into_inner()).size_changed = true;
}

/// For the diagnostics report: did Windows let this run capture without the border?
/// "off" is only what Windows answered: a border can still be on the screen.
pub fn border_report() -> String {
    let read = |slot: &Mutex<String>| {
        let s = slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if s.is_empty() { "not asked".to_string() } else { s }
    };
    format!(
        "capture method {}; permission {}; Hindsight's own border {}; Windows setting: all apps {}, desktop apps {}",
        read(&METHOD),
        read(&PERMISSION),
        read(&BORDER),
        border_setting(""),
        border_setting(r"\NonPackaged")
    )
}

/// Windows Settings > Privacy & security > Screenshot borders ("Allow" or "Deny").
fn border_setting(who: &str) -> String {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HSTRING, w};
    let path = format!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\graphicsCaptureWithoutBorder{who}");
    let mut buf = [0u16; 32];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), w!("Value"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
    if r.is_err() {
        return "not set".into();
    }
    String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1).min(buf.len())])
}

/// Asks Windows (once per run) to let Hindsight capture without the yellow border:
/// Windows 11 can ignore `SetIsBorderRequired(false)` from an app that never asked.
/// On its own thread with a time limit, so a slow answer can't hold up the recorder.
fn ask_borderless() {
    static ASKED: OnceLock<()> = OnceLock::new();
    ASKED.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless).and_then(|op| op.get()));
        });
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(AppCapabilityAccessStatus::Allowed)) => note(&PERMISSION, "allowed".into()),
            Ok(Ok(status)) => {
                note(&PERMISSION, format!("refused (status {})", status.0));
                crate::log!("[rewind] Windows didn't allow capture without its yellow border (status {})", status.0)
            }
            // Windows 10 has no such permission (and always draws the border).
            Ok(Err(e)) => {
                note(&PERMISSION, format!("couldn't be asked for ({e})"));
                crate::log!("[rewind] couldn't ask Windows for capture without its yellow border: {e}")
            }
            Err(_) => {
                note(&PERMISSION, "not answered".into());
                crate::log!("[rewind] Windows didn't answer about capture without its yellow border")
            }
        }
    });
}

pub struct Latest {
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    /// When the newest frame was captured, and how many have arrived.
    pub captured_at: Option<Instant>,
    pub frames: u64,
    /// Of those, the ones where the screen itself changed (not just the mouse pointer).
    pub pictures: u64,
    /// The monitor changed size (resolution change): capture must restart.
    pub size_changed: bool,
}

pub struct Capture {
    source: Source,
    pub latest: Arc<Mutex<Latest>>,
    pub arrived: Arc<Condvar>,
}

enum Source {
    Duplication(Arc<Duplication>),
    Graphics { _item: GraphicsCaptureItem, pool: Direct3D11CaptureFramePool, session: GraphicsCaptureSession },
}

impl Capture {
    /// Capture a monitor for recording, and the GPU it's on.
    pub fn open_screen(monitor: &str, cursor: bool) -> std::result::Result<(Gpu, Capture), String> {
        if let Some(d) = Self::duplicated(monitor, cursor) {
            BACKUP.store(false, Ordering::Relaxed);
            return Ok((d.gpu.clone(), Self::of(d)));
        }
        let (adapter, hmon, name) = gpu::find_output(monitor).ok_or("Monitor not found on any GPU")?;
        let g = Gpu::new(&adapter, name).map_err(|e| format!("GPU: {e}"))?;
        let cap = Self::start(&g, hmon, cursor).map_err(|e| format!("Screen capture: {e}"))?;
        BACKUP.store(true, Ordering::Relaxed);
        Ok((g, cap))
    }

    fn duplicated(monitor: &str, cursor: bool) -> Option<Arc<Duplication>> {
        if duplication::given_up() {
            return None;
        }
        // To compare the two methods by hand.
        #[cfg(test)]
        if std::env::var_os("HINDSIGHT_TEST_WGC").is_some() {
            return None;
        }
        match Duplication::open(monitor, cursor) {
            Ok(d) => {
                note(&METHOD, "Desktop Duplication (never has a border)".into());
                Some(d)
            }
            Err(e) => {
                crate::diag::event(&format!("this screen can't be captured by Desktop Duplication ({e}): using Windows Graphics Capture"));
                None
            }
        }
    }

    fn of(d: Arc<Duplication>) -> Capture {
        Capture { latest: d.latest.clone(), arrived: d.arrived.clone(), source: Source::Duplication(d) }
    }

    /// Bring `latest` up to date (Windows Graphics Capture does that by itself).
    pub fn refresh(&self) {
        if let Source::Duplication(d) = &self.source {
            d.refresh();
        }
    }

    /// Wait up to `most` for a frame after number `seen`.
    pub fn wait_newer(&self, seen: u64, most: Duration) {
        let until = Instant::now() + most;
        loop {
            let mut step = until.saturating_duration_since(Instant::now());
            if let Source::Duplication(d) = &self.source {
                // The recorder keeps it fresh; without one, it's up to the preview.
                if d.stale() {
                    d.refresh();
                }
                step = step.min(Duration::from_millis(4));
            }
            let l = self.latest.lock().unwrap_or_else(|e| e.into_inner());
            if l.frames != seen || l.size_changed || step.is_zero() {
                return;
            }
            drop(self.arrived.wait_timeout(l, step));
        }
    }

    /// `latest`'s texture for use on `gpu`.
    pub fn texture_on(&self, gpu: &Gpu) -> Result<ID3D11Texture2D> {
        match &self.source {
            Source::Duplication(d) => d.texture_on(gpu),
            Source::Graphics { .. } => Ok(self.latest.lock().unwrap_or_else(|e| e.into_inner()).texture.clone()),
        }
    }

    /// What watch.rs needs to check this capture.
    pub fn watched(&self, monitor: &str, fps: u32) -> super::watch::Watched {
        super::watch::Watched {
            monitor: monitor.to_string(),
            fps,
            latest: Arc::downgrade(&self.latest),
            duplication: match &self.source {
                Source::Duplication(d) => Some(Arc::downgrade(d)),
                Source::Graphics { .. } => None,
            },
        }
    }

    /// Why `size_changed` was set.
    pub fn why_ended(&self) -> &'static str {
        if WRONG.swap(false, Ordering::Relaxed) {
            return "Windows gave an old picture instead of your game, so Hindsight started capture again another way.";
        }
        match &self.source {
            Source::Duplication(_) if duplication::given_up() => "Windows kept interrupting screen capture, so Hindsight captures another way now.",
            _ => "The screen resolution changed.",
        }
    }

    pub fn start(gpu: &Gpu, monitor: HMONITOR, cursor: bool) -> Result<Capture> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor)? };
        Self::start_item(gpu, item, cursor, false, super::hdr::white_of_monitor(monitor))
    }

    /// A short second look at a monitor, next to the recorder's own capture (watch.rs).
    pub fn start_second(gpu: &Gpu, monitor: HMONITOR) -> Result<Capture> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor)? };
        Self::start_item(gpu, item, false, true, super::hdr::white_of_monitor(monitor))
    }

    pub fn start_window(gpu: &Gpu, window: super::window::WindowId, cursor: bool) -> Result<Capture> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        if window.dimensions().is_none() {
            return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
        }
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(window.hwnd())? };
        Self::start_item(gpu, item, cursor, false, super::hdr::white_of_window(window.hwnd()))
    }

    /// `gpu` is the preview's own device: reading its picture back never holds up the recorder.
    pub fn start_preview(gpu: &Gpu, name: &str, monitor: HMONITOR, window: Option<super::window::WindowId>, cursor: bool) -> Result<Capture> {
        if window.is_none()
            && let Some(d) = Self::duplicated(name, cursor)
        {
            return Ok(Self::of(d));
        }
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe {
            match window {
                Some(id) => interop.CreateForWindow(id.hwnd())?,
                None => interop.CreateForMonitor(monitor)?,
            }
        };
        let hdr = match window {
            Some(id) => super::hdr::white_of_window(id.hwnd()),
            None => super::hdr::white_of_monitor(monitor),
        };
        Self::start_item(gpu, item, cursor, true, hdr)
    }

    /// `hdr`: the screen has HDR on, with this SDR white (hdr.rs): its frames are taken
    /// in 16 bits and turned into the normal picture instead of copied.
    fn start_item(gpu: &Gpu, item: GraphicsCaptureItem, cursor: bool, preview: bool, hdr: Option<f32>) -> Result<Capture> {
        let size = item.Size()?;
        if size.Width <= 0 || size.Height <= 0 {
            return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
        }
        let (w, h) = (size.Width as u32, size.Height as u32);
        // Before the session is made, so it's made with the permission already given: a PC
        // on 23H2 kept its border although Windows said yes and took the setting.
        ask_borderless();

        let dxgi: IDXGIDevice = gpu.device.cast()?;
        let winrt_device: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        // An HDR screen: its frames as they are, turned into the normal picture below.
        let tone = hdr.and_then(|white| match super::hdr::ToneMap::new(gpu, white) {
            Ok(t) => Some(t),
            Err(e) => {
                crate::log!("[rewind] HDR screen, but its picture can't be converted ({e}): recording it as Windows gives it");
                None
            }
        });
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            if tone.is_some() { DirectXPixelFormat::R16G16B16A16Float } else { DirectXPixelFormat::B8G8R8A8UIntNormalized },
            2,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        if preview {
            // Leave headroom above 60 Hz so capture and WebView paint can run
            // on separate clocks. Windows versions without this setting use
            // their built-in interval. It only applies to the visible preview.
            let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 100_000 });
        }
        let _ = session.SetIsCursorCaptureEnabled(cursor);
        // No yellow "being captured" border (Windows 11).
        if let Err(e) = session.SetIsBorderRequired(false) {
            crate::log!("[rewind] Windows kept its yellow capture border: {e}");
        }
        note(&BORDER, match session.IsBorderRequired() {
            Ok(false) => "off".into(),
            Ok(true) => "on".into(),
            Err(e) => format!("unknown ({e})"),
        });

        // The video processor needs its input to be render-target capable.
        let texture = gpu.texture(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET)?;
        let tone = match tone {
            Some(t) => {
                let mut rtv = None;
                unsafe { gpu.device.CreateRenderTargetView(&texture, None, Some(&mut rtv))? };
                if !preview {
                    note(&HDR, format!("on: converted to normal colours (SDR white {:.0} nits)", t.white * 80.0));
                }
                rtv.map(|rtv| (t, rtv, gpu.clone()))
            }
            None => {
                if !preview {
                    note(&HDR, "off".into());
                }
                None
            }
        };
        let latest = Arc::new(Mutex::new(Latest { texture, width: w, height: h, captured_at: None, frames: 0, pictures: 0, size_changed: false }));

        let arrived = Arc::new(Condvar::new());
        let signal = arrived.clone();
        let ctx = gpu.context.clone();
        let l = latest.clone();
        pool.FrameArrived(&TypedEventHandler::new(move |sender: windows::core::Ref<Direct3D11CaptureFramePool>, _| {
            let Some(pool) = sender.as_ref() else { return Ok(()) };
            let frame = pool.TryGetNextFrame()?;
            let now = Instant::now();
            let content = frame.ContentSize()?;
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let tex: ID3D11Texture2D = unsafe { access.GetInterface()? };
            let mut latest = l.lock().unwrap_or_else(|e| e.into_inner());
            if content.Width as u32 != latest.width || content.Height as u32 != latest.height {
                latest.size_changed = true;
                return Ok(());
            }
            match &tone {
                Some((t, rtv, g)) => {
                    let _turn = g.turn();
                    t.draw(g, &tex, rtv, w, h)?;
                }
                None => unsafe { ctx.CopyResource(&latest.texture, &tex) },
            }
            latest.captured_at = Some(now);
            latest.frames += 1;
            latest.pictures += 1;
            signal.notify_all();
            Ok(())
        }))?;
        session.StartCapture()?;
        if !preview {
            note(&METHOD, "Windows Graphics Capture".into());
        }
        Ok(Capture { source: Source::Graphics { _item: item, pool, session }, latest, arrived })
    }
}

#[cfg(test)]
mod border_tests {
    use super::*;

    #[test]
    fn the_report_reads_windows_setting() {
        let r = border_report();
        println!("{r}");
        assert!(r.contains("desktop apps Allow") || r.contains("desktop apps Deny") || r.contains("desktop apps not set"), "{r}");
    }

    /// Asks the real Windows: run by hand (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn windows_allows_capture_without_the_border() {
        let status = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless).and_then(|op| op.get());
        println!("borderless access: {status:?}");
        let name = crate::monitors::list().into_iter().find(|m| m.primary).expect("a screen").name;
        let (adapter, hmon, adapter_name) = crate::native::gpu::find_output(&name).expect("output");
        let gpu = Gpu::new(&adapter, adapter_name).unwrap();
        let cap = Capture::start(&gpu, hmon, true).unwrap();
        let Source::Graphics { session, .. } = &cap.source else { panic!("start() is always Windows Graphics Capture") };
        println!("border required: {:?}", session.IsBorderRequired());
        assert!(!session.IsBorderRequired().unwrap());
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Source::Graphics { pool, session, .. } = &self.source {
            let _ = session.Close();
            let _ = pool.Close();
        }
    }
}
