//! One leased preview of the screen or an app window. Scale on the GPU before readback.
use super::{
    capture::Capture,
    gpu::{self, Converter, Gpu},
    window::WindowId,
};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

static ACTIVE: Mutex<Option<Preview>> = Mutex::new(None);

struct Preview {
    source: (String, Option<WindowId>, bool),
    capture: Capture,
    /// The captured frame, on this preview's own device.
    input: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    gpu: Gpu,
    scale: Converter,
    output: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    staging: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    requested: Instant,
    frame: u64,
}

impl Preview {
    fn open(source: (String, Option<WindowId>, bool)) -> Result<Self, String> {
        let (adapter, monitor, label) = gpu::find_output(&source.0).ok_or("Monitor not found")?;
        let gpu = Gpu::new(&adapter, label).map_err(|e| e.to_string())?;
        let capture = Capture::start_preview(&gpu, &source.0, monitor, source.1, source.2).map_err(|e| e.to_string())?;
        let input = capture.texture_on(&gpu).map_err(|e| e.to_string())?;
        let (width, height) = {
            let frame = capture.latest.lock().unwrap_or_else(|e| e.into_inner());
            (frame.width, frame.height)
        };
        let ratio = (640.0 / width as f64).min(640.0 / height as f64).min(1.0);
        let w = (width as f64 * ratio).round().max(1.0) as u32;
        let h = (height as f64 * ratio).round().max(1.0) as u32;
        let scale = Converter::preview(&gpu, width, height, w, h).map_err(|e| e.to_string())?;
        let output = gpu
            .texture(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET)
            .map_err(|e| e.to_string())?;
        let staging = gpu.bgra_staging(&output).map_err(|e| e.to_string())?;
        Ok(Self {
            source,
            capture,
            input,
            gpu,
            scale,
            output,
            staging,
            requested: Instant::now(),
            frame: 0,
        })
    }
}

pub fn frame(monitor: String, window: Option<WindowId>, cursor: bool) -> Result<Vec<u8>, String> {
    let mut slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if window.is_some_and(|w| w.dimensions().is_none()) {
        *slot = None;
        return Err("Restore the selected app window, or choose another source.".into());
    }
    let source = (monitor, window, cursor);
    let cleanup_needed = slot.is_none();
    if slot
        .as_ref()
        .is_none_or(|p| p.source != source || p.capture.latest.lock().unwrap_or_else(|e| e.into_inner()).size_changed)
    {
        *slot = None;
        *slot = Some(Preview::open(source)?);
    }
    if cleanup_needed {
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let mut slot = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
                if slot
                    .as_ref()
                    .is_none_or(|p| p.requested.elapsed() > Duration::from_secs(1))
                {
                    *slot = None;
                    break;
                }
            }
        });
    }
    let preview = slot.as_mut().unwrap();
    preview.requested = Instant::now();
    // Block briefly off the UI thread so the next compositor frame can be
    // delivered as soon as it arrives, without round-trip polling.
    preview.capture.wait_newer(preview.frame, if cfg!(test) { Duration::ZERO } else { Duration::from_millis(24) });
    {
        let latest = preview.capture.latest.lock().unwrap_or_else(|e| e.into_inner());
        if latest.frames == preview.frame {
            return Ok(Vec::new());
        }
        preview
            .scale
            .convert(&preview.input, &preview.output)
            .map_err(|e| e.to_string())?;
        preview.frame = latest.frames;
    }
    let (width, height, mut pixels) = preview
        .gpu
        .read_bgra_staged(&preview.output, &preview.staging)
        .map_err(|e| e.to_string())?;
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let mut out = Vec::with_capacity(8 + pixels.len());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&pixels);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{HINSTANCE, HWND};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    #[test]
    #[ignore = "needs an interactive Windows desktop and NVIDIA GPU"]
    fn real_window_preview_and_recording() {
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        crate::ffmpeg::init(None);
        assert!(!crate::ffmpeg::skip_media_tests(), "FFmpeg is required");
        let hwnd = TestWindow(
            unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!("Hindsight capture test"),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    25,
                    25,
                    800,
                    460,
                    None,
                    None,
                    Some(HINSTANCE::default()),
                    None,
                )
            }
            .expect("open capture test window"),
        );
        let id = WindowId {
            handle: hwnd.0.0 as usize,
            pid: std::process::id(),
        };
        let monitor = crate::monitors::list()
            .into_iter()
            .find(|m| m.primary)
            .expect("display");
        let settings = crate::settings::Settings {
            desktop_audio: false,
            mic_enabled: false,
            fps: 60,
            ..Default::default()
        };
        let pipe = crate::native::pipeline::Pipeline::start_source(
            &settings,
            &monitor,
            640,
            360,
            "window-test".into(),
            Some(id),
        )
        .expect("start recording pipeline");
        let out_dir =
            std::env::temp_dir().join(format!("hindsight-window-test-{}", std::process::id()));
        std::fs::create_dir(&out_dir).unwrap();
        pipe.begin_recording(&out_dir, 0).unwrap();
        let began = Instant::now();
        let mut frames = 0;
        let mut peak_preview_ms = 0.0f64;
        let mut hashes = std::collections::HashSet::new();
        while began.elapsed() < Duration::from_secs(4) {
            use std::hash::{Hash, Hasher};
            let start = Instant::now();
            let caption: Vec<_> = format!("Capture test frame {frames}")
                .encode_utf16()
                .chain([0])
                .collect();
            unsafe {
                SetWindowTextW(hwnd.0, windows::core::PCWSTR(caption.as_ptr())).unwrap();
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
            let data = frame(monitor.name.clone(), Some(id), false).expect("preview frame");
            peak_preview_ms = peak_preview_ms.max(start.elapsed().as_secs_f64() * 1000.0);
            if !data.is_empty() {
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                data.hash(&mut hash);
                hashes.insert(hash.finish());
                assert_eq!(u32::from_le_bytes(data[0..4].try_into().unwrap()), 640);
                frames += 1;
            }
            std::thread::sleep(Duration::from_millis(16).saturating_sub(start.elapsed()));
        }
        pipe.end_recording();
        let failure = pipe.failed();
        drop(pipe);
        drop(hwnd);
        assert!(
            frame(monitor.name, Some(id), false).is_err(),
            "a closed target must not fall back to the screen"
        );
        verify_recording(&out_dir, failure, hashes.len(), frames, peak_preview_ms);
    }

    fn verify_recording(
        out_dir: &std::path::Path,
        failure: Option<String>,
        unique: usize,
        frames: usize,
        peak_ms: f64,
    ) {
        assert!(failure.is_none(), "{failure:?}");
        eprintln!(
            "Window preview: {frames} new frames in 4 s, {unique} distinct, peak loop time {peak_ms:.1} ms."
        );
        assert!(
            frames >= 30 && unique >= 5,
            "expected changing captured window frames"
        );
        crate::native::pipeline::mux_recording_parts(out_dir);
        let file = std::fs::read_dir(out_dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|item| item.path())
            .find(|path| path.extension().is_some_and(|extension| extension == "mkv"))
            .expect("recorded part");
        let probe = crate::library::probe(&file.to_string_lossy()).expect("read app recording");
        assert_eq!((probe.width, probe.height), (640, 360));
        assert!((3.5..=5.0).contains(&probe.duration), "{}", probe.duration);
        eprintln!(
            "App recording: {}x{}, {:.2} seconds.",
            probe.width, probe.height, probe.duration
        );
        let _ = std::fs::remove_dir_all(out_dir);
    }
}
