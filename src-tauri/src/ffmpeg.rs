//! Finding and running the bundled ffmpeg / ffprobe.

use std::ffi::c_void;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Win32::Foundation::HANDLE;
#[cfg(windows)]
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
    JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectCpuRateControlInformation, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
#[cfg(windows)]
use windows::core::PCWSTR;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Games always win CPU time over capture and exports.
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
/// Background work (background.rs) only gets time nothing else wants.
#[cfg(windows)]
const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;

static DIR: OnceLock<PathBuf> = OnceLock::new();
static JOB: OnceLock<usize> = OnceLock::new();
/// The job background ffmpegs are in as well: together they get `background::share`.
#[cfg(windows)]
static GENTLE_JOB: OnceLock<usize> = OnceLock::new();

/// Use the copy bundled next to the app, or the one in vendor/ during development.
pub fn init(resource_dir: Option<PathBuf>) {
    // Development fallback only: release builds don't carry this folder's path.
    #[cfg(debug_assertions)]
    let dev = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../vendor/ffmpeg/bin"));
    #[cfg(not(debug_assertions))]
    let dev = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("ffmpeg"))).unwrap_or_default();
    let dir = match resource_dir.map(|r| r.join("ffmpeg")) {
        Some(d) if d.join("ffmpeg.exe").exists() => d,
        _ => dev,
    };
    let _ = DIR.set(dir);
}

/// For tests that encode or decode real video: skip them where there's no real
/// ffmpeg or no NVIDIA GPU (GitHub's test machines set HINDSIGHT_NO_MEDIA). On a
/// developer's PC they all run.
#[cfg(test)]
pub fn skip_media_tests() -> bool {
    let skip = std::env::var_os("HINDSIGHT_NO_MEDIA").is_some() || !exe("ffmpeg").is_file();
    if skip {
        eprintln!("(skipped: needs ffmpeg and an NVIDIA GPU)");
    }
    skip
}

pub fn exe(name: &str) -> PathBuf {
    // ".exe" on Windows, nothing on Linux and macOS.
    DIR.get().cloned().unwrap_or_default().join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// Windows' "blocked by a security policy" (STATUS_SYSTEM_INTEGRITY_POLICY_VIOLATION):
/// Smart App Control or the like won't load ffmpeg or one of its DLLs.
const BLOCKED_CODE: i32 = 0xC0E9_0002_u32 as i32;

pub const BLOCKED: &str = "Windows is blocking Hindsight's video tool (ffmpeg), so Hindsight can't record or save clips. Smart App Control (or another security setting) stops files that aren't code-signed. In Windows Security, open App & browser control > Smart App Control settings to see if it's On. Hindsight checks again every minute.";

/// Set while Windows blocks ffmpeg: when that was last seen.
static BLOCKED_AT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

/// Programs Hindsight starts end with an error code instead of a Windows "Bad Image"
/// popup, which also kept a dead ffmpeg waiting for someone to press OK.
#[cfg(windows)]
pub fn no_error_popups() {
    use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode};
    unsafe { SetErrorMode(SetErrorMode(SEM_FAILCRITICALERRORS) | SEM_FAILCRITICALERRORS) };
}
#[cfg(not(windows))]
pub fn no_error_popups() {}

/// Did Windows block this run? Remembered, so nothing blames the clips for it.
pub fn note_blocked(status: &std::process::ExitStatus) -> bool {
    let blocked = status.code() == Some(BLOCKED_CODE);
    if blocked && BLOCKED_AT.lock().unwrap_or_else(|e| e.into_inner()).replace(Instant::now()).is_none() {
        crate::diag::event("Windows is blocking ffmpeg (0xc0e90002, Smart App Control or another security policy)");
    }
    blocked
}

/// Is Windows blocking ffmpeg? Looks again once a minute, as the block can go away.
pub fn blocked() -> bool {
    let seen = *BLOCKED_AT.lock().unwrap_or_else(|e| e.into_inner());
    match seen {
        None => false,
        Some(at) if at.elapsed() < Duration::from_secs(60) => true,
        Some(_) => run_limited("ffmpeg", &["-version"], Some(Duration::from_secs(10))).is_err(),
    }
}

/// A command with no console window, at below-normal CPU priority.
/// Is Windows shutting down, restarting or signing out? A program started then can't
/// load (Windows shows "ffmpeg.exe - Application Error (0xc0000142)"), so nothing new
/// is started; whatever ffmpeg was running finishes or is stopped with the app.
#[cfg(windows)]
pub fn windows_shutting_down() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}
#[cfg(not(windows))]
pub fn windows_shutting_down() -> bool {
    false
}

pub fn cmd(name: &str) -> Command {
    if windows_shutting_down() {
        // A program that doesn't exist: the start fails quietly (an error for the
        // caller, which leaves its files as they were) instead of that popup.
        return Command::new("hindsight-not-started-windows-is-shutting-down");
    }
    let mut c = Command::new(exe(name));
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW | if crate::background::active() { IDLE_PRIORITY_CLASS } else { BELOW_NORMAL_PRIORITY_CLASS });
    c
}

/// Free space on the drive holding `path`, in bytes.
#[cfg(windows)]
pub fn free_bytes(path: &std::path::Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::HSTRING;
    // Walk up to a folder that exists (the clips folder may not be created yet).
    let mut p = path.to_path_buf();
    while !p.exists() {
        p = p.parent()?.to_path_buf();
    }
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(p.as_os_str()), Some(&mut free), None, None).ok()? };
    Some(free)
}
#[cfg(not(windows))]
/// Linux / macOS: `df` for now (statvfs in phase 2).
pub fn free_bytes(path: &std::path::Path) -> Option<u64> {
    let mut p = path.to_path_buf();
    while !p.exists() {
        p = p.parent()?.to_path_buf();
    }
    let out = Command::new("df").arg("-k").arg(&p).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let kb: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb * 1024)
}

/// Turn string literals into an argument list that can also hold paths.
pub fn args(a: &[&str]) -> Vec<std::ffi::OsString> {
    a.iter().map(|s| s.into()).collect()
}

/// ffmpeg's default AAC search ("twoloop") can loop forever on some audio
/// (seen with a 44.1 kHz mic resampled to 48 kHz, build N-128198). The
/// "fast" coder never does and sounds the same at Hindsight's bitrates, so
/// every AAC encode uses it.
pub const AAC_SAFE: [&str; 2] = ["-aac_coder", "fast"];

/// Add `-aac_coder fast` after every `-c:a aac` / `-c:a:N aac` / `-acodec aac`.
pub fn safe_aac<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> Vec<std::ffi::OsString> {
    let mut out = Vec::with_capacity(args.len() + 2);
    let mut prev_was_acodec = false;
    for a in args {
        let a = a.as_ref();
        out.push(a.to_os_string());
        let s = a.to_string_lossy();
        if prev_was_acodec && s == "aac" {
            out.extend(AAC_SAFE.iter().map(|x| x.into()));
        }
        prev_was_acodec = s == "-acodec" || s == "-c:a" || s.starts_with("-c:a:") || s == "-codec:a";
    }
    out
}

/// Run to completion; Ok(stdout) on success, Err(last stderr lines) on failure.
pub fn run<S: AsRef<std::ffi::OsStr>>(name: &str, args: &[S]) -> Result<String, String> {
    run_limited(name, args, None)
}

thread_local! {
    /// Set by `with_progress`: told how many seconds of output each ffmpeg run on
    /// this thread has written so far.
    static PROGRESS: std::cell::RefCell<Option<Box<dyn Fn(f64)>>> = const { std::cell::RefCell::new(None) };
    /// What part of the bar the ffmpeg runs now fill: reported = from + secs * share.
    static STAGE: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((0.0, 1.0)) };
}

/// The ffmpeg runs from here on fill only part of the progress bar: `from` seconds
/// plus `share` of each second they write. For a job that may need two goes (a quick
/// trim, then a full re-encode if that doesn't check out), so the second go still
/// moves the bar instead of it sitting near the end. Stages nest: inside another
/// stage, `from` and `share` are of that stage's part (a Short's trim, made in its first
/// part of the bar, may itself be a quick trim and then a re-encode). Back to the stage
/// around it (or the whole bar) when dropped.
pub fn stage(from: f64, share: f64) -> Stage {
    let outer = STAGE.with(|s| s.get());
    STAGE.with(|s| s.set((outer.0 + from * outer.1, share * outer.1)));
    Stage(outer)
}
pub struct Stage((f64, f64));
impl Drop for Stage {
    fn drop(&mut self) {
        STAGE.with(|s| s.set(self.0));
    }
}

/// Tell the progress bar this many seconds are done, in the current stage's part of it.
/// A stage with no share (`stage(x, 0.0)`) keeps the runs inside it quiet.
pub fn report_secs(secs: f64) {
    let (from, share) = STAGE.with(|s| s.get());
    if share > 0.0 {
        report_raw(from + secs * share);
    }
}

impl Stage {
    /// Tell the bar this many seconds are done, in the part around this stage.
    pub fn report(&self, secs: f64) {
        let (from, share) = self.0;
        if share > 0.0 {
            report_raw(from + secs * share);
        }
    }
}

/// An ffmpeg run on its own thread (alongside other work), whose progress the
/// thread that started it can pass on while it waits (`Background::wait`).
pub struct Background {
    job: std::thread::JoinHandle<Result<String, String>>,
    secs: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
pub fn spawn(args: Vec<std::ffi::OsString>) -> Background {
    let secs = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let s = secs.clone();
    let job = std::thread::spawn(move || with_progress(move |t| s.store(t.to_bits(), std::sync::atomic::Ordering::Relaxed), || run("ffmpeg", &args)));
    Background { job, secs }
}
impl Background {
    /// Wait for it, telling `report` its seconds of output a few times a second.
    pub fn wait(self, report: impl Fn(f64)) -> Result<String, String> {
        while !self.job.is_finished() {
            report(f64::from_bits(self.secs.load(std::sync::atomic::Ordering::Relaxed)));
            std::thread::sleep(Duration::from_millis(100));
        }
        self.job.join().map_err(|_| "ffmpeg step crashed".to_string())?
    }
}

fn report_raw(secs: f64) {
    PROGRESS.with(|p| {
        if let Some(report) = p.borrow().as_ref() {
            report(secs);
        }
    });
}

/// Run `f`, telling `report` how far each ffmpeg it runs (on this thread) has got,
/// in seconds of output, a few times a second. For edits' progress bars.
pub fn with_progress<T>(report: impl Fn(f64) + 'static, f: impl FnOnce() -> T) -> T {
    PROGRESS.with(|p| *p.borrow_mut() = Some(Box::new(report)));
    let out = f();
    PROGRESS.with(|p| *p.borrow_mut() = None);
    out
}

/// The last `out_time_us` in an ffmpeg `-progress` file, in seconds.
fn progress_secs(file: &std::path::Path) -> Option<f64> {
    let text = std::fs::read_to_string(file).ok()?;
    let us: i64 = text.lines().rev().find_map(|l| l.strip_prefix("out_time_us="))?.trim().parse().ok()?;
    (us >= 0).then(|| us as f64 / 1_000_000.0)
}

/// Like `run`, but kill ffmpeg and fail if it takes longer than `limit` (background work,
/// held to a share of the processor, gets four times as long).
pub fn run_limited<S: AsRef<std::ffi::OsStr>>(name: &str, args: &[S], limit: Option<Duration>) -> Result<String, String> {
    let limit = limit.map(|l| if crate::background::active() { l * 4 } else { l });
    let tracked = name == "ffmpeg" && PROGRESS.with(|p| p.borrow().is_some());
    // ffmpeg writes its progress to a small file (its stdout is sometimes the output).
    let progress_file = tracked.then(|| {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("hindsight-progress-{}-{n}.txt", std::process::id()))
    });
    let mut all: Vec<std::ffi::OsString> = Vec::new();
    if let Some(f) = &progress_file {
        all.extend(["-progress".into(), f.as_os_str().to_os_string(), "-stats_period".into(), "0.25".into()]);
    }
    all.extend(safe_aac(args));
    let mut child = cmd(name)
        .args(all)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start {name}: {e}"))?;
    adopt(&child);
    // Read both pipes on their own threads so a chatty ffmpeg can't block.
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let started = Instant::now();
    let mut last_report = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if limit.is_some_and(|l| started.elapsed() > l) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(f) = &progress_file {
                let _ = std::fs::remove_file(f);
            }
            return Err(format!("{name} got stuck and was stopped after {} s.", started.elapsed().as_secs()));
        }
        if let Some(f) = &progress_file
            && last_report.elapsed() >= Duration::from_millis(250)
        {
            last_report = Instant::now();
            if let Some(secs) = progress_secs(f) {
                report_secs(secs);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if let Some(f) = &progress_file {
        let _ = std::fs::remove_file(f);
    }
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    if status.success() {
        if BLOCKED_AT.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
            crate::diag::event("Windows lets ffmpeg run again");
            crate::encoders::forget(); // its test encodes failed because of the block
        }
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    } else if note_blocked(&status) {
        Err(BLOCKED.into())
    } else {
        let err = String::from_utf8_lossy(&stderr);
        let tail: Vec<&str> = err.lines().rev().take(4).collect();
        Err(explain_blocked(tail.into_iter().rev().collect::<Vec<_>>().join("\n")))
    }
}

/// ffmpeg couldn't create its output file, and Windows' Controlled folder access
/// ("Ransomware protection") is on: it guards Videos, Documents, Desktop… and lets
/// Hindsight make the game folder but stops ffmpeg.exe writing in it, which ffmpeg
/// reports as "No such file or directory" (a friend's saves all failed like that).
/// Said plainly, with what to do; the raw error goes to the log.
fn explain_blocked(err: String) -> String {
    if !could_be_blocked(&err) || !controlled_folder_access() {
        return err;
    }
    crate::log!("[ffmpeg] output blocked (Controlled folder access is on): {err}");
    crate::cfa::note_blocked();
    blocked_message(&exe("ffmpeg"))
}

/// ffmpeg failed to open its output file (no folder, or no permission).
fn could_be_blocked(err: &str) -> bool {
    let opening = err.contains("Error opening output") || err.contains("Could not open file");
    opening && (err.contains("No such file or directory") || err.contains("Permission denied"))
}

/// Hindsight itself couldn't write or rename a file in the clips folder. Controlled
/// folder access blocks it the same way, reported as "The system cannot find the file
/// specified" (a friend's RAM-buffer saves, 0.1.173, after allowing only ffmpeg.exe).
/// Use only where the file can't really be missing (a save, finishing an edit).
pub fn explain_own_block(err: String) -> String {
    if !own_block(&err) || !controlled_folder_access() {
        return err;
    }
    crate::log!("[rewind] write blocked (Controlled folder access is on): {err}");
    crate::cfa::note_blocked();
    let me = std::env::current_exe().unwrap_or_else(|_| "Hindsight.exe".into());
    own_blocked_message(&me, &exe("ffmpeg"))
}

/// Windows' "file not found" (2) or "access denied" (5), as Rust words its io errors.
fn own_block(err: &str) -> bool {
    err.ends_with("(os error 2)") || err.ends_with("(os error 5)")
}

fn own_blocked_message(me: &std::path::Path, ffmpeg: &std::path::Path) -> String {
    format!(
        "Windows blocked the save: Controlled folder access (ransomware protection) is on and stops Hindsight writing in this folder. In Windows Security, open Virus & threat protection > Manage ransomware protection > Allow an app through Controlled folder access, and add both {} and {} (or choose a clips folder outside Videos, Documents and Desktop in Settings).",
        me.display(),
        ffmpeg.display()
    )
}

fn blocked_message(ffmpeg: &std::path::Path) -> String {
    format!(
        "Windows blocked the save: Controlled folder access (ransomware protection) is on and stops Hindsight's video tool writing in this folder. In Windows Security, open Virus & threat protection > Manage ransomware protection > Allow an app through Controlled folder access, and add {} (or choose a clips folder outside Videos, Documents and Desktop in Settings).",
        ffmpeg.display()
    )
}

/// Smart App Control, for the diagnostics.
#[cfg(windows)]
pub fn smart_app_control() -> &'static str {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;
    let (mut v, mut len) = (0u32, 4u32);
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Control\CI\Policy"),
            w!("VerifiedAndReputablePolicyState"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut v as *mut u32).cast()),
            Some(&mut len),
        )
        .is_ok()
    };
    match (ok, v) {
        (true, 0) => "off",
        (true, 1) => "on",
        (true, 2) => "evaluation",
        _ => "unknown",
    }
}
#[cfg(not(windows))]
pub fn smart_app_control() -> &'static str {
    "not on this system"
}

/// Is Windows Security's Controlled folder access on? (1 blocks; 2 is audit only, which blocks nothing.)
#[cfg(windows)]
pub fn controlled_folder_access() -> bool {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::HSTRING;
    const KEYS: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access",
        r"SOFTWARE\Policies\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access",
    ];
    KEYS.iter().any(|k| {
        let (mut v, mut len) = (0u32, 4u32);
        let ok = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(*k),
                &HSTRING::from("EnableControlledFolderAccess"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut v as *mut u32).cast()),
                Some(&mut len),
            )
            .is_ok()
        };
        ok && v == 1
    })
}
#[cfg(not(windows))]
pub fn controlled_folder_access() -> bool {
    false
}

#[cfg(test)]
mod blocked_tests {
    use super::*;

    #[test]
    fn a_blocked_save_is_recognised() {
        // What the friend's saves said (0.1.162: the folder was made, ffmpeg.exe was blocked).
        let friend = "[out#0/matroska @ 000001ff921a0700] Error opening output C:\\Users\\x\\Videos\\Hindsight\\Desktop\\Desktop 2026-12-03 16-17-45.mkv: No such file or directory\nError opening output file C:\\Users\\x\\Videos\\Hindsight\\Desktop\\Desktop 2026-12-03 16-17-45.mkv.\nError opening output files: No such file or directory";
        assert!(could_be_blocked(friend));
        assert!(could_be_blocked("Error opening output out.mp4: Permission denied"));
        // Other failures keep their own message.
        assert!(!could_be_blocked("in.mkv: No such file or directory")); // a missing input
        assert!(!could_be_blocked("Error opening output files: Invalid argument"));
        assert!(!could_be_blocked("Conversion failed!"));
        let m = blocked_message(std::path::Path::new(r"C:\App\ffmpeg.exe"));
        assert!(m.contains("Controlled folder access") && m.contains(r"C:\App\ffmpeg.exe"), "{m}");
    }

    #[test]
    fn hindsight_itself_being_blocked_is_recognised() {
        // The 0.1.173 friend's RAM-buffer save.
        assert!(own_block("The system cannot find the file specified. (os error 2)"));
        assert!(own_block("Couldn't save the edit: Access is denied. (os error 5)"));
        assert!(!own_block("The replay buffer isn't running yet."));
        assert!(!own_block("Not enough disk space (12 MB free)."));
        let m = own_blocked_message(std::path::Path::new(r"C:\App\Hindsight.exe"), std::path::Path::new(r"C:\App\ffmpeg.exe"));
        assert!(m.contains(r"C:\App\Hindsight.exe") && m.contains(r"C:\App\ffmpeg.exe"), "{m}");
    }

    #[test]
    fn reading_the_setting_does_not_fail() {
        // On or off depends on the PC; it only has to answer.
        let _ = controlled_folder_access();
    }
}

/// Put a child in a job object so it dies with Hindsight, even if Hindsight crashes.
#[cfg(windows)]
pub fn adopt(child: &Child) {
    let raw = *JOB.get_or_init(|| unsafe {
        let Ok(job) = CreateJobObjectW(None, PCWSTR::null()) else {
            return 0;
        };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        job.0 as usize
    });
    if raw != 0 {
        unsafe {
            let _ = AssignProcessToJobObject(
                HANDLE(raw as *mut c_void),
                HANDLE(child.as_raw_handle() as *mut c_void),
            );
        }
    }
    if crate::background::active() {
        let gentle = *GENTLE_JOB.get_or_init(|| unsafe { CreateJobObjectW(None, PCWSTR::null()).map(|j| j.0 as usize).unwrap_or(0) });
        if gentle != 0 {
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(|| {
                limit_background(crate::background::share());
                crate::background::keep_share_right();
            });
            unsafe {
                let _ = AssignProcessToJobObject(HANDLE(gentle as *mut c_void), HANDLE(child.as_raw_handle() as *mut c_void));
            }
        }
    }
}

/// About one core, in percent of the processor.
pub fn one_core() -> u32 {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) as u32;
    (100 / cores).clamp(8, 25)
}

/// Hold all background ffmpegs together to this percent of the processor (0: no limit).
#[cfg(windows)]
pub fn limit_background(percent: u32) {
    let Some(&job) = GENTLE_JOB.get().filter(|j| **j != 0) else { return };
    let mut info = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default();
    if percent > 0 {
        info.ControlFlags = JOB_OBJECT_CPU_RATE_CONTROL(JOB_OBJECT_CPU_RATE_CONTROL_ENABLE.0 | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP.0);
        info.Anonymous.CpuRate = percent * 100; // in hundredths of a percent
    }
    unsafe {
        let _ = SetInformationJobObject(
            HANDLE(job as *mut c_void),
            JobObjectCpuRateControlInformation,
            &info as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
        );
    }
}
#[cfg(not(windows))]
pub fn limit_background(_percent: u32) {}

#[cfg(not(windows))]
/// Linux / macOS: ffmpeg is stopped with the app on a normal quit (dying with it
/// on a crash, like Windows' job object, is phase 2).
pub fn adopt(_child: &Child) {}

/// `Command::output`, but the program dies with Hindsight (`adopt`). Every ffmpeg
/// and ffprobe the app runs goes through this or `adopt`: one left running after
/// Hindsight closed (say, a scrub copy being made) holds its DLLs open, and the
/// next update can't replace them ("Error opening file for writing").
pub trait OutputTied {
    fn output_tied(&mut self) -> std::io::Result<std::process::Output>;
}

impl OutputTied for Command {
    fn output_tied(&mut self) -> std::io::Result<std::process::Output> {
        let child = self.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        adopt(&child);
        child.wait_with_output()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_tied_runs_and_captures_like_output() {
        init(None);
        if skip_media_tests() {
            return;
        }
        let o = cmd("ffmpeg").arg("-version").output_tied().expect("ffmpeg runs");
        assert!(o.status.success());
        assert!(String::from_utf8_lossy(&o.stdout).contains("ffmpeg version"));
    }

    /// A DLL Windows won't load ends ffmpeg with a code at once; with the popup it hung
    /// until someone pressed OK (a friend's PC, 0.1.301).
    #[cfg(windows)]
    #[test]
    fn a_dll_that_cannot_load_ends_ffmpeg_without_a_popup() {
        init(None);
        if skip_media_tests() {
            return;
        }
        // Whatever started the tests may have set this already: start from Windows' default.
        unsafe { windows::Win32::System::Diagnostics::Debug::SetErrorMode(Default::default()) };
        no_error_popups();
        let dir = std::env::temp_dir().join(format!("hindsight-bad-dll-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(exe("ffmpeg"), dir.join("ffmpeg.exe")).unwrap();
        for f in std::fs::read_dir(exe("ffmpeg").parent().unwrap()).unwrap().flatten() {
            if f.path().extension().is_some_and(|e| e == "dll") {
                std::fs::write(dir.join(f.file_name()), b"not a dll").unwrap();
            }
        }
        let mut child = Command::new(dir.join("ffmpeg.exe")).creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
        let started = Instant::now();
        let mut ended = None;
        while ended.is_none() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
            ended = child.try_wait().unwrap();
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        let status = ended.expect("ffmpeg ended by itself");
        assert_eq!(status.code(), Some(0xC000_012F_u32 as i32), "not a program file");
        assert!(!note_blocked(&status), "damaged isn't blocked");
    }

    #[cfg(windows)]
    #[test]
    fn a_block_is_remembered_until_ffmpeg_runs_again() {
        use std::os::windows::process::ExitStatusExt;
        init(None);
        if skip_media_tests() {
            return;
        }
        assert!(!note_blocked(&std::process::ExitStatus::from_raw(1)) && !blocked());
        assert!(note_blocked(&std::process::ExitStatus::from_raw(0xC0E9_0002)) && blocked());
        run("ffmpeg", &["-version"]).unwrap();
        assert!(!blocked());
        let _ = smart_app_control(); // on or off depends on the PC; it only has to answer
    }

    #[test]
    fn every_aac_encode_gets_the_safe_coder() {
        let a = safe_aac(&["-i", "x", "-c:a", "aac", "-b:a", "192k", "-c:a:1", "aac", "-c", "copy", "out.mkv"]);
        let a: Vec<String> = a.iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(
            a,
            ["-i", "x", "-c:a", "aac", "-aac_coder", "fast", "-b:a", "192k", "-c:a:1", "aac", "-aac_coder", "fast", "-c", "copy", "out.mkv"]
        );
        // Not touched: other codecs, or "aac" as a file name.
        let b = safe_aac(&["-i", "aac", "-c:a", "flac", "o.mkv"]);
        assert_eq!(b.len(), 5);
    }

    #[test]
    fn a_stuck_ffmpeg_is_stopped() {
        init(None);
        if skip_media_tests() {
            return;
        }
        let t = Instant::now();
        // -re reads in real time: this would take 60 s.
        let r = run_limited("ffmpeg", &["-hide_banner", "-nostdin", "-re", "-f", "lavfi", "-i", "anullsrc=d=60", "-f", "null", "-"], Some(Duration::from_secs(2)));
        assert!(r.unwrap_err().contains("stuck"));
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    }

    /// Replays the save that hung on 2026-10-31 (44.1 kHz mic → AAC 48 kHz)
    /// through `run`. Point REWIND_HUNG_SAVE at its .rewind-save-* folder.
    /// cargo test replays_the_hung_save -- --ignored --nocapture
    #[test]
    #[ignore]
    fn replays_the_hung_save() {
        init(None);
        let Ok(d) = std::env::var("REWIND_HUNG_SAVE") else { return };
        let d = std::path::Path::new(&d);
        let out = std::env::temp_dir().join("rewind-hung-save-replay.mkv");
        let mut a = args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "f32le", "-ar", "44100", "-ac", "1", "-i"]);
        a.push(d.join("a1.raw").into());
        a.extend(args(&["-c:a", "aac", "-b:a", "128k", "-ar", "48000"]));
        a.push(out.clone().into());
        let t = Instant::now();
        run_limited("ffmpeg", &a, Some(Duration::from_secs(60))).expect("mic track encodes");
        println!("mic track encoded in {:?}", t.elapsed());
        let _ = std::fs::remove_file(out);
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn edits_report_how_far_ffmpeg_has_got() {
        init(None);
        if skip_media_tests() {
            return;
        }
        let out = std::env::temp_dir().join(format!("rewind-progress-{}.mkv", std::process::id()));
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<f64>::new()));
        let s = seen.clone();
        let mut a = args(&["-hide_banner", "-loglevel", "error", "-y", "-re", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-t", "1.5", "-c:v", "mpeg4"]);
        a.push(out.clone().into());
        with_progress(move |secs| s.borrow_mut().push(secs), || run("ffmpeg", &a)).unwrap();
        let seen = seen.borrow();
        assert!(!seen.is_empty(), "progress was reported");
        assert!(seen.iter().all(|s| (0.0..=2.0).contains(s)), "{seen:?}");
        // Outside with_progress nothing is tracked (no -progress file).
        let mut b = args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-t", "0.2", "-c:v", "mpeg4"]);
        b.push(out.clone().into());
        run("ffmpeg", &b).unwrap();
        let _ = std::fs::remove_file(&out);
    }
}

#[cfg(test)]
mod stage_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_stage_fills_only_its_part_of_the_bar() {
        init(None);
        if skip_media_tests() {
            return;
        }
        let seen = Arc::new(Mutex::new(Vec::<f64>::new()));
        let s2 = seen.clone();
        let out = std::env::temp_dir().join(format!("hindsight-stage-{}.mp4", std::process::id()));
        with_progress(move |secs| s2.lock().unwrap_or_else(|e| e.into_inner()).push(secs), || {
            // The second half of a 20 s bar: from 10 s, half of each second written.
            let _stage = stage(10.0, 0.5);
            let mut a = args(&["-hide_banner", "-loglevel", "error", "-y", "-re", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30", "-t", "2", "-c:v", "mpeg4"]);
            a.push(out.clone().into());
            run("ffmpeg", &a).unwrap();
        });
        let _ = std::fs::remove_file(&out);
        let seen = seen.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!seen.is_empty(), "it reported");
        assert!(seen.iter().all(|s| (10.0..=12.1).contains(s)), "{seen:?}");
        // And back to the whole bar afterwards.
        assert_eq!(STAGE.with(|s| s.get()), (0.0, 1.0));
    }

    #[test]
    fn stages_nest_inside_each_other() {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let s2 = seen.clone();
        with_progress(
            move |x| s2.borrow_mut().push(x),
            || {
                let outer = stage(0.0, 0.3);
                {
                    let _inner = stage(0.0, 0.5);
                    report_secs(10.0); // half of the first 30%: 1.5
                }
                report_secs(10.0); // the outer stage again: 3
                drop(outer);
                let _second = stage(3.0, 0.7);
                report_secs(10.0); // 3 + 7 = 10
            },
        );
        assert_eq!(*seen.borrow(), vec![1.5, 3.0, 10.0]);
        assert_eq!(STAGE.with(|s| s.get()), (0.0, 1.0));
    }
}
