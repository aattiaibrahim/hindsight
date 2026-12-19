//! Which captures still see a game that has the screen to itself (true exclusive
//! fullscreen)? A test pattern takes the screen for a few seconds and each capture
//! counts the new pictures it gets. Run by hand (it takes over the screen):
//!   cargo test --lib fse_probe -- --ignored --nocapture
//! For true exclusive fullscreen, Windows' fullscreen optimisations must be off for the
//! test program (a compatibility flag on its exe); without it this measures the usual case.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_FLAG, D3D11_SDK_VERSION, D3D11CreateDeviceAndSwapChain, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_MODE_DESC, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH, DXGI_SWAP_EFFECT_DISCARD, DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SetForegroundWindow, WNDCLASSW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use windows::core::w;

use super::capture::{Capture, Latest};
use super::gpu::{self, Gpu};
use super::window::WindowId;

unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// The test pattern: a fullscreen swap chain, a new colour every frame, until `stop`.
/// REWIND_FSE_FLIP=1: instead a borderless window with a flip-model swap chain, the way
/// most games run "fullscreen" today (Windows then flips it straight to the screen).
fn pattern(w: u32, h: u32, ready: mpsc::Sender<usize>, stop: Arc<AtomicBool>) {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap();
        let class = w!("HindsightFseProbe");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: inst.into(), lpszClassName: class, ..Default::default() });
        let flip = std::env::var("REWIND_FSE_FLIP").is_ok();
        let hwnd = CreateWindowExW(WS_EX_TOPMOST, class, w!("Hindsight capture test"), WS_POPUP | WS_VISIBLE, 0, 0, w as i32, h as i32, None, None, Some(inst.into()), None).unwrap();
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC { Width: w, Height: h, RefreshRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 }, Format: DXGI_FORMAT_R8G8B8A8_UNORM, ..Default::default() },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: if flip { 2 } else { 1 },
            OutputWindow: hwnd,
            Windowed: flip.into(),
            SwapEffect: if flip { DXGI_SWAP_EFFECT_FLIP_DISCARD } else { DXGI_SWAP_EFFECT_DISCARD },
            Flags: if flip { 0 } else { DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH.0 as u32 },
        };
        let _ = SetForegroundWindow(hwnd);
        let (mut sc, mut dev, mut ctx) = (None, None, None);
        D3D11CreateDeviceAndSwapChain(None, D3D_DRIVER_TYPE_HARDWARE, Default::default(), D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&desc), Some(&mut sc), Some(&mut dev), None, Some(&mut ctx)).unwrap();
        let (sc, dev, ctx) = (sc.unwrap(), dev.unwrap(), ctx.unwrap());
        let back: ID3D11Texture2D = sc.GetBuffer(0).unwrap();
        let mut rtv = None;
        dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).unwrap();
        let rtv = rtv.unwrap();
        let _ = ready.send(hwnd.0 as usize);
        let t0 = Instant::now();
        let mut msg = MSG::default();
        while !stop.load(Ordering::Relaxed) && t0.elapsed() < Duration::from_secs(20) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            let t = t0.elapsed().as_secs_f32();
            ctx.ClearRenderTargetView(&rtv, &[(t * 1.3).sin().abs(), (t * 0.7).sin().abs(), (t * 2.1).cos().abs(), 1.0]);
            let _ = sc.Present(1, DXGI_PRESENT(0));
        }
        let _ = sc.SetFullscreenState(false, None);
        let _ = DestroyWindow(hwnd);
    }
}

/// New pictures a capture gets in `secs`.
fn count(cap: &Capture, latest: &std::sync::Mutex<Latest>, secs: u64) -> u64 {
    let get = || latest.lock().unwrap_or_else(|e| e.into_inner()).pictures;
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(500) {
        cap.refresh();
        std::thread::sleep(Duration::from_millis(5));
    }
    let start = get();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(secs) {
        cap.refresh();
        std::thread::sleep(Duration::from_millis(5));
    }
    get() - start
}

#[test]
#[ignore]
fn which_captures_see_a_game_with_the_screen_to_itself() {
    let monitor = std::env::var("REWIND_FSE_MONITOR").unwrap_or_else(|_| r"\\.\DISPLAY1".into());
    let (adapter, hmon, name) = gpu::find_output(&monitor).expect("monitor");
    let (w, h) = (1920, 1080);
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let s2 = stop.clone();
    let game = std::thread::spawn(move || pattern(w, h, tx, s2));
    let hwnd = rx.recv_timeout(Duration::from_secs(10)).expect("test pattern window");
    std::thread::sleep(Duration::from_secs(3)); // the mode switch settles
    let state = unsafe { windows::Win32::UI::Shell::SHQueryUserNotificationState() };
    println!("Windows says: {state:?} (QUNS_RUNNING_D3D_FULL_SCREEN = 3 means exclusive)");

    let dup = Capture::open_screen(&monitor, false).map(|(_, c)| {
        let n = count(&c, &c.latest, 2);
        format!("{n} new pictures in 2 s")
    });
    println!("screen, Desktop Duplication: {dup:?}");
    let g = Gpu::new(&adapter, name).unwrap();
    let mon = Capture::start_second(&g, hmon).map(|c| format!("{} new pictures in 2 s", count(&c, &c.latest, 2)));
    println!("screen, Windows Graphics Capture: {mon:?}");
    let id = WindowId { handle: hwnd, pid: std::process::id() };
    let win = Capture::start_window(&g, id, false).map(|c| format!("{} new pictures in 2 s", count(&c, &c.latest, 2)));
    println!("the game's window, Windows Graphics Capture: {win:?}");

    stop.store(true, Ordering::Relaxed);
    let _ = game.join();
}

/// Does capturing a running game's own window work (anti-cheat may refuse)? The window
/// whose title starts with REWIND_PROBE_TITLE (default VALORANT), for 2 s.
#[test]
#[ignore]
fn a_running_games_window_can_be_captured() {
    let title = std::env::var("REWIND_PROBE_TITLE").unwrap_or_else(|_| "VALORANT".into());
    // Waits up to 60 s for it to be in front (a minimised window can't be captured).
    let front = || unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let t = Instant::now();
    let w = loop {
        if let Some(w) = super::window::list().into_iter().find(|w| w.title.starts_with(&title) && front() == w.id.hwnd()) {
            break w;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "the game's window in front");
        std::thread::sleep(Duration::from_millis(250));
    };
    std::thread::sleep(Duration::from_millis(1500));
    let (adapter, _, name) = gpu::find_output(r"\\.\DISPLAY1").expect("monitor");
    let g = Gpu::new(&adapter, name).unwrap();
    let win = Capture::start_window(&g, w.id, false).map(|c| format!("{} new pictures in 2 s", count(&c, &c.latest, 2)));
    let still = front() == w.id.hwnd();
    let dup = Capture::open_screen(r"\\.\DISPLAY1", false).map(|(_, c)| format!("{} new pictures in 2 s", count(&c, &c.latest, 2)));
    println!("{}'s window: {win:?} (still in front after: {still})", w.title);
    println!("the screen, Desktop Duplication, right after: {dup:?} (still in front: {})", front() == w.id.hwnd());
}
