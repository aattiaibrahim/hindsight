//! Desktop Duplication of one monitor: how OBS captures a display unless it can't.
//! Windows never draws its yellow "being captured" border for it (Windows Graphics
//! Capture, capture.rs, does on some PCs even when told not to).
//!
//! There's no thread: whoever uses the picture calls `refresh`, which takes the newest
//! one Windows has. Windows allows one duplication of a monitor per program, so the
//! recorder and the preview share it.
//!
//! The mouse pointer isn't in the picture: it's drawn on top here, on the GPU.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_ACCESSDENIED, HANDLE};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::blend::{Blend, Blender};
use super::capture::Latest;
use super::gpu::{self, Gpu};

/// Losing the picture this often, this fast, means it doesn't work on this PC right now:
/// capture the other way for now. Fewer is fine: it's back within a frame or two, and the
/// other way can show a yellow border.
const MAX_LOSSES: usize = 60;
const LOSS_WINDOW: Duration = Duration::from_secs(60);
/// How long to keep trying to get it back before doing the same.
const GIVE_UP_AFTER: Duration = Duration::from_secs(10);
const TRY_AGAIN: Duration = Duration::from_millis(100);
/// How long to try for the first one: a screen that's just changing says no for a moment.
const OPEN_WITHIN: Duration = Duration::from_secs(2);

static GIVEN_UP: AtomicBool = AtomicBool::new(false);
static OPEN: Mutex<Vec<Weak<Duplication>>> = Mutex::new(Vec::new());

/// Times Windows took the picture away during this run.
static LOSSES: AtomicU64 = AtomicU64::new(0);

pub fn losses() -> u64 {
    LOSSES.load(Ordering::Relaxed)
}

/// It stopped working or showed a wrong picture: use Windows Graphics Capture, until
/// the game is over (comeback.rs). Not remembered past a restart of Hindsight.
pub fn given_up() -> bool {
    GIVEN_UP.load(Ordering::Relaxed)
}

/// Try it again from now on.
pub fn forgive() {
    GIVEN_UP.store(false, Ordering::Relaxed);
}

pub struct Duplication {
    monitor: String,
    pub gpu: Gpu,
    /// The same texture as `latest`'s, for the preview's own device.
    shared: usize,
    pub latest: Arc<Mutex<Latest>>,
    pub arrived: Arc<Condvar>,
    target: ID3D11RenderTargetView,
    cursor: AtomicBool,
    ended: AtomicBool,
    state: Mutex<State>,
}

struct State {
    dup: Option<IDXGIOutputDuplication>,
    refreshed: Instant,
    /// Whether the desktop itself has arrived yet (not just a pointer move).
    pictured: bool,
    pointer: Pointer,
    blender: Option<Blender>,
    losses: Vec<Instant>,
    lost_at: Option<Instant>,
    try_at: Instant,
    /// Started again at this time, and nothing new has come since.
    waiting: Option<Instant>,
}

#[derive(Default)]
struct Pointer {
    visible: bool,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    /// What's drawn over the screen, and what inverts the screen under it.
    normal: Option<ID3D11ShaderResourceView>,
    invert: Option<ID3D11ShaderResourceView>,
}

impl Duplication {
    /// Share the monitor's duplication, or start one. An error means: capture another way.
    pub fn open(monitor: &str, cursor: bool) -> Result<Arc<Duplication>, String> {
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|d| d.strong_count() > 0);
        if let Some(d) = open.iter().filter_map(Weak::upgrade).find(|d| d.monitor == monitor && !d.ended.load(Ordering::Relaxed)) {
            d.cursor.store(cursor, Ordering::Relaxed);
            return Ok(d);
        }
        let (adapter, _, name) = gpu::find_output(monitor).ok_or("Monitor not found on any GPU")?;
        let gpu = Gpu::new(&adapter, name).map_err(|e| format!("GPU: {e}"))?;
        let first = Instant::now();
        let (dup, width, height) = loop {
            match duplicate(&gpu, monitor) {
                Ok(d) => break d,
                // This one can't change its mind (a screen turned on its side).
                Err(e) if e.code() == DXGI_ERROR_UNSUPPORTED || first.elapsed() > OPEN_WITHIN => return Err(e.to_string()),
                Err(_) => std::thread::sleep(TRY_AGAIN),
            }
        };
        let make = || -> windows::core::Result<_> {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
            };
            let (mut t, mut rtv) = (None, None);
            unsafe {
                gpu.device.CreateTexture2D(&desc, None, Some(&mut t))?;
                let t: ID3D11Texture2D = t.unwrap();
                gpu.device.CreateRenderTargetView(&t, None, Some(&mut rtv))?;
                let shared = t.cast::<IDXGIResource>()?.GetSharedHandle()?;
                Ok((t, rtv.unwrap(), shared.0 as usize))
            }
        };
        let (texture, target, shared) = make().map_err(|e| e.to_string())?;
        let now = Instant::now();
        let d = Arc::new(Duplication {
            monitor: monitor.to_string(),
            gpu,
            shared,
            latest: Arc::new(Mutex::new(Latest { texture, width, height, captured_at: None, frames: 0, pictures: 0, size_changed: false })),
            arrived: Arc::new(Condvar::new()),
            target,
            cursor: AtomicBool::new(cursor),
            ended: AtomicBool::new(false),
            state: Mutex::new(State {
                dup: Some(dup),
                refreshed: now,
                pictured: false,
                pointer: Pointer::default(),
                blender: None,
                losses: Vec::new(),
                lost_at: None,
                try_at: now,
                waiting: None,
            }),
        });
        open.push(Arc::downgrade(&d));
        drop(open);
        // The first picture comes right away, unless the screen is off.
        let until = Instant::now() + Duration::from_millis(500);
        while d.latest.lock().unwrap_or_else(|e| e.into_inner()).frames == 0 && Instant::now() < until {
            d.refresh();
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(d)
    }

    /// `latest`'s texture, opened on another device of the same GPU.
    pub fn texture_on(&self, other: &Gpu) -> windows::core::Result<ID3D11Texture2D> {
        let mut t: Option<ID3D11Texture2D> = None;
        unsafe { other.device.OpenSharedResource(HANDLE(self.shared as *mut _), &mut t)? };
        t.ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))
    }

    /// For the preview: is nobody else (the recorder) keeping the picture fresh?
    pub fn stale(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).refreshed.elapsed() > Duration::from_millis(20)
    }

    /// Take the newest picture, if there's a new one. Never waits for one.
    pub fn refresh(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.refreshed = Instant::now();
        if self.ended.load(Ordering::Relaxed) {
            return;
        }
        if st.dup.is_none() && !self.start_again(&mut st) {
            return;
        }
        let Some(dup) = st.dup.clone() else { return };
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        match unsafe { dup.AcquireNextFrame(0, &mut info, &mut res) } {
            Ok(()) => {
                let taken = self.take(&mut st, &dup, &info, res);
                let released = unsafe { dup.ReleaseFrame() };
                drop(dup);
                if let Err(e) = taken.and(released) {
                    self.lost(&mut st, &e);
                }
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
            Err(e) => {
                drop(dup);
                self.lost(&mut st, &e);
            }
        }
    }

    fn take(&self, st: &mut State, dup: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO, res: Option<IDXGIResource>) -> windows::core::Result<()> {
        if info.LastMouseUpdateTime != 0 {
            st.pointer.visible = info.PointerPosition.Visible.as_bool();
            if st.pointer.visible {
                st.pointer.x = info.PointerPosition.Position.x;
                st.pointer.y = info.PointerPosition.Position.y;
            }
        }
        if info.PointerShapeBufferSize > 0 {
            self.take_pointer(&mut st.pointer, dup, info.PointerShapeBufferSize)?;
        }
        // Before the desktop's first update, the picture can be black.
        if info.LastPresentTime != 0 {
            st.pictured = true;
            if let Some(t) = st.waiting.take()
                && t.elapsed() > Duration::from_secs(1)
            {
                crate::diag::event(&format!("screen capture: the first new picture came {:.1} s after starting again", t.elapsed().as_secs_f64()));
            }
        }
        let cursor = self.cursor.load(Ordering::Relaxed);
        if !st.pictured || (info.LastPresentTime == 0 && !cursor) {
            return Ok(());
        }
        let Some(res) = res else { return Ok(()) };
        let tex: ID3D11Texture2D = res.cast()?;
        if cursor && st.pointer.visible && st.blender.is_none() {
            st.blender = Some(Blender::new(&self.gpu)?);
        }
        let mut latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        {
            // As one step: the recorder and the preview can both draw on this device.
            let _turn = self.gpu.turn();
            unsafe { self.gpu.context.CopyResource(&latest.texture, &tex) };
            if cursor
                && st.pointer.visible
                && let Some(b) = &st.blender
            {
                let p = &st.pointer;
                let at = (p.x as f32, p.y as f32, p.w as f32, p.h as f32);
                if let Some(v) = &p.normal {
                    b.draw(&self.gpu, &self.target, v, at, Blend::Alpha);
                }
                if let Some(v) = &p.invert {
                    b.draw(&self.gpu, &self.target, v, at, Blend::Invert);
                }
            }
            // So the preview's device sees it too.
            unsafe { self.gpu.context.Flush() };
        }
        latest.captured_at = Some(Instant::now());
        latest.frames += 1;
        latest.pictures += (info.LastPresentTime != 0) as u64;
        self.arrived.notify_all();
        Ok(())
    }

    fn take_pointer(&self, p: &mut Pointer, dup: &IDXGIOutputDuplication, size: u32) -> windows::core::Result<()> {
        let mut buf = vec![0u8; size as usize];
        let mut need = 0;
        let mut info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
        unsafe { dup.GetFramePointerShape(size, buf.as_mut_ptr().cast(), &mut need, &mut info)? };
        let Some(pic) = pointer_picture(info.Type, info.Width, info.Height, info.Pitch, &buf) else {
            (p.normal, p.invert) = (None, None);
            return Ok(());
        };
        let view = |px: &Option<Vec<u8>>| -> windows::core::Result<Option<ID3D11ShaderResourceView>> {
            let Some(px) = px else { return Ok(None) };
            let t = self.gpu.texture(pic.w, pic.h, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE)?;
            let mut v = None;
            unsafe {
                self.gpu.context.UpdateSubresource(&t, 0, None, px.as_ptr().cast(), pic.w * 4, 0);
                self.gpu.device.CreateShaderResourceView(&t, None, Some(&mut v))?;
            }
            Ok(v)
        };
        (p.normal, p.invert) = (view(&pic.normal)?, view(&pic.invert)?);
        (p.w, p.h) = (pic.w, pic.h);
        Ok(())
    }

    /// Windows took it away: a game went fullscreen, the resolution changed, a
    /// "Do you want to allow" prompt or the lock screen came up. The last picture stays.
    fn lost(&self, st: &mut State, e: &windows::core::Error) {
        let now = Instant::now();
        st.dup = None;
        st.lost_at = Some(now);
        st.try_at = now;
        st.losses.retain(|t| t.elapsed() < LOSS_WINDOW);
        st.losses.push(now);
        LOSSES.fetch_add(1, Ordering::Relaxed);
        crate::diag::event(&format!("screen capture interrupted ({}): starting it again", reason(e)));
        if st.losses.len() >= MAX_LOSSES {
            self.give_up(&format!("interrupted {MAX_LOSSES} times in a minute"));
        }
    }

    /// Maybe it's stuck: let go of the screen and take it again, at the next `refresh`.
    /// The recording goes on meanwhile. It's no loss, so it isn't counted as one.
    pub fn renew(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.dup.take().is_some() {
            (st.try_at, st.lost_at) = (Instant::now(), None);
        }
    }

    fn start_again(&self, st: &mut State) -> bool {
        let now = Instant::now();
        if now < st.try_at {
            return false;
        }
        st.try_at = now + TRY_AGAIN;
        match duplicate(&self.gpu, &self.monitor) {
            Ok((dup, w, h)) => {
                let same = {
                    let l = self.latest.lock().unwrap_or_else(|e| e.into_inner());
                    (l.width, l.height) == (w, h)
                };
                if !same {
                    crate::diag::event(&format!("the screen is {w}x{h} now: capture starts over"));
                    drop(dup); // before the next one starts
                    self.end();
                    return false;
                }
                st.dup = Some(dup);
                if let Some(t) = st.lost_at.take() {
                    crate::diag::event(&format!("screen capture is back after {:.1} s", t.elapsed().as_secs_f64()));
                }
                st.waiting = Some(now);
                st.pictured = false;
                true
            }
            // The lock screen or an administrator prompt: no program may look. Wait it out.
            Err(e) if [E_ACCESSDENIED, DXGI_ERROR_SESSION_DISCONNECTED].contains(&e.code()) => {
                st.lost_at = Some(now);
                st.try_at = now + TRY_AGAIN * 3;
                false
            }
            Err(e) => {
                // (After `renew` this is the first sign of trouble.)
                if st.lost_at.get_or_insert(now).elapsed() > GIVE_UP_AFTER {
                    self.give_up(&e.to_string());
                }
                false
            }
        }
    }

    fn give_up(&self, why: &str) {
        crate::diag::event(&format!("Desktop Duplication doesn't hold on this PC ({why}): using Windows Graphics Capture until the game is over"));
        GIVEN_UP.store(true, Ordering::Relaxed);
        self.end();
    }

    /// It was showing something else than the screen (watch.rs found out): capture the
    /// other way from now on.
    pub fn wrong(&self, why: &str) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.ended.load(Ordering::Relaxed) {
            return;
        }
        st.dup = None; // let go of the screen
        // Given up first: whoever sees the end starts over right away.
        GIVEN_UP.store(true, Ordering::Relaxed);
        super::capture::end_wrong(&self.latest);
        self.give_up(why);
    }

    /// Nothing more comes from this one: its users start over.
    fn end(&self) {
        self.ended.store(true, Ordering::Relaxed);
        self.latest.lock().unwrap_or_else(|e| e.into_inner()).size_changed = true;
        self.arrived.notify_all();
    }
}

/// What the error means, as Windows' own text misleads ("the keyed mutex was abandoned").
fn reason(e: &windows::core::Error) -> String {
    if e.code() == DXGI_ERROR_ACCESS_LOST {
        return "0x887A0026: a program took or left the whole screen, or the screen's mode changed".into();
    }
    e.to_string()
}

/// Start duplicating `monitor` on the GPU it's connected to. Also its size.
fn duplicate(gpu: &Gpu, monitor: &str) -> windows::core::Result<(IDXGIOutputDuplication, u32, u32)> {
    let fail = |code| windows::core::Error::from_hresult(code);
    let output = gpu::output_named(monitor).ok_or_else(|| fail(DXGI_ERROR_NOT_FOUND))?;
    let dup = unsafe { output.cast::<IDXGIOutput1>()?.DuplicateOutput(&gpu.device)? };
    let d = unsafe { dup.GetDesc() };
    // A turned screen arrives unturned; Windows Graphics Capture turns it.
    if ![DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_MODE_ROTATION_IDENTITY].contains(&d.Rotation) || d.ModeDesc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
        return Err(fail(DXGI_ERROR_UNSUPPORTED));
    }
    Ok((dup, d.ModeDesc.Width, d.ModeDesc.Height))
}

struct PointerPicture {
    w: u32,
    h: u32,
    /// BGRA, drawn by its transparency.
    normal: Option<Vec<u8>>,
    /// White where the screen under it inverts.
    invert: Option<Vec<u8>>,
}

/// Windows' three kinds of mouse pointer as pictures to draw.
fn pointer_picture(kind: u32, w: u32, h: u32, pitch: u32, buf: &[u8]) -> Option<PointerPicture> {
    let mono = kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32;
    let masked = kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 as u32;
    // Black and white ones hold two masks, one above the other.
    let rows = if mono { h / 2 } else { h };
    let row_bytes = if mono { w.div_ceil(8) } else { w * 4 };
    if w == 0 || rows == 0 || pitch < row_bytes || buf.len() < pitch as usize * (h as usize - 1) + row_bytes as usize {
        return None;
    }
    let n = (w * rows * 4) as usize;
    let (mut normal, mut invert) = (vec![0u8; n], vec![0u8; n]);
    let (mut any_normal, mut any_invert) = (false, false);
    for y in 0..rows as usize {
        for x in 0..w as usize {
            let out = (y * w as usize + x) * 4;
            let (over, flip): ([u8; 4], [u8; 4]) = if mono {
                let bit = |row: usize| buf[row * pitch as usize + x / 8] & (0x80 >> (x % 8)) != 0;
                match (bit(y), bit(y + rows as usize)) {
                    (false, false) => ([0, 0, 0, 255], [0; 4]),
                    (false, true) => ([255; 4], [0; 4]),
                    (true, false) => ([0; 4], [0; 4]),
                    (true, true) => ([0; 4], [255; 4]),
                }
            } else {
                let i = y * pitch as usize + x * 4;
                let [b, g, r, a] = [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]];
                match (masked, a) {
                    (false, _) => ([b, g, r, a], [0; 4]),
                    (true, 0) => ([b, g, r, 255], [0; 4]),
                    (true, _) => ([0; 4], [b, g, r, 255]),
                }
            };
            any_normal |= over[3] != 0;
            any_invert |= flip[..3] != [0; 3];
            normal[out..out + 4].copy_from_slice(&over);
            invert[out..out + 4].copy_from_slice(&flip);
        }
    }
    Some(PointerPicture { w, h: rows, normal: any_normal.then_some(normal), invert: any_invert.then_some(invert) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_and_white_pointers() {
        // One row of 8: black, white, see-through, inverting, then see-through.
        let buf = [0b0011_1111u8, 0b0101_0000];
        let p = pointer_picture(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32, 8, 2, 1, &buf).unwrap();
        assert_eq!((p.w, p.h), (8, 1));
        let (n, i) = (p.normal.unwrap(), p.invert.unwrap());
        assert_eq!(n[..16], [0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(i[..16], [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255]);
        assert!(i[16..].iter().all(|b| *b == 0));
    }

    /// Starting again on every real screen, also a still one: how long until the picture
    /// is back, and that it counts as no loss. Never while a game is open.
    /// cargo test --lib renew_live -- --ignored --nocapture
    #[test]
    #[ignore = "needs an interactive Windows desktop"]
    fn renew_live() {
        for m in crate::monitors::list() {
            let d = match Duplication::open(&m.name, true) {
                Ok(d) => d,
                Err(e) => {
                    println!("{}: {e}", m.name);
                    continue;
                }
            };
            let pictures = || d.latest.lock().unwrap().pictures;
            let before = losses();
            let mut took = Vec::new();
            for _ in 0..10 {
                for _ in 0..30 {
                    d.refresh();
                    std::thread::sleep(Duration::from_millis(16));
                }
                d.renew();
                let (had, t) = (pictures(), Instant::now());
                let mut longest = Duration::ZERO;
                while pictures() == had && t.elapsed() < Duration::from_secs(3) {
                    let r = Instant::now();
                    d.refresh();
                    longest = longest.max(r.elapsed());
                    std::thread::sleep(Duration::from_millis(1));
                }
                took.push((t.elapsed().as_millis(), longest.as_millis()));
            }
            println!("{}: picture back after (ms, longest refresh ms) {took:?}", m.name);
            assert!(took.iter().all(|t| t.0 < 1000), "{took:?}");
            assert!(losses() == before && !given_up());
        }
    }

    /// The real screen: the same picture as Windows Graphics Capture's, shared by the
    /// recorder and the preview, with its cost per frame. Never run it while a game is open.
    /// cargo test --lib duplication_live -- --ignored --nocapture
    #[test]
    #[ignore = "needs an interactive Windows desktop"]
    fn duplication_live() {
        use super::super::capture::Capture;
        let name = crate::monitors::list().into_iter().find(|m| m.primary).unwrap().name;
        let d = Duplication::open(&name, false).expect("duplication");
        assert!(Arc::ptr_eq(&d, &Duplication::open(&name, false).unwrap()), "one per monitor, shared");
        let start = Instant::now();
        let mut spent = Duration::ZERO;
        while start.elapsed() < Duration::from_secs(5) {
            let t = Instant::now();
            d.refresh();
            spent += t.elapsed();
            std::thread::sleep(Duration::from_micros(16_667).saturating_sub(t.elapsed()));
        }
        let frames = d.latest.lock().unwrap().frames;
        println!("{frames} new pictures in 5 s; {:.2} ms a second spent taking them", spent.as_secs_f64() * 200.0);
        assert!(frames > 0);

        // Opened on another device, as the preview does, next to the other capture method.
        let (adapter, hmon, n) = gpu::find_output(&name).unwrap();
        let g = Gpu::new(&adapter, n).unwrap();
        let other = Capture::start(&g, hmon, false).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        d.refresh();
        std::thread::sleep(Duration::from_millis(50));
        let (w, h, mine) = g.read_bgra(&d.texture_on(&g).unwrap()).unwrap();
        let theirs = g.read_bgra(&other.latest.lock().unwrap().texture).unwrap();
        assert_eq!((w, h), (theirs.0, theirs.1));
        let differ = mine.chunks(4).zip(theirs.2.chunks(4)).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 8)).count();
        let share = differ as f64 / (w * h) as f64 * 100.0;
        println!("{w}x{h}: {share:.2}% of pixels differ from Windows Graphics Capture");
        assert!(mine.chunks(4).any(|p| p[..3] != [0; 3]), "black picture");
        assert!(share < 20.0, "a different picture");
        drop(other);
        drop(d);
        // Let go completely, so it can start again.
        let d = Duplication::open(&name, true).expect("started again");

        // Windows takes it away (a game going fullscreen): it comes back by itself.
        let before = d.latest.lock().unwrap().frames;
        d.lost(&mut d.state.lock().unwrap(), &windows::core::Error::from_hresult(DXGI_ERROR_ACCESS_LOST));
        let t = Instant::now();
        while d.latest.lock().unwrap().frames == before && t.elapsed() < Duration::from_secs(3) {
            d.refresh();
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("back {:?} after an interruption", t.elapsed());
        assert!(d.latest.lock().unwrap().frames > before && !given_up());

        // With the pointer drawn by us, next to Windows drawing it.
        let other = Capture::start(&g, hmon, true).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let mut real = windows::Win32::UI::WindowsAndMessaging::CURSORINFO { cbSize: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::CURSORINFO>() as u32, ..Default::default() };
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorInfo(&mut real).unwrap() };
        println!("the real pointer is at {:?} (flags {})", real.ptScreenPos, real.flags.0);
        d.refresh();
        std::thread::sleep(Duration::from_millis(50));
        let mine = g.read_bgra(&d.texture_on(&g).unwrap()).unwrap().2;
        let theirs = g.read_bgra(&other.latest.lock().unwrap().texture).unwrap().2;
        let (px, py, pw, ph, seen) = {
            let s = d.state.lock().unwrap();
            (s.pointer.x, s.pointer.y, s.pointer.w as i32, s.pointer.h as i32, s.pointer.visible)
        };
        let (mut all, mut off) = (0, 0);
        for y in py.max(0)..(py + ph).min(h as i32) {
            for x in px.max(0)..(px + pw).min(w as i32) {
                let i = (y as usize * w as usize + x as usize) * 4;
                all += 1;
                off += (0..3).any(|c| mine[i + c].abs_diff(theirs[i + c]) > 24) as i32;
            }
        }
        println!("pointer {pw}x{ph} at {px},{py} (shown: {seen}): {off} of {all} pixels differ from Windows' own");
        drop(other);

        // The preview shows the recorder's picture while it records.
        crate::ffmpeg::init(None);
        let m = crate::monitors::list().into_iter().find(|m| m.primary).unwrap();
        let s = crate::settings::Settings { buffer_seconds: 10, desktop_audio: false, mic_enabled: false, ..Default::default() };
        drop(d);
        let p = super::super::pipeline::Pipeline::start(&s, &m, 1280, 720, "t".into()).expect("recorder");
        let t = Instant::now();
        let mut shown = 0;
        while t.elapsed() < Duration::from_secs(3) {
            shown += !super::super::preview::frame(name.clone(), None, true).expect("preview").is_empty() as i32;
            std::thread::sleep(Duration::from_millis(10));
        }
        let recorded = p.buffers.video.lock().unwrap().packets.len();
        println!("recording and previewing for 3 s: {recorded} frames recorded, {shown} previewed");
        assert!(p.failed().is_none(), "{:?}", p.failed());
        assert!(shown > 0 && recorded > 165, "recorder slowed down");
    }

    #[test]
    fn colour_pointers_and_broken_ones() {
        let buf = [1, 2, 3, 128, 9, 9, 9, 255];
        let c = pointer_picture(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0 as u32, 2, 1, 8, &buf).unwrap();
        assert_eq!(c.normal.unwrap(), buf);
        assert!(c.invert.is_none());
        let m = pointer_picture(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 as u32, 2, 1, 8, &[1, 2, 3, 0, 255, 255, 255, 255]).unwrap();
        assert_eq!(m.normal.unwrap(), [1, 2, 3, 255, 0, 0, 0, 0]);
        assert_eq!(m.invert.unwrap(), [0, 0, 0, 0, 255, 255, 255, 255]);
        assert!(pointer_picture(2, 2, 2, 8, &buf).is_none(), "shorter than it says");
        assert!(pointer_picture(1, 8, 1, 1, &[0]).is_none(), "one mask instead of two");
    }
}
