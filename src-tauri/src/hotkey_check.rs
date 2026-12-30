//! Hotkeys and other apps: a key on its own (Home, F8…) still reaching the app you're
//! in, other apps known to use the same hotkey, and a test of whether a hotkey reaches
//! Hindsight at all.
//!
//! Windows gives a hotkey only to the app that registered it, so with Home as the clip
//! key, Home stopped working everywhere else. For a key on its own, Hindsight now hands
//! the key on: it lets go of the hotkey for a moment, presses the key again for the app in
//! front, and takes the hotkey back. Combos (Alt+F10) are left as they were.

use std::str::FromStr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

/// Marks the key presses Hindsight makes itself, so the test doesn't count them.
const MINE: usize = 0x4853_4B59; // "HSKY"

/// Goes up each time the hotkeys are set again; a hand-on started before that doesn't
/// take its hotkey back (the new set is already in place).
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The last key handed on, and when: its own press coming back as the hotkey is ignored.
static HANDED_ON: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
/// How long after handing a key on the same hotkey is ignored.
const QUIET: Duration = Duration::from_millis(400);

/// Called before the hotkeys are set again.
pub fn hotkeys_changing() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// The Windows key code of a key, and whether it's one of the "extended" keys (the ones
/// above the arrows, Print Screen…), which have to be pressed as such.
pub fn vk_of(code: Code) -> Option<(u16, bool)> {
    use Code::*;
    let letter = |c: char| Some((c as u16, false));
    Some(match code {
        KeyA => return letter('A'), KeyB => return letter('B'), KeyC => return letter('C'), KeyD => return letter('D'),
        KeyE => return letter('E'), KeyF => return letter('F'), KeyG => return letter('G'), KeyH => return letter('H'),
        KeyI => return letter('I'), KeyJ => return letter('J'), KeyK => return letter('K'), KeyL => return letter('L'),
        KeyM => return letter('M'), KeyN => return letter('N'), KeyO => return letter('O'), KeyP => return letter('P'),
        KeyQ => return letter('Q'), KeyR => return letter('R'), KeyS => return letter('S'), KeyT => return letter('T'),
        KeyU => return letter('U'), KeyV => return letter('V'), KeyW => return letter('W'), KeyX => return letter('X'),
        KeyY => return letter('Y'), KeyZ => return letter('Z'),
        Digit0 => return letter('0'), Digit1 => return letter('1'), Digit2 => return letter('2'), Digit3 => return letter('3'),
        Digit4 => return letter('4'), Digit5 => return letter('5'), Digit6 => return letter('6'), Digit7 => return letter('7'),
        Digit8 => return letter('8'), Digit9 => return letter('9'),
        F1 => (0x70, false), F2 => (0x71, false), F3 => (0x72, false), F4 => (0x73, false), F5 => (0x74, false),
        F6 => (0x75, false), F7 => (0x76, false), F8 => (0x77, false), F9 => (0x78, false), F10 => (0x79, false),
        F11 => (0x7A, false), F12 => (0x7B, false), F13 => (0x7C, false), F14 => (0x7D, false), F15 => (0x7E, false),
        F16 => (0x7F, false), F17 => (0x80, false), F18 => (0x81, false), F19 => (0x82, false), F20 => (0x83, false),
        F21 => (0x84, false), F22 => (0x85, false), F23 => (0x86, false), F24 => (0x87, false),
        Home => (0x24, true), End => (0x23, true), Insert => (0x2D, true), Delete => (0x2E, true),
        PageUp => (0x21, true), PageDown => (0x22, true),
        ArrowLeft => (0x25, true), ArrowUp => (0x26, true), ArrowRight => (0x27, true), ArrowDown => (0x28, true),
        Pause => (0x13, false), ScrollLock => (0x91, false), PrintScreen => (0x2C, true),
        Space => (0x20, false), Tab => (0x09, false), Enter => (0x0D, false), Escape => (0x1B, false),
        Backspace => (0x08, false), CapsLock => (0x14, false),
        Numpad0 => (0x60, false), Numpad1 => (0x61, false), Numpad2 => (0x62, false), Numpad3 => (0x63, false),
        Numpad4 => (0x64, false), Numpad5 => (0x65, false), Numpad6 => (0x66, false), Numpad7 => (0x67, false),
        Numpad8 => (0x68, false), Numpad9 => (0x69, false), NumpadMultiply => (0x6A, false), NumpadAdd => (0x6B, false),
        NumpadSubtract => (0x6D, false), NumpadDecimal => (0x6E, false), NumpadDivide => (0x6F, true),
        Backquote => (0xC0, false), Minus => (0xBD, false), Equal => (0xBB, false), BracketLeft => (0xDB, false),
        BracketRight => (0xDD, false), Backslash => (0xDC, false), Semicolon => (0xBA, false), Quote => (0xDE, false),
        Comma => (0xBC, false), Period => (0xBE, false), Slash => (0xBF, false),
        _ => return None,
    })
}

/// A hotkey press that should be left alone: the test is listening for it, or it's the
/// key Hindsight just handed on coming back.
pub fn swallow(shortcut: &Shortcut) -> bool {
    if TEST_ON.load(Ordering::SeqCst) && TEST_ID.load(Ordering::SeqCst) == shortcut.id() {
        TEST_FIRED.store(true, Ordering::SeqCst);
        return true;
    }
    let mut h = HANDED_ON.lock().unwrap_or_else(|e| e.into_inner());
    h.is_some_and(|(id, at)| id == shortcut.id() && at.elapsed() < QUIET) && {
        *h = None;
        true
    }
}

/// After a key on its own did its job: hand it on to the app in front, as if Hindsight
/// weren't there. Combos are left as they are.
pub fn hand_on(app: &AppHandle, shortcut: Shortcut) {
    if !shortcut.mods.is_empty() {
        return;
    }
    let Some((vk, extended)) = vk_of(shortcut.key) else { return };
    *HANDED_ON.lock().unwrap_or_else(|e| e.into_inner()) = Some((shortcut.id(), Instant::now()));
    let generation = GENERATION.load(Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        // Let go of the hotkey (on the main thread, where hotkeys live), or the press
        // below would come straight back as the hotkey.
        let (tx, rx) = std::sync::mpsc::channel();
        let a = app.clone();
        let _ = app.run_on_main_thread(move || {
            let gone = GENERATION.load(Ordering::SeqCst) == generation && a.global_shortcut().unregister(shortcut).is_ok();
            let _ = tx.send(gone);
        });
        if rx.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            return;
        }
        press(vk, extended);
        // Time for Windows to deliver the press before the hotkey is back.
        std::thread::sleep(Duration::from_millis(80));
        let a = app.clone();
        let _ = app.run_on_main_thread(move || {
            // Hotkeys set again meanwhile: that set is the one that counts.
            if GENERATION.load(Ordering::SeqCst) == generation
                && let Err(e) = a.global_shortcut().register(shortcut)
            {
                crate::log!("hotkey {shortcut} couldn't be taken back after handing it on: {e}");
            }
        });
    });
}

#[cfg(windows)]
fn press(vk: u16, extended: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: MINE,
                },
            },
        }
    };
    let inputs = [key(false), key(true)];
    // An app running as administrator doesn't take presses from Hindsight: the key just
    // doesn't reach it, as before.
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
}
#[cfg(not(windows))]
fn press(_vk: u16, _extended: bool) {}

// ---------- Other apps' hotkeys ----------

/// An app known to use hotkeys of its own: its programs, its name, and its default
/// hotkeys with what each does.
struct KnownApp {
    exes: &'static [&'static str],
    name: &'static str,
    keys: &'static [(&'static str, &'static str)],
}

const KNOWN: &[KnownApp] = &[
    KnownApp {
        exes: &["nvidia overlay.exe"],
        name: "the NVIDIA overlay",
        keys: &[
            ("Alt+F10", "save Instant Replay"),
            ("Alt+F9", "start or stop recording"),
            ("Alt+Shift+F10", "turn Instant Replay on or off"),
            ("Alt+F1", "screenshot"),
            ("Alt+Z", "open the overlay"),
        ],
    },
    KnownApp {
        exes: &["radeonsoftware.exe"],
        name: "AMD Software",
        keys: &[
            ("Ctrl+Shift+S", "save Instant Replay"),
            ("Ctrl+Shift+E", "start or stop recording"),
            ("Ctrl+Shift+I", "screenshot"),
            ("Alt+R", "open the overlay"),
        ],
    },
    KnownApp { exes: &["medal.exe"], name: "Medal", keys: &[("F8", "save a clip")] },
    KnownApp { exes: &["steam.exe"], name: "Steam", keys: &[("F12", "screenshot"), ("Shift+Tab", "open the overlay")] },
    KnownApp { exes: &["discord.exe"], name: "Discord", keys: &[("Shift+Backquote", "open the overlay")] },
    KnownApp {
        exes: &["sharex.exe"],
        name: "ShareX",
        keys: &[("PrintScreen", "screenshot"), ("Ctrl+PrintScreen", "capture a region"), ("Alt+PrintScreen", "capture a window")],
    },
    KnownApp { exes: &["lightshot.exe"], name: "Lightshot", keys: &[("PrintScreen", "screenshot")] },
];

/// Apps that may catch keys before Hindsight without Windows saying so (keyboard
/// software, overlays, other recorders), named when a test press didn't arrive.
const CATCHERS: &[(&str, &str)] = &[
    ("medal.exe", "Medal"),
    ("overwolf.exe", "Overwolf"),
    ("nvidia overlay.exe", "NVIDIA overlay"),
    ("radeonsoftware.exe", "AMD Software"),
    ("discord.exe", "Discord"),
    ("steam.exe", "Steam"),
    ("obs64.exe", "OBS"),
    ("sharex.exe", "ShareX"),
    ("lghub.exe", "Logitech G HUB"),
    ("razer synapse 3.exe", "Razer Synapse"),
    ("razerappengine.exe", "Razer Synapse"),
    ("icue.exe", "Corsair iCUE"),
    ("steelseriesgg.exe", "SteelSeries GG"),
    ("wootility.exe", "Wootility"),
    ("autohotkey.exe", "AutoHotkey"),
    ("autohotkey64.exe", "AutoHotkey"),
    ("autohotkeyux.exe", "AutoHotkey"),
    ("powertoys.exe", "PowerToys"),
];

/// Program names running now, in lower case.
#[cfg(windows)]
pub fn running() -> std::collections::HashSet<String> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = std::collections::HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.insert(String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase());
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
    }
    out
}
#[cfg(not(windows))]
fn running() -> std::collections::HashSet<String> {
    Default::default()
}

/// What's wrong with using `key` given the apps running: one line per running app that
/// uses the same hotkey by default.
fn clashes_in(key: &str, running: &std::collections::HashSet<String>) -> Vec<String> {
    let Ok(want) = Shortcut::from_str(key) else { return Vec::new() };
    let mut out = Vec::new();
    for app in KNOWN {
        if !app.exes.iter().any(|e| running.contains(*e)) {
            continue;
        }
        for (k, what) in app.keys {
            if Shortcut::from_str(k).ok() == Some(want) {
                out.push(format!("{key} is also {}'s “{what}” hotkey by default, and {} is running: both may react.", app.name, app.name));
            }
        }
    }
    out
}

#[tauri::command]
pub fn hotkey_clashes(key: String) -> Vec<String> {
    if key.trim().is_empty() {
        return Vec::new();
    }
    clashes_in(&key, &running())
}

// ---------- The test ----------

static TEST_ON: AtomicBool = AtomicBool::new(false);
static TEST_ID: AtomicU32 = AtomicU32::new(0);
static TEST_FIRED: AtomicBool = AtomicBool::new(false);
static TEST_VK: AtomicU32 = AtomicU32::new(0);
/// Ctrl 1, Alt 2, Shift 4, Windows key 8.
static TEST_MODS: AtomicU32 = AtomicU32::new(0);
/// When the key went down (ms since TEST_START), 0 = not yet.
static TEST_SEEN: AtomicU64 = AtomicU64::new(0);
static TEST_START: Mutex<Option<Instant>> = Mutex::new(None);

fn mods_bits(m: Modifiers) -> u32 {
    (m.contains(Modifiers::CONTROL) as u32) | (m.contains(Modifiers::ALT) as u32) << 1 | (m.contains(Modifiers::SHIFT) as u32) << 2 | (m.intersects(Modifiers::SUPER | Modifiers::META) as u32) << 3
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct TestResult {
    /// "works", "caught" (the key went down but never reached Hindsight), "none" (no
    /// press seen), "off" (the hotkey isn't in use right now) or "busy".
    result: String,
    /// For "caught": apps running now that may have caught it.
    apps: Vec<String>,
}

/// Listen for `key` for up to 10 seconds: does pressing it reach Hindsight's hotkey? A
/// keyboard listener of its own (only during the test) sees the key go down first, so a
/// press another app caught before Hindsight shows as such.
#[tauri::command]
pub async fn hotkey_test(app: AppHandle, key: String) -> Result<TestResult, String> {
    let shortcut = Shortcut::from_str(&key).map_err(|e| e.to_string())?;
    if !app.global_shortcut().is_registered(shortcut) {
        return Ok(TestResult { result: "off".into(), apps: Vec::new() });
    }
    if TEST_ON.swap(true, Ordering::SeqCst) {
        return Ok(TestResult { result: "busy".into(), apps: Vec::new() });
    }
    let out = tauri::async_runtime::spawn_blocking(move || run_test(shortcut)).await.map_err(|e| e.to_string());
    TEST_ON.store(false, Ordering::SeqCst);
    out
}

fn run_test(shortcut: Shortcut) -> TestResult {
    TEST_ID.store(shortcut.id(), Ordering::SeqCst);
    TEST_FIRED.store(false, Ordering::SeqCst);
    TEST_SEEN.store(0, Ordering::SeqCst);
    TEST_VK.store(vk_of(shortcut.key).map_or(0, |(v, _)| v as u32), Ordering::SeqCst);
    TEST_MODS.store(mods_bits(shortcut.mods), Ordering::SeqCst);
    let start = Instant::now();
    *TEST_START.lock().unwrap_or_else(|e| e.into_inner()) = Some(start);
    let listener = listen();
    let result = loop {
        std::thread::sleep(Duration::from_millis(20));
        if TEST_FIRED.load(Ordering::SeqCst) {
            break "works";
        }
        let seen = TEST_SEEN.load(Ordering::SeqCst);
        // Seen going down, and the hotkey didn't come within half a second.
        if seen > 0 && start.elapsed().as_millis() as u64 > seen + 500 {
            break "caught";
        }
        if start.elapsed() > Duration::from_secs(10) {
            break "none";
        }
    };
    stop_listening(listener);
    TEST_VK.store(0, Ordering::SeqCst);
    let apps = if result == "caught" {
        let now = running();
        let mut names: Vec<String> = CATCHERS.iter().filter(|(e, _)| now.contains(*e)).map(|(_, n)| n.to_string()).collect();
        names.dedup();
        names
    } else {
        Vec::new()
    };
    TestResult { result: result.into(), apps }
}

#[cfg(windows)]
mod listener {
    use super::*;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN,
        WM_QUIT, WM_SYSKEYDOWN,
    };

    unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code >= 0 && (w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN) {
            let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
            let vk = TEST_VK.load(Ordering::SeqCst);
            if vk != 0 && k.vkCode == vk && (k.flags & LLKHF_INJECTED).0 == 0 && k.dwExtraInfo != MINE && TEST_SEEN.load(Ordering::SeqCst) == 0 {
                let down = |v: i32| unsafe { GetAsyncKeyState(v) } as u16 & 0x8000 != 0;
                let held = (down(0x11) as u32) | (down(0x12) as u32) << 1 | (down(0x10) as u32) << 2 | ((down(0x5B) || down(0x5C)) as u32) << 3;
                if held == TEST_MODS.load(Ordering::SeqCst)
                    && let Some(start) = *TEST_START.lock().unwrap_or_else(|e| e.into_inner())
                {
                    TEST_SEEN.store((start.elapsed().as_millis() as u64).max(1), Ordering::SeqCst);
                }
            }
        }
        // Never keeps a key: every press goes on as if the listener weren't there.
        unsafe { CallNextHookEx(None, code, w, l) }
    }

    /// The listener's thread, to stop it.
    pub fn listen() -> Option<(u32, std::thread::JoinHandle<()>)> {
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || unsafe {
            let module = GetModuleHandleW(None).ok();
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module.map(|m| m.into()), 0);
            let _ = tx.send(hook.is_ok().then(|| GetCurrentThreadId()));
            let Ok(hook) = hook else { return };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(hook);
        });
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Some(id)) => Some((id, t)),
            _ => None,
        }
    }

    pub fn stop_listening(l: Option<(u32, std::thread::JoinHandle<()>)>) {
        if let Some((id, t)) = l {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = t.join();
        }
    }
}
#[cfg(windows)]
use listener::{listen, stop_listening};
#[cfg(not(windows))]
fn listen() -> Option<()> {
    None
}
#[cfg(not(windows))]
fn stop_listening(_: Option<()>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_apps_hotkeys_only_when_they_run() {
        let mut on = std::collections::HashSet::new();
        assert!(clashes_in("Alt+F10", &on).is_empty());
        on.insert("nvidia overlay.exe".to_string());
        let c = clashes_in("Alt+F10", &on);
        assert_eq!(c.len(), 1);
        assert!(c[0].contains("NVIDIA") && c[0].contains("save Instant Replay"), "{c:?}");
        // The same keys written differently still match.
        assert_eq!(clashes_in("alt+f10", &on).len(), 1);
        assert!(clashes_in("Ctrl+F10", &on).is_empty());
        on.insert("medal.exe".to_string());
        on.insert("steam.exe".to_string());
        assert_eq!(clashes_in("F8", &on).len(), 1);
        assert_eq!(clashes_in("F12", &on).len(), 1);
        assert!(clashes_in("Home", &on).is_empty());
        assert!(clashes_in("not a key", &on).is_empty());
    }

    #[test]
    fn every_known_hotkey_is_understood() {
        for app in KNOWN {
            for (k, _) in app.keys {
                assert!(Shortcut::from_str(k).is_ok(), "{k}");
            }
        }
    }

    #[test]
    fn single_keys_have_a_key_code() {
        for k in ["Home", "End", "Insert", "PageUp", "PageDown", "Pause", "ScrollLock", "PrintScreen", "F1", "F24"] {
            assert!(vk_of(Shortcut::from_str(k).unwrap().key).is_some(), "{k}");
        }
        assert_eq!(vk_of(Code::Home), Some((0x24, true)));
        assert_eq!(vk_of(Code::F8), Some((0x77, false)));
        assert_eq!(vk_of(Code::KeyQ), Some((b'Q' as u16, false)));
    }

    #[test]
    fn a_handed_on_key_coming_back_is_ignored_once() {
        let s = Shortcut::from_str("ScrollLock").unwrap();
        *HANDED_ON.lock().unwrap() = Some((s.id(), Instant::now()));
        assert!(swallow(&s));
        assert!(!swallow(&s), "only once");
        *HANDED_ON.lock().unwrap() = Some((s.id(), Instant::now() - QUIET));
        assert!(!swallow(&s), "not later on");
    }
}
