//! Session-only selection for Windows Graphics Capture.
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WindowId {
    pub handle: usize,
    pub pid: u32,
}

impl WindowId {
    pub fn hwnd(self) -> HWND {
        HWND(self.handle as *mut _)
    }

    pub fn belongs_to_process(self) -> bool {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(self.hwnd(), Some(&mut pid));
        }
        pid != 0 && pid == self.pid
    }

    pub fn dimensions(self) -> Option<(i32, i32)> {
        let hwnd = self.hwnd();
        let mut rect = RECT::default();
        if !self.belongs_to_process()
            || unsafe {
                !IsWindowVisible(hwnd).as_bool()
                    || IsIconic(hwnd).as_bool()
                    || GetWindowRect(hwnd, &mut rect).is_err()
            }
        {
            return None;
        }
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        (width > 0 && height > 0).then_some((width, height))
    }
}

#[derive(Serialize)]
pub struct CaptureWindow {
    pub id: WindowId,
    pub title: String,
}

pub fn list() -> Vec<CaptureWindow> {
    unsafe extern "system" fn visit(hwnd: HWND, arg: LPARAM) -> windows::core::BOOL {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid != 0 && pid != std::process::id() {
            let id = WindowId {
                handle: hwnd.0 as usize,
                pid,
            };
            if id.dimensions().is_some() {
                let mut text = [0; 512];
                let length = unsafe { GetWindowTextW(hwnd, &mut text) };
                if length > 0 {
                    let rows = unsafe { &mut *(arg.0 as *mut Vec<CaptureWindow>) };
                    rows.push(CaptureWindow {
                        id,
                        title: String::from_utf16_lossy(&text[..length as usize]),
                    });
                }
            }
        }
        true.into()
    }
    let mut rows: Vec<CaptureWindow> = Vec::new();
    let _ = unsafe {
        EnumWindows(
            Some(visit),
            LPARAM(&mut rows as *mut Vec<CaptureWindow> as isize),
        )
    };
    rows.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    rows
}

pub static SELECTED: Mutex<Option<WindowId>> = Mutex::new(None);

pub fn selected() -> Option<WindowId> {
    *SELECTED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The game's own window, recorded instead of the screen while the screen capture gets
/// no pictures of it (watch.rs). Not a choice: it ends when the game leaves the front.
static AUTO: Mutex<Option<WindowId>> = Mutex::new(None);

pub fn auto() -> Option<WindowId> {
    *AUTO.lock().unwrap_or_else(|e| e.into_inner())
}

/// Settings' "Record only the game": the game's window, not the screen, while it fills the screen.
static GAME_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_game_only(on: bool) {
    GAME_ONLY.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn game_only() -> bool {
    GAME_ONLY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_auto(id: Option<WindowId>) {
    *AUTO.lock().unwrap_or_else(|e| e.into_inner()) = id;
}

/// What the recorder records: a window chosen in Live, else the game's while it needs that.
pub fn source() -> Option<WindowId> {
    selected().or_else(auto)
}

/// The game's window stops being recorded once it isn't in front any more (or is gone):
/// the screen is recorded again, and watched again. True when it just stopped.
pub fn end_auto_if_left() -> bool {
    let Some(id) = auto() else { return false };
    let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    // Record only the game: kept while you're tabbed out, until it closes or is minimized.
    if id.dimensions().is_some() && (front == id.hwnd() || game_only()) {
        return false;
    }
    set_auto(None);
    crate::diag::event(if game_only() { "the game closed or was minimized: recording the screen again" } else { "the game left the front: recording the screen again" });
    true
}
