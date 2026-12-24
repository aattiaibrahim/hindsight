//! After you tab back into a game, Windows sometimes sends its pictures straight to the
//! screen where no capture sees them, though no program owns the screen (seen with
//! VALORANT). With another window on top it has to put the screen together itself again.
//! So: a dot in the corner for a moment, too faint to see. It never takes the focus or a
//! click, and the game isn't touched.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub struct Dot(HWND);

impl Dot {
    pub fn show(monitor: HMONITOR) -> Result<Dot, String> {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let style = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        unsafe {
            if !GetMonitorInfoW(monitor, &mut m).as_bool() {
                return Err("the screen is gone".into());
            }
            let (x, y) = (m.rcMonitor.left, m.rcMonitor.top);
            let dot = Dot(CreateWindowExW(style, w!("Static"), None, WS_POPUP, x, y, 8, 8, None, None, None, None).map_err(|e| e.to_string())?);
            SetLayeredWindowAttributes(dot.0, COLORREF(0), 1, LWA_ALPHA).map_err(|e| e.to_string())?;
            let _ = ShowWindow(dot.0, SW_SHOWNOACTIVATE);
            Ok(dot)
        }
    }

    /// Windows wants a window's messages answered while it's up.
    pub fn wait(&self, time: Duration) {
        let until = Instant::now() + time;
        let mut msg = MSG::default();
        while Instant::now() < until {
            while unsafe { PeekMessageW(&mut msg, Some(self.0), 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&msg) };
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Dot {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It's on top but leaves the focus and the mouse alone. Never while a game is open.
    /// cargo test --lib nudge -- --ignored --nocapture
    #[test]
    #[ignore = "needs an interactive Windows desktop"]
    fn the_dot_takes_no_focus_or_clicks() {
        use windows::Win32::Foundation::POINT;
        for m in crate::monitors::list() {
            let (_, hmon, _) = crate::native::gpu::find_output(&m.name).expect("monitor");
            let front = unsafe { GetForegroundWindow() };
            let dot = Dot::show(hmon).unwrap();
            dot.wait(Duration::from_millis(500));
            assert!(unsafe { IsWindowVisible(dot.0) }.as_bool());
            assert_eq!(unsafe { GetForegroundWindow() }, front);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            assert!(unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool());
            let at = POINT { x: info.rcMonitor.left + 2, y: info.rcMonitor.top + 2 };
            assert_ne!(unsafe { WindowFromPoint(at) }, dot.0, "clicks go through");
            let hwnd = dot.0;
            drop(dot);
            assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool(), "gone afterwards");
        }
    }
}
