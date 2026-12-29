//! Settings' "Hide my screen when I tab out": while a game is open but something else is
//! showing on the recorded screen, clips stay on the game's last picture instead of it (a plain
//! "Alt-tabbed" one if there's none yet). The clip keeps its length and its sound. A copy of
//! the game is kept a few times a second on the graphics card, nothing more per frame.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible};
use windows::core::{PCWSTR, w};

use super::gpu::Gpu;
use super::window::WindowId;

static ON: AtomicBool = AtomicBool::new(false);
/// The game last seen filling the recorded screen, and that screen.
static GAME: Mutex<Option<(WindowId, String)>> = Mutex::new(None);
/// Kept this long after you're back: the screen can still show the desktop for a moment.
const LINGER: Duration = Duration::from_millis(400);
/// How often the game's picture is kept.
const KEEP: Duration = Duration::from_millis(250);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// The window in front and its process.
pub fn front() -> Option<WindowId> {
    let hwnd = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(WindowId { handle: hwnd.0 as usize, pid })
}

/// From watch.rs, twice a second: the game filling the recorded screen, or None for a game
/// that doesn't (in a window, or on another screen): there's no telling what to hide then.
pub fn set_game(game: Option<(WindowId, &str)>) {
    *GAME.lock().unwrap_or_else(|e| e.into_inner()) = game.map(|(id, screen)| (id, screen.to_string()));
}

/// What the recorded screen shows, with the game's process.
#[derive(PartialEq, Debug)]
enum Showing {
    Game(u32),
    /// Tabbed out: something other than the game
    Away(u32),
    /// No game, Windows is just switching, or you're in something on another screen
    Other,
}

fn showing(screen: &str) -> Showing {
    let guard = GAME.lock().unwrap_or_else(|e| e.into_inner());
    let Some((game, on)) = guard.as_ref() else { return Showing::Other };
    // Nothing in front: Windows is just switching.
    let Some(front) = front() else { return Showing::Other };
    if on != screen {
        return Showing::Other;
    }
    if front.pid == game.pid {
        return Showing::Game(game.pid);
    }
    let screen_of = |h: HWND| unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    let open = game.belongs_to_process() && unsafe { IsWindowVisible(game.hwnd()) }.as_bool();
    // Typing on another screen while the game still shows on this one hides nothing.
    if open && (unsafe { IsIconic(game.hwnd()) }.as_bool() || screen_of(front.hwnd()) == screen_of(game.hwnd())) {
        Showing::Away(game.pid)
    } else {
        Showing::Other
    }
}

/// The game's last two pictures. The older one is shown: the newest can already have
/// what you tabbed to on it, as the screen can change just before Windows says so.
struct Kept {
    pid: u32,
    at: Instant,
    newest: ID3D11Texture2D,
    older: Option<ID3D11Texture2D>,
}

#[derive(Default)]
pub struct Cover {
    last: Option<Instant>,
    picture: Option<ID3D11Texture2D>,
    kept: Option<Kept>,
    failed: bool,
}

impl Cover {
    /// The picture to record instead of the screen's, or None to record the screen.
    pub fn draw(&mut self, g: &Gpu, src: &ID3D11Texture2D, area: (u32, u32, u32, u32), screen: &str) -> Option<ID3D11Texture2D> {
        if !ON.load(Ordering::Relaxed) || self.failed {
            return None;
        }
        let now = showing(screen);
        if let Showing::Away(pid) = now {
            self.last = Some(Instant::now());
            // Another game's picture is no use for this one.
            self.kept.take_if(|k| k.pid != pid);
        }
        if self.last.is_none_or(|t| t.elapsed() > LINGER) {
            self.last = None;
            if let Showing::Game(pid) = now {
                self.keep(g, src, pid);
            }
            return None;
        }
        if let Some(older) = self.kept.as_ref().and_then(|k| k.older.clone()) {
            return Some(older);
        }
        if self.picture.is_none() {
            match picture(g, src, area) {
                Ok(p) => self.picture = Some(p),
                Err(e) => {
                    crate::log!("Alt-tabbed picture: {e}");
                    self.failed = true;
                }
            }
        }
        self.picture.clone()
    }

    /// Keep the game's picture, if it's time. The two textures take turns, so none is made anew.
    fn keep(&mut self, g: &Gpu, src: &ID3D11Texture2D, pid: u32) {
        self.kept.take_if(|k| k.pid != pid);
        if self.kept.as_ref().is_some_and(|k| k.at.elapsed() < KEEP) {
            return;
        }
        let (spare, newest) = match self.kept.take() {
            Some(k) => (k.older, Some(k.newest)),
            None => (None, None),
        };
        let to = spare.or_else(|| {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe { src.GetDesc(&mut d) };
            g.texture(d.Width, d.Height, d.Format, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).ok()
        });
        let Some(to) = to else { return };
        {
            let _turn = g.turn();
            unsafe { g.context.CopyResource(&to, src) };
        }
        self.kept = Some(Kept { pid, at: Instant::now(), newest: to, older: newest });
    }
}

/// The picture, the size of `src`, with its text in the middle of the recorded part.
fn picture(g: &Gpu, src: &ID3D11Texture2D, area: (u32, u32, u32, u32)) -> Result<ID3D11Texture2D, String> {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    unsafe { src.GetDesc(&mut d) };
    let px = pixels(d.Width, d.Height, area, "Alt-tabbed")?;
    let t = g
        .texture(d.Width, d.Height, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET)
        .map_err(|e| e.to_string())?;
    let _turn = g.turn();
    unsafe { g.context.UpdateSubresource(&t, 0, None, px.as_ptr().cast(), d.Width * 4, 0) };
    Ok(t)
}

/// The same picture with other words, for a part hidden in Studio (library.rs), as BGRA rows.
pub fn cover_pixels(w: u32, h: u32, text: &str) -> Result<Vec<u8>, String> {
    pixels(w, h, (0, 0, w, h), text)
}

/// Drawn by Windows' own text drawing, as BGRA rows.
fn pixels(w: u32, h: u32, (ax, ay, aw, ah): (u32, u32, u32, u32), words: &str) -> Result<Vec<u8>, String> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !bits.is_null() => b,
            other => {
                let _ = DeleteDC(dc);
                return Err(format!("no bitmap: {other:?}"));
            }
        };
        let before = SelectObject(dc, bitmap.into());
        // Dark grey all over; the bitmap is ours alone until it's deleted below.
        std::slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize).fill(0x001c_1c1e);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00e6_e6e6));
        let line = |text: &str, font: PCWSTR, size: i32, weight: i32, top: i32| {
            let f = CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, font);
            let old = SelectObject(dc, f.into());
            let mut r = RECT { left: ax as i32, top, right: (ax + aw) as i32, bottom: top + size * 2 };
            DrawTextW(dc, &mut text.encode_utf16().collect::<Vec<_>>(), &mut r, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, old);
            let _ = DeleteObject(f.into());
        };
        let (middle, unit) = ((ay + ah / 2) as i32, (ah / 20).min(aw / 18).max(12) as i32); // narrow (9:16): the words still fit
        line("\u{ED1A}", w!("Segoe MDL2 Assets"), unit * 2, 400, middle - unit * 5 / 2); // an eye, crossed out
        line(words, w!("Segoe UI"), unit, 600, middle + unit / 4);
        let _ = GdiFlush();
        let mut out = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize).to_vec();
        SelectObject(dc, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        out.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_in_the_middle_of_the_recorded_part() {
        // The right half of a screen is recorded.
        let (w, h) = (1280usize, 360usize);
        let px = pixels(w as u32, h as u32, (640, 0, 640, 360), "Alt-tabbed").unwrap();
        assert_eq!(px.len(), w * h * 4);
        assert_eq!(px[..4], [0x1e, 0x1c, 0x1c, 255]);
        let bright: Vec<(usize, usize)> = (0..w * h).filter(|i| px[i * 4] > 150).map(|i| (i % w, i / w)).collect();
        assert!(bright.len() > 50, "text was drawn");
        let (left, right) = (bright.iter().map(|p| p.0).min().unwrap(), bright.iter().map(|p| p.0).max().unwrap());
        assert!(left > 800 && right < 1120 && (left + right).abs_diff(2 * 960) < 12, "{left} to {right}");
        assert!(bright.iter().all(|p| (100..260).contains(&p.1)));
        assert!(px.iter().skip(3).step_by(4).all(|a| *a == 255));
    }

    #[test]
    fn nothing_is_hidden_without_a_game() {
        set_game(None);
        assert_eq!(showing(r"\\.\DISPLAY1"), Showing::Other);
        // A game that has closed: its window is gone.
        set_game(Some((WindowId { handle: 1, pid: u32::MAX }, r"\\.\DISPLAY1")));
        assert_eq!(showing(r"\\.\DISPLAY1"), Showing::Other);
        set_game(None);
    }

    /// The real windows open now stand in for a game you tabbed out of, on a real GPU.
    #[test]
    #[ignore]
    fn tabbing_out_live() {
        let screen = r"\\.\DISPLAY1";
        let front = front().expect("a window in front");
        let on = |h: HWND| unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        let mut seen = 0;
        for w in super::super::window::list().into_iter().filter(|w| w.id.pid != front.pid) {
            set_game(Some((w.id, screen)));
            assert_eq!(matches!(showing(screen), Showing::Away(_)), on(w.id.hwnd()) == on(front.hwnd()), "hidden only when both are on one screen");
            assert_eq!(showing("another screen"), Showing::Other);
            seen += 1;
        }
        assert!(seen > 0, "no other window open");
        println!("{seen} windows tried");
        set_game(Some((front, screen)));
        assert_eq!(showing(screen), Showing::Game(front.pid), "back in the game");

        let primary = crate::monitors::list().into_iter().find(|m| m.primary).unwrap().name;
        let (adapter, _, name) = super::super::gpu::find_output(&primary).unwrap();
        let g = Gpu::new(&adapter, name).unwrap();
        let src = g.texture(640, 360, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).unwrap();
        let area = (0, 0, 640, 360);
        // Just tabbed back in: covered a moment longer, then the screen again.
        let mut c = Cover { last: Some(Instant::now()), ..Default::default() };
        assert!(c.draw(&g, &src, area, screen).is_none(), "switched off");
        set_on(true);
        let t = Instant::now();
        let out = c.draw(&g, &src, area, screen).expect("covered");
        println!("made in {:?}", t.elapsed());
        assert_eq!(g.read_bgra(&out).unwrap().2[..4], [0x1e, 0x1c, 0x1c, 255]);
        let t = Instant::now();
        for _ in 0..1000 {
            let _ = c.draw(&g, &src, area, screen);
        }
        println!("a frame's check: {:?}", t.elapsed() / 1000);
        std::thread::sleep(LINGER + Duration::from_millis(50));
        assert!(c.draw(&g, &src, area, screen).is_none(), "the screen again");
        // The game's own pictures: red, green, then what you tabbed to (blue). Red is shown.
        let paint = |bgra: [u8; 4]| unsafe { g.context.UpdateSubresource(&src, 0, None, bgra.repeat(640 * 360).as_ptr().cast(), 640 * 4, 0) };
        let mut c = Cover::default();
        paint([0, 0, 255, 255]);
        assert!(c.draw(&g, &src, area, screen).is_none());
        std::thread::sleep(KEEP + Duration::from_millis(20));
        paint([0, 255, 0, 255]);
        let t = Instant::now();
        assert!(c.draw(&g, &src, area, screen).is_none());
        println!("kept in {:?}", t.elapsed());
        paint([255, 0, 0, 255]);
        c.last = Some(Instant::now());
        let shown = c.draw(&g, &src, area, screen).expect("covered");
        assert_eq!(g.read_bgra(&shown).unwrap().2[..4], [0, 0, 255, 255], "the game, not what you tabbed to");
        // Another game: not the last one's picture.
        c.kept.as_mut().unwrap().pid = u32::MAX;
        c.last = None;
        assert!(c.draw(&g, &src, area, screen).is_none() && c.kept.as_ref().unwrap().older.is_none());
        set_on(false);
        set_game(None);
    }

    /// Writes the picture to HINDSIGHT_AWAY_OUT as raw BGRA (1920x1080), to look at it.
    #[test]
    #[ignore]
    fn write_picture() {
        std::fs::write(std::env::var("HINDSIGHT_AWAY_OUT").unwrap(), pixels(1920, 1080, (0, 0, 1920, 1080), "Alt-tabbed").unwrap()).unwrap();
    }
}
