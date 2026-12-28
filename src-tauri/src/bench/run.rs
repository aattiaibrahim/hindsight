//! Runs the performance test. See `stats.rs` for the method: runs alternate
//! nothing-recording and one recorder (B R B R B …) over several rounds, in a
//! shuffled order each round, after a warm-up. Every run is checked: the game
//! must stay in front, a baseline must have no recorder encoding, and a
//! recorder run must have its recorder encoding the whole time. Runs that fail
//! a check are kept in the report but left out of the results.
//!
//! Voice prompts tell the player what to do, since they're in the game and
//! can't see Hindsight's window.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_CXSCREEN, SM_CYSCREEN};

use super::control;
use super::measure::{self, App, FrameLog};
use super::recorders::{self, RecorderSettings};
use super::stats::{self, Baseline, Comparison, Run};

const OBS_EXE: &str = r"C:\Program Files\obs-studio\bin\64bit\obs64.exe";
/// Recorder counts as "on" above this much video-encoder use (%).
const ENCODING: f64 = 0.3;
/// Unmeasured play before the first run, so shader compiles, caches and
/// clocks settle first.
const WARMUP_SECS: u64 = 20;
/// Wait after a recorder starts encoding before measuring.
const SETTLE_ON_SECS: u64 = 8;
/// Wait after a recorder stops before measuring a baseline.
const SETTLE_OFF_SECS: u64 = 5;

static RUNNING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
/// Running by itself: nobody is there to hear the voice.
static QUIET: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Report>> = Mutex::new(None);

fn default_rounds() -> u32 {
    3
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// Which others to compare: obs, nvidia, medal.
    pub compare: Vec<App>,
    /// Length of each run.
    pub seconds: u32,
    /// How many times each recorder is measured.
    #[serde(default = "default_rounds")]
    pub rounds: u32,
    /// FurMark's furmark.exe: Hindsight opens and closes it, and the test needs nobody.
    /// None = whatever game the player switches to.
    #[serde(default)]
    pub furmark: Option<PathBuf>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Skip {
    pub app: App,
    pub reason: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub game: String,
    pub started: String,
    pub seconds: u32,
    pub rounds: u32,
    pub cores: usize,
    pub warmup_secs: u64,
    /// Total test length, minutes.
    pub minutes: f64,
    /// Every run in the order it happened, including left-out ones.
    pub runs: Vec<Run>,
    pub baseline: Baseline,
    pub results: Vec<Comparison>,
    pub settings: Vec<RecorderSettings>,
    pub skipped: Vec<Skip>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    step: String,
    detail: String,
    waiting_for_user: bool,
    done: usize,
    total: usize,
}

pub fn name(app: App) -> &'static str {
    match app {
        App::Rewind => "Hindsight",
        App::Obs => "OBS replay buffer",
        App::Nvidia => "NVIDIA Instant Replay",
        App::Medal => "Medal",
        App::Ascent => "Ascent",
    }
}

/// The recorders found on this PC, by the names the page uses.
pub fn installed() -> Vec<&'static str> {
    let nvidia = recorders::nvidia();
    [
        ("obs", Path::new(OBS_EXE).is_file()),
        ("nvidia", nvidia.width.is_some() || nvidia.fps.is_some()),
        ("medal", control::exe(App::Medal).is_some()),
        ("ascent", control::exe(App::Ascent).is_some()),
    ]
    .into_iter()
    .filter_map(|(name, here)| here.then_some(name))
    .collect()
}

pub fn last_report() -> Option<Report> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn is_running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

pub fn cancel() {
    CANCEL.store(true, Ordering::Relaxed);
}

fn presentmon(app: &AppHandle) -> PathBuf {
    if let Ok(dir) = app.path().resource_dir() {
        let p = dir.join("presentmon").join("PresentMon.exe");
        if p.exists() {
            return p;
        }
    }
    // Development fallback only: release builds don't carry this folder's path.
    #[cfg(debug_assertions)]
    return PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../vendor/presentmon/PresentMon.exe"));
    #[cfg(not(debug_assertions))]
    PathBuf::from("PresentMon.exe")
}

/// Say something out loud (Windows' built-in voice), without waiting.
fn say(text: &str) {
    if QUIET.load(Ordering::Relaxed) {
        return;
    }
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak('{}')",
        text.replace('\'', "''")
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(0x0800_0000)
        .spawn();
}

fn foreground_pid() -> Option<u32> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
}

/// Keep the screen and PC on until dropped: nobody touches the mouse during a test.
struct Awake;
impl Awake {
    fn new() -> Self {
        // ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
        unsafe { SetThreadExecutionState(0x8000_0003) };
        Self
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        unsafe { SetThreadExecutionState(0x8000_0000) };
    }
}

/// FurMark, closed again when the test ends.
struct Scene(Child);
impl Drop for Scene {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn is_furmark(exe: &Path) -> bool {
    exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("furmark.exe")) && exe.is_file()
}

/// Open FurMark over the whole main screen, uncapped, and wait for its window.
fn open_furmark(exe: &Path) -> Result<Scene, String> {
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let child = Command::new(exe)
        .args(["--demo", "furmark-gl", "--fullscreen", "--width", &w.to_string(), "--height", &h.to_string()])
        // It closes itself after two hours, longer than any test, in case nothing else does.
        .args(["--vsync", "0", "--no-osi", "--no-score-box", "--no-gpumon", "--max-time", "7200"])
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("FurMark didn't open: {e}"))?;
    crate::ffmpeg::adopt(&child);
    let scene = Scene(child);
    let until = Instant::now() + Duration::from_secs(20);
    while control::windows_of(&[scene.0.id()]).is_empty() {
        if Instant::now() > until || !alive(scene.0.id()) {
            return Err("FurMark didn't open its window.".into());
        }
        thread::sleep(Duration::from_millis(250));
    }
    Ok(scene)
}

fn alive(pid: u32) -> bool {
    measure::exe_of(pid).is_some()
}

/// What usually keeps a recorder from starting by itself.
fn fix(app: App) -> &'static str {
    match app {
        App::Rewind => "",
        App::Obs => "In OBS, open Settings, Output, Replay Buffer and turn it on, then run the test again.",
        App::Nvidia => "In the NVIDIA App, open Settings and turn on the NVIDIA overlay, then run the test again.",
        App::Medal | App::Ascent => "It only records games it recognizes, and FurMark usually isn't one. Measure it in a real game instead.",
    }
}

/// A different order each round (xorshift seeded from the clock).
fn shuffle(v: &mut [App], seed: &mut u64) {
    for i in (1..v.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        v.swap(i, (*seed % (i as u64 + 1)) as usize);
    }
}

struct Ctx {
    app: AppHandle,
    game: u32,
    log: Option<FrameLog>,
    /// Running by itself: a recorder that needs help is left out instead of asking.
    alone: bool,
    /// FurMark, while running by itself. Closes when the test ends.
    scene: Option<Scene>,
    /// Instant Replay was on before the test (it only shows with FurMark in front).
    nvidia_on: bool,
    secs: u32,
    t0: Option<Instant>,
    total: usize,
    done: usize,
    step: String,
}

impl Ctx {
    fn progress(&self, detail: &str, waiting: bool) {
        let _ = self.app.emit(
            "bench-progress",
            Progress { step: self.step.clone(), detail: detail.into(), waiting_for_user: waiting, done: self.done, total: self.total },
        );
    }
    fn check(&self) -> Result<(), String> {
        if CANCEL.load(Ordering::Relaxed) {
            return Err("Test cancelled.".into());
        }
        if !alive(self.game) {
            return Err("The game closed, so the test stopped.".into());
        }
        Ok(())
    }
    /// Sleep in small steps so cancel / game exit is noticed quickly.
    fn wait(&self, secs: u64) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < until {
            self.check()?;
            thread::sleep(Duration::from_millis(250));
        }
        Ok(())
    }
    /// Wait until `app` is (or stops) using the video encoder, up to `secs`.
    fn wait_encoding(&self, app: App, on: bool, secs: u64) -> Result<bool, String> {
        let until = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < until {
            self.check()?;
            if (measure::encoder_use(app) > ENCODING) == on {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Make sure the game is in front before a run.
    fn game_in_front(&self) -> Result<bool, String> {
        if foreground_pid() == Some(self.game) {
            return Ok(true);
        }
        if self.alone {
            control::focus(self.game);
        } else {
            say("Switch back to your game.");
            self.progress("Switch back to your game.", true);
        }
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until {
            self.check()?;
            if foreground_pid() == Some(self.game) {
                thread::sleep(Duration::from_secs(2));
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(250));
        }
        Ok(false)
    }

    /// One measured run, checked. `app` None = baseline.
    fn run(&mut self, round: u32, app: Option<App>) -> Result<Run, String> {
        let what = app.map(name).unwrap_or("nothing");
        let in_front = self.game_in_front()?;
        let mut excluded = None;
        if !in_front {
            excluded = Some("The game wasn't the window in front.".to_string());
        }
        if app.is_none() {
            // A clean baseline: no recorder may be encoding.
            let on: Vec<&str> = measure::encoder_use_all().into_iter().filter(|(_, v)| *v > ENCODING).map(|(a, _)| name(a)).collect();
            if !on.is_empty() && excluded.is_none() {
                excluded = Some(format!("{} was still recording.", on.join(" and ")));
            }
        }
        self.progress(&format!("Measuring with {what} recording. Leave the game in front."), false);
        let t0 = *self.t0.get_or_insert_with(Instant::now);
        let at_secs = t0.elapsed().as_secs_f64();
        let (game, mut ticks, mut away) = (self.game, 0u32, 0u32);
        let w = measure::measure_with(self.secs, self.log.as_ref().map(|log| (game, log)), || {
            ticks += 1;
            if foreground_pid() != Some(game) {
                away += 1;
            }
        });
        self.check()?;
        if excluded.is_none() {
            if w.frames.is_none() {
                excluded = Some("No frames were measured.".into());
            } else if away * 10 > ticks.max(1) {
                excluded = Some("You switched away from the game during this run.".into());
            } else if let Some(a) = app {
                if w.apps.get(&a).map(|u| u.encoder_percent).unwrap_or(0.0) <= ENCODING {
                    excluded = Some(format!("{} wasn't recording for the whole run.", name(a)));
                }
            }
        }
        self.done += 1;
        Ok(Run { round, app, at_secs, frames: w.frames, apps: w.apps, excluded })
    }

    /// Instant Replay only records the game in front: behind another window it looks off when it's on.
    fn nvidia_needs_front(&self) {
        if self.alone && foreground_pid() != Some(self.game) {
            control::focus(self.game);
            thread::sleep(Duration::from_secs(3));
        }
    }

    /// Start a recorder. Ok(false) if it never started encoding.
    fn turn_on(&self, app: App, round: u32, rounds: u32) -> Result<bool, String> {
        let r = if rounds > 1 { format!("Round {round} of {rounds}. ") } else { String::new() };
        match app {
            App::Rewind => {
                self.progress("Starting Hindsight's replay buffer…", false);
                set_rewind_buffer(&self.app, true);
                self.wait_encoding(App::Rewind, true, 20)
            }
            App::Obs => {
                if measure::encoder_use(App::Obs) > ENCODING {
                    return Ok(true);
                }
                self.progress("Starting OBS with its replay buffer…", false);
                if self.alone && obs_running() {
                    close_obs();
                }
                if !obs_running() && launch_obs() && self.wait_encoding(App::Obs, true, 30)? {
                    return Ok(true);
                }
                if self.alone {
                    // Idle, it would still weigh on the other recorders' runs.
                    close_obs();
                    return Ok(false);
                }
                // OBS runs as administrator, or was open without its replay buffer.
                say(&format!("{r}Start OBS and turn on its replay buffer now."));
                self.progress("Start OBS and turn on its replay buffer.", true);
                self.wait_encoding(App::Obs, true, 90)
            }
            App::Nvidia => {
                self.nvidia_needs_front();
                if measure::encoder_use(App::Nvidia) > ENCODING {
                    return Ok(true);
                }
                let keys = control::nvidia_shortcut();
                self.progress(&format!("Turning on Instant Replay (pressing {})…", control::shortcut_name(&keys)), false);
                control::press(&keys);
                if self.wait_encoding(App::Nvidia, true, 12)? {
                    return Ok(true);
                }
                if self.alone {
                    // Back to how it was, if the press did something Hindsight can't see.
                    control::press(&keys);
                    return Ok(false);
                }
                // The shortcut didn't take (NVIDIA overlay off, or it ignores simulated keys).
                let k = control::shortcut_name(&keys);
                say(&format!("{r}Hindsight couldn't turn on Instant Replay. Press {} now.", k.replace('+', ", ")));
                self.progress(&format!("Turn on Instant Replay: press {k}."), true);
                self.wait_encoding(App::Nvidia, true, 60)
            }
            App::Medal | App::Ascent => {
                let n = name(app);
                if measure::encoder_use(app) > ENCODING {
                    return Ok(true);
                }
                self.progress(&format!("Opening {n}…"), false);
                // Open but not recording: restart it so it starts.
                if control::running(app) {
                    control::close(app);
                }
                if control::open(app, self.game) && self.wait_encoding(app, true, 45)? {
                    control::focus(self.game);
                    return Ok(true);
                }
                control::focus(self.game);
                if self.alone {
                    control::close(app);
                    return Ok(false);
                }
                say(&format!("{r}{n} isn't recording. Turn on recording in {n} now."));
                self.progress(&format!("{n} isn't recording. Open it and turn recording on."), true);
                self.wait_encoding(app, true, 60)
            }
        }
    }

    /// Stop a recorder. Ok(false) if it's still encoding.
    fn turn_off(&self, app: App) -> Result<bool, String> {
        match app {
            App::Rewind => {
                set_rewind_buffer(&self.app, false);
                self.wait_encoding(App::Rewind, false, 15)
            }
            App::Obs => {
                if close_obs() {
                    return Ok(true);
                }
                say("Close OBS now.");
                self.progress("Close OBS (it runs as administrator, so Hindsight can't).", true);
                self.wait_encoding(App::Obs, false, 60)
            }
            App::Nvidia => {
                self.nvidia_needs_front();
                if measure::encoder_use(App::Nvidia) <= ENCODING {
                    return Ok(true);
                }
                let keys = control::nvidia_shortcut();
                self.progress("Turning off Instant Replay…", false);
                control::press(&keys);
                if self.wait_encoding(App::Nvidia, false, 12)? {
                    return Ok(true);
                }
                let k = control::shortcut_name(&keys);
                say(&format!("Hindsight couldn't turn off Instant Replay. Press {} now.", k.replace('+', ", ")));
                self.progress(&format!("Turn off Instant Replay: press {k}."), true);
                self.wait_encoding(App::Nvidia, false, 45)
            }
            App::Medal | App::Ascent => {
                let n = name(app);
                self.progress(&format!("Closing {n}…"), false);
                if control::close(app) {
                    return self.wait_encoding(app, false, 10);
                }
                say(&format!("Close {n} now."));
                self.progress(&format!("Close {n} (Hindsight couldn't)."), true);
                self.wait_encoding(app, false, 60)
            }
        }
    }
}

fn set_rewind_buffer(app: &AppHandle, on: bool) {
    let mut s = crate::settings_of(app);
    if s.buffer_enabled != on {
        s.buffer_enabled = on;
        let _ = crate::set_settings(app.clone(), s);
    }
}

/// Close OBS. Returns false if it's still running (e.g. it runs as
/// administrator, which a normal app isn't allowed to close).
pub(crate) fn close_obs() -> bool {
    let _ = Command::new("taskkill").args(["/IM", "obs64.exe"]).creation_flags(0x0800_0000).output();
    let until = Instant::now() + Duration::from_secs(6);
    while Instant::now() < until && obs_running() {
        thread::sleep(Duration::from_millis(300));
    }
    // OBS asks before quitting while its replay buffer runs; it was started
    // with --disable-shutdown-check, so ending it is safe.
    if obs_running() {
        let _ = Command::new("taskkill").args(["/F", "/IM", "obs64.exe"]).creation_flags(0x0800_0000).output();
        thread::sleep(Duration::from_secs(1));
        if !obs_running() {
            if let Some(d) = std::env::var_os("APPDATA") {
                forget_forced_close(&PathBuf::from(d).join("obs-studio").join(".sentinel"));
            }
        }
    }
    !obs_running()
}

/// Start OBS minimized with its replay buffer running (the user's own OBS
/// settings). Returns false if Windows refuses because OBS is set to "Run as
/// administrator" (error 740): then the user starts it themselves.
/// OBS leaves a "run_…" file behind when it's ended by force, and its next start would ask about
/// Safe Mode instead of recording. The newest is the run just ended; older ones are real crashes.
fn forget_forced_close(dir: &Path) {
    let Ok(files) = std::fs::read_dir(dir) else { return };
    let runs = files.flatten().filter(|f| f.file_name().to_string_lossy().starts_with("run_"));
    if let Some(f) = runs.max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok()) {
        let _ = std::fs::remove_file(f.path());
    }
}
pub(crate) fn launch_obs() -> bool {
    launch_obs_with(true)
}

fn launch_obs_with(replay_buffer: bool) -> bool {
    let mut args = vec!["--minimize-to-tray", "--disable-shutdown-check", "--disable-updater"];
    if replay_buffer {
        args.insert(0, "--startreplaybuffer");
    }
    match Command::new(OBS_EXE)
        .args(&args)
        .current_dir(Path::new(OBS_EXE).parent().unwrap())
        .spawn()
    {
        Ok(_) => true,
        Err(e) => {
            crate::log!("[rewind] couldn't start OBS: {e}");
            false
        }
    }
}

fn obs_running() -> bool {
    measure::app_pids().get(&App::Obs).is_some_and(|p| !p.is_empty())
}

pub fn start(app: AppHandle, opts: Options) -> Result<(), String> {
    if opts.furmark.as_deref().is_some_and(|f| !is_furmark(f)) {
        return Err("Choose FurMark's furmark.exe first.".into());
    }
    if RUNNING.swap(true, Ordering::Relaxed) {
        return Err("A performance test is already running.".into());
    }
    CANCEL.store(false, Ordering::Relaxed);
    QUIET.store(opts.furmark.is_some(), Ordering::Relaxed);
    thread::spawn(move || {
        let _awake = Awake::new();
        let restore_buffer = crate::settings_of(&app).buffer_enabled;
        let nvidia_was_on = measure::encoder_use(App::Nvidia) > ENCODING;
        let was_open = [App::Medal, App::Ascent].map(|a| (a, control::running(a)));
        let obs_was = (obs_running(), measure::encoder_use(App::Obs) > ENCODING);
        let report = run(&app, &opts);
        set_rewind_buffer(&app, restore_buffer);
        // Leave the others the way they were before the test.
        if opts.compare.contains(&App::Nvidia) && (measure::encoder_use(App::Nvidia) > ENCODING) != nvidia_was_on {
            control::press(&control::nvidia_shortcut());
        }
        if opts.compare.contains(&App::Obs) && obs_was.0 && !obs_running() {
            launch_obs_with(obs_was.1);
        }
        for (a, open) in was_open.into_iter().filter(|(a, _)| opts.compare.contains(a)) {
            match (open, control::running(a)) {
                (true, false) => {
                    control::open(a, 0);
                }
                (false, true) => {
                    control::close(a);
                }
                _ => {}
            }
        }
        if report.error.is_none() {
            say("Performance test finished. Switch back to Hindsight to see the results.");
        }
        // Kept, so the numbers outlive the app closing.
        if let (Ok(file), Ok(json)) = (crate::data_file(&app, "last_benchmark.json"), serde_json::to_vec_pretty(&report)) {
            let _ = std::fs::write(file, json);
        }
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(report.clone());
        let _ = app.emit("bench-done", report);
        RUNNING.store(false, Ordering::Relaxed);
    });
    Ok(())
}

fn run(app: &AppHandle, opts: &Options) -> Report {
    let secs = opts.seconds.clamp(10, 120);
    let rounds = opts.rounds.clamp(1, 10);
    let mut compare: Vec<App> = vec![App::Rewind];
    compare.extend(opts.compare.iter().copied().filter(|a| *a != App::Rewind));
    compare.dedup();

    let s = crate::settings_of(app);
    let st = app.state::<crate::AppState>().engine.status();
    let mut settings = vec![recorders::rewind(&s, (st.width, st.height))];
    settings.extend(compare.iter().skip(1).map(|&a| recorders::read(a)));

    let mut report = Report {
        game: String::new(),
        started: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        seconds: secs,
        rounds,
        cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        warmup_secs: WARMUP_SECS,
        minutes: 0.0,
        runs: Vec::new(),
        baseline: Baseline::default(),
        results: Vec::new(),
        settings,
        skipped: Vec::new(),
        warnings: Vec::new(),
        error: None,
    };
    let began = Instant::now();
    let mut ctx = Ctx {
        app: app.clone(),
        game: 0,
        log: None,
        alone: opts.furmark.is_some(),
        scene: None,
        nvidia_on: false,
        secs,
        t0: None,
        total: 1 + rounds as usize * compare.len(),
        done: 0,
        step: if opts.furmark.is_some() { "Getting ready".into() } else { "Switch to your game".into() },
    };
    if let Err(e) = run_rounds(&mut ctx, &mut report, &compare, rounds, opts.furmark.as_deref()) {
        if e != "Test cancelled." {
            say(&e);
        }
        report.error = Some(e);
        if compare.contains(&App::Obs) {
            let _ = close_obs();
        }
    }
    if ctx.scene.is_some() && (ctx.nvidia_on || compare.contains(&App::Nvidia)) {
        ctx.nvidia_needs_front();
        if (measure::encoder_use(App::Nvidia) > ENCODING) != ctx.nvidia_on {
            control::press(&control::nvidia_shortcut());
        }
    }
    ctx.scene = None;
    report.minutes = began.elapsed().as_secs_f64() / 60.0;
    report.baseline = stats::baseline(&report.runs);
    report.results = compare.iter().map(|&a| stats::compare(&report.runs, a)).collect();
    report.warnings = stats::warnings(&report.baseline, &report.results);
    if opts.furmark.is_some() {
        report.warnings.push("Measured in FurMark, which keeps the graphics card fully busy and hardly uses the processor. A real game can lose more or less.".into());
    }
    report.warnings.extend(recorders::mismatches(&report.settings));
    let left_out = report.runs.iter().filter(|r| r.excluded.is_some()).count();
    if left_out > 0 {
        report.warnings.push(format!("{left_out} of {} runs failed a check and were left out (see All runs).", report.runs.len()));
    }
    report
}

/// The game is whatever is in front after a countdown.
fn find_game(ctx: &mut Ctx, report: &mut Report) -> Result<(), String> {
    say("Switch to your game now. The performance test starts in ten seconds.");
    for i in (1..=10).rev() {
        if CANCEL.load(Ordering::Relaxed) {
            return Err("Test cancelled.".into());
        }
        ctx.progress(&format!("Starting in {i}…"), true);
        thread::sleep(Duration::from_secs(1));
    }
    let game = foreground_pid().ok_or("No game was in front.")?;
    let exe = measure::exe_of(game).unwrap_or_default();
    let lower = exe.to_ascii_lowercase();
    if ["hindsight.exe", "rewind.exe", "explorer.exe", "msedgewebview2.exe", "claude.exe"].contains(&lower.as_str()) {
        return Err("No game was in front. Start a game, click Start, then switch to the game.".into());
    }
    report.game = exe.trim_end_matches(".exe").to_string();
    ctx.game = game;
    Ok(())
}

fn run_rounds(ctx: &mut Ctx, report: &mut Report, compare: &[App], rounds: u32, furmark: Option<&Path>) -> Result<(), String> {
    // 1. Windows' question comes first, while they're still looking at Hindsight.
    ctx.progress("Windows asks if Hindsight may measure your frame rate. Choose Yes.", true);
    ctx.log = Some(FrameLog::start(&presentmon(&ctx.app))?);
    match furmark {
        Some(exe) => {
            ctx.progress("Opening FurMark…", false);
            let scene = open_furmark(exe)?;
            ctx.game = scene.0.id();
            report.game = "FurMark".into();
            control::focus(ctx.game);
            ctx.scene = Some(scene);
        }
        None => find_game(ctx, report)?,
    }
    // 2. Nothing may be recording at the start.
    ctx.step = "Getting ready".into();
    ctx.progress("Stopping recorders…", false);
    for (app, v) in measure::encoder_use_all() {
        ctx.nvidia_on |= app == App::Nvidia && v > ENCODING;
        if v > ENCODING && !ctx.turn_off(app)? {
            return Err(format!("{} was still recording, so there's no clean baseline.", name(app)));
        }
    }

    // 3. Warm up, unmeasured.
    ctx.step = "Warming up".into();
    say("Warming up for twenty seconds. Leave the game in front.");
    ctx.progress(&format!("Waiting {WARMUP_SECS} s before measuring, so the game settles."), false);
    ctx.wait(WARMUP_SECS)?;

    // 4. Rounds: B, then each recorder followed by B, in a shuffled order.
    let mut seed = chrono::Local::now().timestamp_nanos_opt().unwrap_or(1) as u64 | 1;
    let mut active: Vec<App> = compare.to_vec();
    ctx.step = "Round 1: nothing recording".into();
    let r = ctx.run(1, None)?;
    report.runs.push(r);
    for round in 1..=rounds {
        let mut order = active.clone();
        shuffle(&mut order, &mut seed);
        for app in order {
            ctx.step = format!("Round {round} of {rounds}: {}", name(app));
            if !ctx.turn_on(app, round, rounds)? {
                let reason = format!("{} didn't start recording, so it was left out. {}", name(app), if ctx.alone { fix(app) } else { "" }).trim_end().to_string();
                say(&reason);
                report.skipped.push(Skip { app, reason });
                active.retain(|a| *a != app);
                ctx.total -= (rounds - round + 1) as usize;
                continue;
            }
            ctx.wait(SETTLE_ON_SECS)?;
            let r = ctx.run(round, Some(app))?;
            report.runs.push(r);
            let off = ctx.turn_off(app)?;
            if !off {
                say(&format!("{} is still recording. The next run will be left out.", name(app)));
            }
            ctx.wait(SETTLE_OFF_SECS)?;
            ctx.step = format!("Round {round} of {rounds}: nothing recording");
            let r = ctx.run(round, None)?;
            report.runs.push(r);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obs_forgets_only_the_run_just_ended() {
        let dir = std::env::temp_dir().join(format!("hs-sentinel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["run_crash", "run_ours", "other"] {
            std::fs::write(dir.join(f), "").unwrap();
            thread::sleep(Duration::from_millis(30));
        }
        forget_forced_close(&dir);
        let left = ["run_crash", "run_ours", "other"].map(|f| dir.join(f).exists());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, [true, false, true]);
    }

    /// The hands-free run's own pieces, for real: Windows asks once, FurMark opens, its frames
    /// are counted with nothing, OBS and Instant Replay recording, and everything closes again.
    /// FURMARK=path\to\furmark.exe cargo test bench_live_alone -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_live_alone() {
        let exe = PathBuf::from(std::env::var("FURMARK").expect("FURMARK=path to furmark.exe"));
        assert!(is_furmark(&exe));
        let pm = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../vendor/presentmon/PresentMon.exe"));
        let log = FrameLog::start(pm).unwrap();
        let _awake = Awake::new();
        let medal = control::running(App::Medal);
        if medal {
            println!("Medal closed: {}", control::close(App::Medal));
        }
        let scene = open_furmark(&exe).unwrap();
        let game = scene.0.id();
        control::focus(game);
        thread::sleep(Duration::from_secs(8));
        let counted = std::cell::Cell::new(true);
        let run = |what: &str| {
            let (mut ticks, mut away) = (0, 0);
            let w = measure::measure_with(6, Some((game, &log)), || {
                ticks += 1;
                away += (foreground_pid() != Some(game)) as u32;
            });
            let on: Vec<_> = w.apps.iter().filter(|(_, u)| u.encoder_percent > ENCODING).map(|(a, u)| (name(*a), u.encoder_percent.round())).collect();
            println!("{what}: {:?}, away {away} of {ticks}, encoding {on:?}", w.frames);
            counted.set(counted.get() && w.frames.is_some());
        };
        let on_by = |app: App, on: bool| {
            let until = Instant::now() + Duration::from_secs(25);
            while (measure::encoder_use(app) > ENCODING) != on && Instant::now() < until {}
            println!("{} encoding: {}", name(app), measure::encoder_use(app) > ENCODING);
        };
        run("as it is now");
        if !obs_running() && launch_obs() {
            on_by(App::Obs, true);
            control::focus(game);
            thread::sleep(Duration::from_secs(4));
            run("OBS");
            println!("OBS closed: {}", close_obs());
        }
        control::focus(game);
        thread::sleep(Duration::from_secs(3));
        let was = measure::encoder_use(App::Nvidia) > ENCODING;
        control::press(&control::nvidia_shortcut());
        on_by(App::Nvidia, !was);
        thread::sleep(Duration::from_secs(4));
        run(if was { "Instant Replay off" } else { "Instant Replay on" });
        if (measure::encoder_use(App::Nvidia) > ENCODING) != was {
            control::press(&control::nvidia_shortcut());
            on_by(App::Nvidia, was);
        }
        if medal {
            control::open(App::Medal, game);
            on_by(App::Medal, true);
            control::focus(game);
            thread::sleep(Duration::from_secs(4));
            run("Medal");
            println!("Medal closed: {}", control::close(App::Medal));
        }
        drop(scene);
        if medal {
            control::open(App::Medal, 0);
        }
        assert!(!alive(game), "FurMark closed");
        assert!(counted.get(), "every run counted frames");
        let csv = log.path().to_path_buf();
        drop(log);
        assert!(!csv.exists(), "the frame log is cleaned up");
    }

    #[test]
    fn only_furmark_itself_is_opened() {
        assert!(!is_furmark(Path::new(r"C:\Windows\System32\cmd.exe")));
        assert!(!is_furmark(Path::new(r"C:\nowhere\furmark.exe")));
    }

    #[test]
    fn shuffle_keeps_every_recorder_and_varies_the_order() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..30 {
            let mut v = App::ALL.to_vec();
            shuffle(&mut v, &mut seed);
            let mut sorted = v.clone();
            sorted.sort_by_key(|a| *a as u8);
            assert_eq!(sorted, App::ALL.to_vec());
            seen.insert(v);
        }
        assert!(seen.len() > 5, "only {} different orders", seen.len());
    }
}
