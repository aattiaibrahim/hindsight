//! Is the app in front a game, and what's it called?
//!
//! Used to file clips: a detected game gets its own folder, everything else
//! goes to "Desktop". Detection, in order:
//! 1. Never a game: browsers, chat, launchers, editors, video players…
//! 2. A known game exe (e.g. VALORANT-Win64-Shipping → "VALORANT").
//! 3. Installed in a game library (steamapps\common, Epic Games, Riot Games…),
//!    named after its folder there.
//! 4. Fullscreen or borderless-fullscreen, named from its window title.

use std::path::Path;

#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
};
#[cfg(windows)]
use windows::core::PWSTR;

pub const DESKTOP_FOLDER: &str = "Desktop";

const NOT_GAMES: &[&str] = &[
    "explorer", "hindsight", "rewind", "searchhost", "shellexperiencehost", "startmenuexperiencehost",
    "applicationframehost", "lockapp", "textinputhost", "taskmgr", "systemsettings",
    "chrome", "msedge", "firefox", "opera", "opera_gx", "brave", "vivaldi", "arc", "zen",
    "discord", "discordptb", "discordcanary", "slack", "teams", "ms-teams", "zoom", "telegram", "whatsapp",
    "spotify", "vlc", "mpc-hc64", "mpc-be64", "mpv", "potplayermini64", "wmplayer", "music.ui", "video.ui",
    "steam", "steamwebhelper", "epicgameslauncher", "battle.net", "riotclientservices", "riotclientux", "riot client", "riotclientuxrender", "riotclientcrashhandler",
    "eadesktop", "origin", "upc", "ubisoftconnect", "galaxyclient", "gamingservices", "xboxpcapp",
    "obs64", "medal", "nvidia app", "nvcontainer", "code", "devenv", "notepad", "notepad++",
    "windowsterminal", "powershell", "pwsh", "cmd", "winword", "excel", "powerpnt", "outlook",
    "photoshop", "adobe premiere pro", "afterfx", "resolve", "claude",
];

const KNOWN: &[(&str, &str)] = &[
    ("valorant-win64-shipping", "VALORANT"),
    ("r5apex", "Apex Legends"),
    ("r5apex_dx12", "Apex Legends"),
    ("cs2", "Counter-Strike 2"),
    ("fortniteclient-win64-shipping", "Fortnite"),
    ("league of legends", "League of Legends"),
    ("overwatch", "Overwatch 2"),
    ("rocketleague", "Rocket League"),
    ("minecraft.windows", "Minecraft"),
    ("gta5", "Grand Theft Auto V"),
    ("gta5_enhanced", "Grand Theft Auto V"),
    ("eldenring", "ELDEN RING"),
    ("cod", "Call of Duty"),
    ("destiny2", "Destiny 2"),
    ("dota2", "Dota 2"),
    ("robloxplayerbeta", "Roblox"),
    ("marvel-win64-shipping", "Marvel Rivals"),
    ("rainbowsix", "Rainbow Six Siege"),
    ("tslgame", "PUBG"),
    ("cyberpunk2077", "Cyberpunk 2077"),
    ("witcher3", "The Witcher 3"),
    ("helldivers2", "HELLDIVERS 2"),
    ("discovery", "THE FINALS"),
    ("deadlock", "Deadlock"),
    ("bf2042", "Battlefield 2042"),
    ("rdr2", "Red Dead Redemption 2"),
];

/// Library folders: the game's name is the folder right after the marker.
const LIBRARIES: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\riot games\\",
    "\\xboxgames\\",
    "\\gog galaxy\\games\\",
    "\\ubisoft game launcher\\games\\",
    "\\ea games\\",
    "\\rockstar games\\",
    "\\battle.net\\games\\",
];

/// The pure decision, separate from Win32 so it can be tested.
pub fn classify(exe_path: &str, window_title: &str, fullscreen: bool) -> Option<String> {
    let path = Path::new(exe_path);
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    if NOT_GAMES.contains(&stem.as_str()) {
        return None;
    }
    // Windows' own programs (the Snipping Tool's full-screen overlay, the lock
    // screen, Game Bar…) are never a game, however much of the screen they cover.
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    if exe_path.to_lowercase().starts_with(&format!("{}\\", windir.trim_end_matches('\\'))) {
        return None;
    }
    if let Some((_, title)) = KNOWN.iter().find(|(exe, _)| *exe == stem) {
        return Some(title.to_string());
    }
    let lower = exe_path.to_lowercase();
    for marker in LIBRARIES {
        if let Some(i) = lower.find(marker) {
            let rest = &exe_path[i + marker.len()..];
            if let Some(name) = rest.split(['\\', '/']).next().filter(|n| !n.is_empty() && rest.len() > n.len()) {
                // Riot keeps "VALORANT\live\..." etc.: the first folder is the game.
                return Some(name.to_string());
            }
        }
    }
    if fullscreen {
        let t = window_title.trim();
        if !t.is_empty() && t.chars().count() <= 60 && !looks_like_exe(t) {
            return Some(t.to_string());
        }
        // No usable title: name it after the program, tidied up, keeping its
        // original capitals ("SpeciesUnknown-Win64-Shipping" → "Species Unknown").
        let original = if looks_like_exe(t) {
            t.to_string()
        } else {
            path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        };
        return Some(nice_name(&clean_exe_name(&original.to_lowercase()), &original));
    }
    None
}

/// Known program names (lowercase, no .exe) for a game title: "Counter-Strike 2" → ["cs2"].
pub fn known_programs(title: &str) -> Vec<&'static str> {
    let key = crate::consolidate::game_key(title);
    KNOWN.iter().filter(|(_, t)| crate::consolidate::game_key(t) == key).map(|(e, _)| *e).collect()
}

/// A folder named after a program ("SpeciesUnknown-Win64-Shipping", saved by
/// older versions): the tidy game name to suggest instead ("Species Unknown").
pub fn tidy_program_name(folder: &str) -> Option<String> {
    looks_like_exe(folder).then(|| nice_name(&clean_exe_name(&folder.to_lowercase()), folder)).filter(|n| n != folder && !n.is_empty())
}

/// "SpeciesUnknown-Win64-Shipping", "MyGame_x64": a program name, not a title.
fn looks_like_exe(t: &str) -> bool {
    !t.contains(' ') && ["-win64", "-shipping", "_x64", "_dx12", "_dx11", "-win32"].iter().any(|s| t.to_lowercase().contains(s))
}

/// Recover the capitals and spaces from the original spelling: "SpeciesUnknown" → "Species Unknown".
fn nice_name(cleaned_lower: &str, original: &str) -> String {
    let orig: String = original.chars().take(cleaned_lower.chars().count()).collect();
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in orig.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        out.push(ch);
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() { cleaned_lower.to_string() } else { out }
}
fn clean_exe_name(stem: &str) -> String {
    let mut name = stem.to_string();
    for suffix in ["-win64-shipping", "-win64", "_x64", "-shipping", "_dx12", "_dx11"] {
        if let Some(s) = name.strip_suffix(suffix) {
            name = s.to_string();
        }
    }
    name
}

/// Make a name safe to use as a Windows folder.
pub fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { ' ' } else { c })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = cleaned.trim_end_matches(['.', ' ']).to_string();
    let reserved = ["con", "prn", "aux", "nul", "com1", "lpt1"];
    if cleaned.is_empty() || reserved.contains(&cleaned.to_lowercase().as_str()) {
        DESKTOP_FOLDER.into()
    } else {
        cleaned.chars().take(60).collect()
    }
}

/// The game in front right now, if any (store names preferred, see `detect`).
pub fn foreground_game() -> Option<String> {
    let (path, title, fullscreen, _) = foreground_info()?;
    detect(&path, &title, fullscreen)
}

/// The window in front, for judging whether it's the one being recorded.
#[cfg(windows)]
pub struct Front {
    pub game: Option<String>,
    pub fullscreen: bool,
    /// The screen it's on (\\.\DISPLAY1), and the window's size.
    pub screen: String,
    pub width: i32,
    pub height: i32,
}

#[cfg(windows)]
pub fn front() -> Option<Front> {
    use windows::Win32::Graphics::Gdi::MONITORINFOEXW;
    let (path, title, fullscreen, _) = foreground_info()?;
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), (&raw mut info).cast()).as_bool() {
            return None;
        }
        Some(Front {
            game: detect(&path, &title, fullscreen),
            fullscreen,
            screen: String::from_utf16_lossy(&info.szDevice).trim_end_matches('\0').to_string(),
            width: r.right - r.left,
            height: r.bottom - r.top,
        })
    }
}

/// The process of a game covering a whole screen right now. Not a music app's: it counts
/// as a game when it's full screen, but nothing has to wait for it.
#[cfg(windows)]
pub fn filling_pid() -> Option<u32> {
    let (path, title, fullscreen, pid) = foreground_info()?;
    let game = if fullscreen { detect(&path, &title, true)? } else { return None };
    (!crate::listening::is_music_app(&game)).then_some(pid)
}

fn is_known(game: &str) -> bool {
    KNOWN.iter().any(|(_, n)| *n == game)
}

/// `classify`, but a Steam or Epic game gets the name its store shows
/// ("Counter-Strike 2", not the install folder's "Counter-Strike Global Offensive").
pub fn detect(exe_path: &str, title: &str, fullscreen: bool) -> Option<String> {
    let base = classify(exe_path, title, fullscreen)?;
    Some(if is_known(&base) { base } else { store::name_for(exe_path).unwrap_or(base) })
}

/// The last game seen in front, so a clip saved while you're tabbed out (to
/// Discord, a browser…) still goes to the game you were playing.
struct Seen {
    game: String,
    pid: u32,
    at: std::time::Instant,
}
static LAST: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
/// How long after you leave a game it still counts (while it's still running).
const STICKY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Look at the window in front (cheap: a few Windows calls). Called every couple of seconds.
pub fn observe() {
    if let Some((path, title, fullscreen, pid)) = foreground_info()
        && let Some(game) = detect(&path, &title, fullscreen)
    {
        crate::game_icons::remember(&game, &path);
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Seen { game, pid, at: std::time::Instant::now() });
    }
}

#[cfg(windows)]
pub fn still_running(pid: u32) -> bool {
    use windows::Win32::System::Threading::GetExitCodeProcess;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok();
        let _ = CloseHandle(h);
        ok && code == 259 // STILL_ACTIVE
    }
}
#[cfg(not(windows))]
/// Linux / macOS: a process is running while /proc (or kill -0) knows it (phase 4).
fn still_running(_pid: u32) -> bool {
    false
}

/// The game for a clip saved now: the one in front, or the one you were just
/// playing if it's still running (you alt-tabbed); else "Desktop".
pub fn current_game() -> Option<String> {
    if let Some(g) = foreground_game() {
        return Some(g);
    }
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let s = last.as_ref()?;
    (s.at.elapsed() < STICKY && still_running(s.pid)).then(|| s.game.clone())
}

/// The game `game_running` means: the one in front, or the last one played if it's
/// still open. For saying what something is waiting for.
pub fn running_game() -> Option<String> {
    if let Some(g) = foreground_game() {
        return Some(g);
    }
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.as_ref().filter(|s| still_running(s.pid)).map(|s| s.game.clone())
}

/// Is a game being played: in front, or still running after you tabbed out
/// of it (however long ago). For work that should wait until you're done.
pub fn game_running() -> bool {
    if foreground_game().is_some() {
        return true;
    }
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.as_ref().is_some_and(|s| still_running(s.pid))
}

/// A game is in front right now (you're playing this moment). Unlike `game_running`, a
/// game left open behind Hindsight doesn't count: for small things done while you look
/// at the app, like fetching a game's logo.
pub fn playing_now() -> bool {
    foreground_game().is_some()
}

/// Programs in game-library folders that run without a game being played (launchers'
/// helpers, Wallpaper Engine…), and library folders that aren't games. Only for
/// `open_game`'s scan of everything running; a window in front is judged by `classify`.
const NOT_OPEN_GAMES: &[&str] = &[
    "wallpaper32", "wallpaper64", "webwallpaper32", "ui32", "epicwebhelper", "epiconlineservices",
    "epiconlineserviceshost", "epiconlineservicesuserhelper", "crashreportclient", "unrealcefsubprocess",
    "easyanticheat", "easyanticheat_eos", "beservice", "beservice_x64", "vgc", "vgtray", "steamservice",
    "gamelaunchhelper", "eosoverlayrenderer-win64-shipping", "eosoverlayrenderer-win32-shipping",
];
const NOT_GAME_FOLDERS: &[&str] = &[
    "launcher", "riot client", "steamworks shared", "wallpaper engine", "steamvr", "epic online services",
    "directx", "redist", "_commonredist",
];

/// The process of the game being played: the one in front, or the last one played if
/// it's still open (you tabbed out). For giving the game its own sound track.
pub fn game_pid() -> Option<u32> {
    if let Some((path, title, fullscreen, pid)) = foreground_info()
        && detect(&path, &title, fullscreen).is_some()
    {
        return Some(pid);
    }
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.as_ref().filter(|s| still_running(s.pid)).map(|s| s.pid)
}

/// The game a running program belongs to, for `open_game`: like `classify` with no
/// window, minus programs that run without a game being played.
pub fn open_game_of(exe_path: &str) -> Option<String> {
    let stem = Path::new(exe_path).file_stem()?.to_string_lossy().to_lowercase();
    if NOT_OPEN_GAMES.contains(&stem.as_str()) {
        return None;
    }
    let game = classify(exe_path, "", false)?;
    (!NOT_GAME_FOLDERS.contains(&game.to_lowercase().as_str())).then_some(game)
}

/// A game that's open right now, in front or behind other windows: the one in front,
/// the last one played if it's still running, or any running program that's a known
/// game or installed in a game library. For pausing previews while you play (they
/// compete with the game for the graphics card). The scan runs at most every 3 seconds.
pub fn open_game() -> Option<String> {
    if let Some(g) = running_game() {
        return Some(g);
    }
    static SCAN: std::sync::Mutex<Option<(std::time::Instant, Option<String>)>> = std::sync::Mutex::new(None);
    let mut scan = SCAN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, game)) = scan.as_ref()
        && at.elapsed() < std::time::Duration::from_secs(3)
    {
        return game.clone();
    }
    let game = known_first(running_programs().iter().filter_map(|p| open_game_of(p)).collect());
    *scan = Some((std::time::Instant::now(), game.clone()));
    game
}

/// A known game before anything else from a game library (a tool may be running from there).
fn known_first(open: Vec<String>) -> Option<String> {
    open.iter().find(|g| is_known(g)).or(open.first()).cloned()
}

/// `running_game`, or a known game that's open but hasn't been in front yet (still
/// loading behind Discord). Only known ones: a tool from a game library can run all day.
pub fn running_or_opening() -> Option<String> {
    running_game().or_else(|| open_game().filter(|g| is_known(g)))
}

/// Adobe's programs that show on your Discord status, by program name.
const ADOBE: &[(&str, &str)] = &[("afterfx", "After Effects"), ("adobe premiere pro", "Premiere Pro"), ("photoshop", "Photoshop")];

/// The Adobe program you're in, or left a moment ago.
pub struct Editing {
    pub program: &'static str,
    /// The open project's name, if it has one.
    pub project: Option<String>,
    /// When you started (ms).
    pub since: i64,
    pid: u32,
    at: std::time::Instant,
}

/// The project a window title names: Some(None) is none, or one never saved; None: the
/// title doesn't say (a dialog). Only the file's name, never the folders it's in.
/// "Adobe After Effects 2027 - C:\Work\Trip.aep *", "Trip.psd @ 50% (Layer 1, RGB/8)"
fn project_in(program: &str, title: &str) -> Option<Option<String>> {
    let file = if program == "Photoshop" { title.split_once(" @ ").map(|(f, _)| f) } else { title.split_once(" - ").filter(|_| title.starts_with("Adobe ")).map(|(_, f)| f) };
    let Some(file) = file else { return title.starts_with("Adobe ").then_some(None) };
    let name = file.rsplit(['\\', '/']).next().unwrap_or("").trim_end_matches([' ', '*']).trim();
    // Without its ending (".aep"), but "Trip v1.2" stays whole.
    let name = match name.rsplit_once('.') {
        Some((n, end)) if end.len() <= 6 && end.chars().any(|c| c.is_ascii_alphabetic()) && end.chars().all(|c| c.is_ascii_alphanumeric()) => n,
        _ => name,
    };
    Some((!name.is_empty() && !name.to_lowercase().starts_with("untitled")).then(|| name.to_string()))
}

/// The Adobe program in front, or the one in `last` if you left it less than 10 minutes
/// ago and it's still open. Never counts as a game.
pub fn editing(last: Option<Editing>, now_ms: i64) -> Option<Editing> {
    if let Some((path, title, _, pid)) = foreground_info()
        && let Some(stem) = Path::new(&path).file_stem().map(|s| s.to_string_lossy().to_lowercase())
        && let Some((_, program)) = ADOBE.iter().find(|(exe, _)| *exe == stem)
    {
        let last = last.filter(|l| l.program == *program);
        let since = last.as_ref().map_or(now_ms, |l| l.since);
        let project = project_in(program, &title).unwrap_or_else(|| last.and_then(|l| l.project));
        return Some(Editing { program, project, since, pid, at: std::time::Instant::now() });
    }
    last.filter(|l| l.at.elapsed() < STICKY && still_running(l.pid))
}

/// Full paths of the running programs (those Hindsight may look at).
#[cfg(windows)]
fn running_programs() -> Vec<String> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut pids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                pids.push(e.th32ProcessID);
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    let me = std::process::id();
    pids.into_iter()
        .filter(|&pid| pid > 4 && pid != me)
        .filter_map(|pid| unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
            let _ = CloseHandle(h);
            r.ok()?;
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        })
        .collect()
}
#[cfg(not(windows))]
fn running_programs() -> Vec<String> {
    Vec::new()
}

/// Clip folder for right now: the game's name, or "Desktop".
pub fn clip_folder() -> String {
    current_game().map(|g| folder_name(&g)).unwrap_or_else(|| DESKTOP_FOLDER.into())
}

/// Proper game names from the stores' own install records, read once and cached.
mod store {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    struct Cache {
        /// steamapps folder (lowercase) → installdir (lowercase) → name
        steam: HashMap<String, HashMap<String, String>>,
        /// install location (lowercase, no trailing slash) → display name
        epic: Vec<(String, String)>,
        loaded: Option<Instant>,
    }
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

    /// `"key"   "value"` lines of a Steam .acf file.
    pub fn acf_value(text: &str, key: &str) -> Option<String> {
        text.lines().find_map(|l| {
            let mut parts = l.split('"').filter(|s| !s.trim().is_empty());
            (parts.next()? == key).then(|| parts.next().map(str::to_string)).flatten()
        })
    }

    fn steam_names(steamapps: &Path) -> HashMap<String, String> {
        let mut m = HashMap::new();
        for e in std::fs::read_dir(steamapps).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("appmanifest_") && n.ends_with(".acf")
                && let Ok(t) = std::fs::read_to_string(e.path())
                && let (Some(dir), Some(name)) = (acf_value(&t, "installdir"), acf_value(&t, "name"))
            {
                m.insert(dir.to_lowercase(), name);
            }
        }
        m
    }

    fn epic_names() -> Vec<(String, String)> {
        let dir = PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join(r"Epic\EpicGamesLauncher\Data\Manifests");
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
            .filter_map(|e| {
                let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
                let loc = j["InstallLocation"].as_str()?.trim_end_matches(['\\', '/']).to_lowercase();
                Some((loc, j["DisplayName"].as_str()?.to_string()))
            })
            .collect()
    }

    pub fn name_for(exe_path: &str) -> Option<String> {
        let lower = exe_path.to_lowercase();
        let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let c = guard.get_or_insert_with(|| Cache { steam: HashMap::new(), epic: Vec::new(), loaded: None });
        // Re-read at most every 10 minutes (a game installed since then gets picked up).
        if c.loaded.map(|t| t.elapsed() > Duration::from_secs(600)).unwrap_or(true) {
            c.steam.clear();
            c.epic = epic_names();
            c.loaded = Some(Instant::now());
        }
        if let Some(i) = lower.find(r"\steamapps\common\") {
            let steamapps = lower[..i + r"\steamapps".len()].to_string();
            let install = lower[i + r"\steamapps\common\".len()..].split('\\').next()?.to_string();
            if !c.steam.contains_key(&steamapps) {
                let names = steam_names(Path::new(&exe_path[..i + r"\steamapps".len()]));
                c.steam.insert(steamapps.clone(), names);
            }
            if let Some(n) = c.steam.get(&steamapps).and_then(|m| m.get(&install)) {
                return Some(n.clone());
            }
        }
        c.epic.iter().find(|(loc, _)| !loc.is_empty() && lower.starts_with(&format!("{loc}\\"))).map(|(_, n)| n.clone())
    }
}

#[cfg(windows)]
fn foreground_info() -> Option<(String, String, bool, u32)> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        Some((exe_path(hwnd)?, window_title(hwnd), is_fullscreen(hwnd), pid))
    }
}
#[cfg(not(windows))]
/// Linux / macOS: which window is in front comes in phase 4.
fn foreground_info() -> Option<(String, String, bool, u32)> {
    None
}
#[cfg(windows)]
unsafe fn exe_path(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()? };
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let r = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) };
    let _ = unsafe { CloseHandle(h) };
    r.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

#[cfg(windows)]
unsafe fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The titles of every window a program has, hidden ones (in the tray) too. `program`: its
/// file name in lowercase, without ".exe".
#[cfg(windows)]
pub fn window_titles_of(program: &str) -> Vec<String> {
    use windows::Win32::Foundation::{LPARAM, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
    use windows::core::BOOL;
    unsafe extern "system" fn each(hwnd: HWND, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(hwnd) };
        TRUE
    }
    let mut all: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all.into_iter()
        .filter_map(|hwnd| {
            let mut buf = [0u16; 1024];
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
            let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            // The title first: asking which program it is costs more.
            (!title.is_empty() && title.to_lowercase().contains(program)).then_some((hwnd, title))
        })
        .filter(|(hwnd, _)| {
            let path = unsafe { exe_path(*hwnd) }.unwrap_or_default();
            Path::new(&path).file_stem().is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(program))
        })
        .map(|(_, title)| title)
        .collect()
}
#[cfg(not(windows))]
pub fn window_titles_of(_program: &str) -> Vec<String> {
    Vec::new()
}

/// Covers its whole monitor (exclusive or borderless fullscreen).
#[cfg(windows)]
unsafe fn is_fullscreen(hwnd: HWND) -> bool {
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) }.is_err() {
        return false;
    }
    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(mon, &mut info) }.as_bool() {
        return false;
    }
    let m = info.rcMonitor;
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_game_comes_before_a_tool() {
        let open = |l: &[&str]| known_first(l.iter().map(|s| s.to_string()).collect());
        assert_eq!(open(&["Soundpad", "VALORANT"]).as_deref(), Some("VALORANT"));
        assert_eq!(open(&["Soundpad"]).as_deref(), Some("Soundpad"));
        assert_eq!(open(&[]), None);
        assert!(is_known("VALORANT") && !is_known("Soundpad"));
    }

    /// What the scan finds on this PC now, and how long it takes.
    #[test]
    #[ignore]
    fn scan_time() {
        let t = std::time::Instant::now();
        let n = running_programs().len();
        println!("{n} programs in {:?}; open: {:?}", t.elapsed(), running_or_opening());
    }

    #[test]
    fn open_games_are_games_not_helpers() {
        let league = r"C:\Riot Games\League of Legends\Game\League of Legends.exe";
        assert_eq!(open_game_of(league).as_deref(), Some("League of Legends"));
        let client = r"C:\Riot Games\League of Legends\LeagueClientUx.exe";
        assert_eq!(open_game_of(client).as_deref(), Some("League of Legends"), "the client counts too");
        let cs = r"D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe";
        assert_eq!(open_game_of(cs).as_deref(), Some("Counter-Strike 2"));
        for not in [
            r"C:\Program Files (x86)\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\Wallpaper Engine\ui32.exe",
            r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicWebHelper.exe",
            r"C:\Program Files (x86)\Epic Games\Launcher\Engine\Binaries\Win64\CrashReportClient.exe",
            r"C:\Riot Games\Riot Client\RiotClientServices.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\Steamworks Shared\_CommonRedist\x.exe",
            r"C:\Program Files (x86)\Steam\steam.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ] {
            assert_eq!(open_game_of(not), None, "{not}");
        }
    }

    #[test]
    fn an_adobe_title_names_its_project_and_nothing_else() {
        let named = |p: &str, t: &str| project_in(p, t).flatten();
        assert_eq!(named("After Effects", r"Adobe After Effects 2027 - C:\Work\Client - Secret\Summer montage.aep *").as_deref(), Some("Summer montage"), "no folders");
        assert_eq!(named("Premiere Pro", r"Adobe Premiere Pro 2022 - C:\me @ home\Trip - day 1.prproj").as_deref(), Some("Trip - day 1"));
        assert_eq!(named("Premiere Pro", "Adobe Premiere Pro 2027 - Trip v1.2").as_deref(), Some("Trip v1.2"));
        assert_eq!(named("Photoshop", "Stream thumbnail.psd @ 66.7% (Layer 1, RGB/8) *").as_deref(), Some("Stream thumbnail"));
        for (p, t) in [("After Effects", "Adobe After Effects 2027 - Untitled Project.aep"), ("Photoshop", "Untitled-3 @ 100% (RGB/8) *"), ("Photoshop", "Adobe Photoshop 2027"), ("Premiere Pro", "Adobe Premiere Pro 2027")] {
            assert_eq!(project_in(p, t), Some(None), "{t}");
        }
        assert_eq!(project_in("After Effects", "Composition Settings"), None, "a dialog keeps the last one");
        assert_eq!(project_in("Photoshop", "Save As"), None);
    }

    #[test]
    fn known_exe() {
        let p = r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe";
        assert_eq!(classify(p, "VALORANT  ", true).as_deref(), Some("VALORANT"));
    }

    #[test]
    fn steam_library_folder() {
        let p = r"D:\SteamLibrary\steamapps\common\Hades II\Ship\Hades2.exe";
        assert_eq!(classify(p, "Hades II", false).as_deref(), Some("Hades II"));
    }

    #[test]
    fn epic_library_folder() {
        let p = r"C:\Program Files\Epic Games\RocketLeague\Binaries\Win64\SomeGame.exe";
        assert_eq!(classify(p, "", false).as_deref(), Some("RocketLeague"));
    }

    // Windows paths (drive letters, backslashes); Linux and macOS: phase 2 of docs/platforms-plan.md.
    #[cfg(windows)]
    #[test]
    fn browsers_and_apps_are_desktop() {
        assert_eq!(classify(r"C:\Program Files\Google\Chrome\Application\chrome.exe", "YouTube", true), None);
        assert_eq!(classify(r"C:\Windows\explorer.exe", "", true), None);
        assert_eq!(classify(r"C:\Windows\SystemApps\MicrosoftWindows.Client.Core_cw5n1h2txyewy\ScreenClippingHost.exe", "Screen Snipping", true), None);
        assert_eq!(classify(r"C:\Users\x\AppData\Local\Discord\app-1.0\Discord.exe", "Discord", false), None);
        assert_eq!(classify(r"C:\Program Files (x86)\Steam\steam.exe", "Steam", true), None);
        assert_eq!(classify(r"C:\Program Files\Adobe\Adobe Premiere Pro 2027\Adobe Premiere Pro.exe", "Adobe Premiere Pro 2027", true), None);
        assert_eq!(classify(r"C:\Riot Games\Riot Client\RiotClientElectron\Riot Client.exe", "Riot Client", true), None);
        assert_eq!(classify(r"C:\Riot Games\Riot Client\RiotClientUxRender.exe", "Riot Client", true), None);
    }

    #[test]
    fn unknown_windowed_app_is_desktop() {
        assert_eq!(classify(r"C:\Tools\paint.exe", "Untitled - Paint", false), None);
    }

    #[test]
    fn unknown_fullscreen_app_uses_title() {
        assert_eq!(classify(r"C:\Games\Indie\game.exe", "Celeste", true).as_deref(), Some("Celeste"));
    }

    #[test]
    fn folder_names_are_safe() {
        assert_eq!(folder_name("Call of Duty: Black Ops 6"), "Call of Duty Black Ops 6");
        assert_eq!(folder_name("  ...  "), "Desktop");
        assert_eq!(folder_name("CON"), "Desktop");
        assert_eq!(folder_name("Halo?"), "Halo");
    }

    // Windows paths (drive letters, backslashes); Linux and macOS: phase 2 of docs/platforms-plan.md.
    #[cfg(windows)]
    #[test]
    fn exe_style_titles_become_readable_names() {
        let p = r"C:\Games\SpeciesUnknown\SpeciesUnknown-Win64-Shipping.exe";
        assert_eq!(classify(p, "SpeciesUnknown-Win64-Shipping", true).as_deref(), Some("Species Unknown"));
        assert_eq!(classify(r"C:\Games\x\cool_game_x64.exe", "", true).as_deref(), Some("cool game"));
    }

    // Windows paths (drive letters, backslashes); Linux and macOS: phase 2 of docs/platforms-plan.md.
    #[cfg(windows)]
    #[test]
    fn steam_manifest_names_are_read() {
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"730\"\n\t\"name\"\t\t\"Counter-Strike 2\"\n\t\"installdir\"\t\t\"Counter-Strike Global Offensive\"\n}";
        assert_eq!(store::acf_value(acf, "name").as_deref(), Some("Counter-Strike 2"));
        assert_eq!(store::acf_value(acf, "installdir").as_deref(), Some("Counter-Strike Global Offensive"));
        let d = std::env::temp_dir().join(format!("rewind-steam-{}", std::process::id()));
        let apps = d.join("steamapps");
        std::fs::create_dir_all(apps.join(r"common\Counter-Strike Global Offensive\game\bin\win64")).unwrap();
        std::fs::write(apps.join("appmanifest_730.acf"), acf).unwrap();
        let exe = apps.join(r"common\Counter-Strike Global Offensive\game\bin\win64\notcs2.exe");
        assert_eq!(detect(&exe.to_string_lossy(), "", false).as_deref(), Some("Counter-Strike 2"));
        let _ = std::fs::remove_dir_all(d);
    }
}
