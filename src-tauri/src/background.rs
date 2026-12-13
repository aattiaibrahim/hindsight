//! One place for everything Hindsight does on its own while you use the PC: preparing
//! thumbnails, checking clips for damage, looking for duplicates and for clips already
//! trimmed, fingerprints for sorting.
//!
//! Each job used to start its own ffmpeg whenever it liked. On a PC with thousands of
//! clips five of them ran at once for an hour after every start, on top of everything
//! Windows does then. Now they take turns: one clip at a time between all of them, at
//! idle priority, held together to a small share of the processor (a job object's CPU
//! limit, see ffmpeg::adopt), and they wait while the PC is busy with something else.
//!
//! Reading whole clips (damage, trims, the same clip by its pictures) waits until nobody
//! has used the PC for a while (`heavy_allowed`), or until you ask for it (`start_checks`).
//!
//! Work you asked for and are looking at (opening a clip, an export) never goes through here.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex, TryLockError};
use std::time::{Duration, Instant};

static TURN: Mutex<()> = Mutex::new(());
/// When the PC was last looked at (and found free, or waited for long enough).
static LOOKED: Mutex<Option<Instant>> = Mutex::new(None);
static HURRIED: AtomicBool = AtomicBool::new(false);
static WORKING: AtomicBool = AtomicBool::new(false);
/// The checks you asked for that aren't done yet (HEALTH | TRIMS | ALIKE).
static WANTED: AtomicU8 = AtomicU8::new(0);
/// Counts the times you asked, to wake the ones napping.
static ASKED: (Mutex<u32>, Condvar) = (Mutex::new(0), Condvar::new());

pub const HEALTH: u8 = 1;
pub const TRIMS: u8 = 2;
pub const ALIKE: u8 = 4;

/// Nobody touched the mouse or keyboard for this long: the PC isn't being used.
const AWAY: Duration = Duration::from_secs(300);
/// Percent of the processor for background work while you use the PC.
const LIGHT_SHARE: u32 = 5;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Others using more of the processor than this: wait.
const BUSY: f64 = 0.6;
/// Looked at again this often.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// A PC that's always busy still gets its thumbnails, just slowly.
const WAIT_AT_MOST: Duration = Duration::from_secs(60);
/// Between two turns, so the other jobs get theirs (longer than POLL).
const REST: Duration = Duration::from_millis(150);
const POLL: Duration = Duration::from_millis(50);

/// Is this thread doing background work right now? Then ffmpeg runs gently (ffmpeg.rs).
pub fn active() -> bool {
    ACTIVE.with(|a| a.get())
}

/// You pressed the button: do these checks now, whether or not you're using the PC.
pub fn start_checks(which: u8) {
    WANTED.fetch_or(which, Ordering::SeqCst);
    *ASKED.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    ASKED.1.notify_all();
}

/// Back to only while the PC isn't used. What was read is kept.
pub fn stop_checks() {
    WANTED.store(0, Ordering::SeqCst);
}

pub fn finished(which: u8) {
    WANTED.fetch_and(!which, Ordering::SeqCst);
}

/// Did you ask for any of these, and it's not done yet?
pub fn wanted(which: u8) -> bool {
    WANTED.load(Ordering::SeqCst) & which != 0
}

/// May whole clips be read now?
pub fn heavy_allowed() -> bool {
    wanted(HEALTH | TRIMS | ALIKE) || away()
}

/// Nobody is using the PC.
pub fn away() -> bool {
    unused_for().is_some_and(|t| t >= AWAY)
}

/// Sleep, but wake up when checks are asked for. True if they were.
pub fn nap(time: Duration) -> bool {
    let g = ASKED.0.lock().unwrap_or_else(|e| e.into_inner());
    let before = *g;
    let (g, _) = ASKED.1.wait_timeout_while(g, time, |n| *n == before).unwrap_or_else(|e| e.into_inner());
    *g != before
}

/// Percent of the processor background ffmpegs may use together right now (0: no limit).
pub fn share() -> u32 {
    if HURRIED.load(Ordering::SeqCst) {
        0
    } else if heavy_allowed() {
        crate::ffmpeg::one_core()
    } else {
        LIGHT_SHARE.min(crate::ffmpeg::one_core())
    }
}

/// Keep the limit right while a long piece runs: you come back to the PC halfway, say.
pub fn keep_share_right() {
    let _ = std::thread::Builder::new().name("rewind-share".into()).spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            if WORKING.load(Ordering::SeqCst) {
                crate::ffmpeg::limit_background(share());
            }
        }
    });
}

struct Working;
impl Drop for Working {
    fn drop(&mut self) {
        ACTIVE.with(|a| a.set(false));
        WORKING.store(false, Ordering::SeqCst);
        HURRIED.store(false, Ordering::SeqCst);
    }
}

/// Do one small piece of background work (a clip, or a few quick ones) when it's this
/// job's turn. None if `stop` said so first (a game started, it was turned off).
/// Inside another piece it's simply done.
pub fn run<T>(stop: &dyn Fn() -> bool, work: impl FnOnce() -> T) -> Option<T> {
    if active() {
        return Some(work());
    }
    let turn = loop {
        if stop() {
            return None;
        }
        match TURN.try_lock() {
            Ok(t) => break t,
            Err(TryLockError::Poisoned(p)) => break p.into_inner(),
            Err(TryLockError::WouldBlock) => std::thread::sleep(POLL),
        }
    };
    if !wait_until_free(stop) {
        return None;
    }
    let out = {
        // A "hurry" meant for an earlier piece isn't for this one.
        HURRIED.store(false, Ordering::SeqCst);
        crate::ffmpeg::limit_background(share());
        WORKING.store(true, Ordering::SeqCst);
        ACTIVE.with(|a| a.set(true));
        let _working = Working;
        work()
    };
    drop(turn);
    std::thread::sleep(REST);
    Some(out)
}

/// Someone is waiting for the piece being worked on (you opened the clip whose preview
/// copy is being made): no limit until it's done.
pub fn hurry() {
    if !HURRIED.swap(true, Ordering::SeqCst) {
        crate::ffmpeg::limit_background(0);
    }
}

/// Wait while the rest of the PC is busy. Called with the turn held, so none of our own
/// background work counts. False if `stop` said so.
fn wait_until_free(stop: &dyn Fn() -> bool) -> bool {
    // You're waiting for it.
    if wanted(HEALTH | TRIMS | ALIKE) {
        return !stop();
    }
    if LOOKED.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < LOOK_EVERY) {
        return true;
    }
    let from = Instant::now();
    while from.elapsed() < WAIT_AT_MOST {
        if stop() {
            return false;
        }
        match cpu_use(Duration::from_secs(1)) {
            Some(u) if u > BUSY => std::thread::sleep(Duration::from_secs(4)),
            _ => break,
        }
    }
    *LOOKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    !stop()
}

/// How much of the processor the whole PC used over `time` (0..1).
#[cfg(windows)]
fn cpu_use(time: Duration) -> Option<f64> {
    let (idle0, all0) = cpu_times()?;
    std::thread::sleep(time);
    let (idle1, all1) = cpu_times()?;
    let all = all1.saturating_sub(all0);
    (all > 0).then(|| 1.0 - idle1.saturating_sub(idle0) as f64 / all as f64)
}
#[cfg(not(windows))]
fn cpu_use(_time: Duration) -> Option<f64> {
    None
}

/// How long ago the mouse or keyboard was last used.
#[cfg(windows)]
fn unused_for() -> Option<Duration> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // Both wrap around every 49 days, together.
    unsafe { GetLastInputInfo(&mut i).as_bool().then(|| Duration::from_millis(GetTickCount().wrapping_sub(i.dwTime) as u64)) }
}
#[cfg(not(windows))]
fn unused_for() -> Option<Duration> {
    // Not known here: as before, whenever the PC is free.
    Some(AWAY)
}

/// (idle, total) processor time since the PC started.
#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    let n = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    // Windows counts idle time as kernel time too.
    Some((n(idle), n(kernel) + n(user)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn jobs_take_turns_and_all_get_one() {
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let jobs: Vec<_> = (0..4)
            .map(|_| {
                let (now, most) = (now.clone(), most.clone());
                std::thread::spawn(move || {
                    for _ in 0..3 {
                        run(&|| false, || {
                            assert!(active());
                            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                            // A piece inside a piece doesn't wait for itself.
                            assert_eq!(run(&|| false, || 7), Some(7));
                            assert!(active());
                            std::thread::sleep(Duration::from_millis(20));
                            now.fetch_sub(1, Ordering::SeqCst);
                        })
                        .unwrap();
                        assert!(!active());
                    }
                })
            })
            .collect();
        jobs.into_iter().for_each(|j| j.join().unwrap());
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stops_instead_of_waiting() {
        assert_eq!(run(&|| true, || 1), None);
    }

    #[test]
    fn asked_for_checks_run_at_once() {
        assert!(!nap(Duration::from_millis(30)));
        let napping = std::thread::spawn(|| nap(Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        start_checks(HEALTH | TRIMS);
        assert!(napping.join().unwrap() && t.elapsed() < Duration::from_secs(5));
        assert!(heavy_allowed() && wanted(HEALTH) && !wanted(ALIKE));
        finished(HEALTH);
        assert!(heavy_allowed() && !wanted(HEALTH), "trims still to do");
        stop_checks();
        assert_eq!(heavy_allowed(), away());
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_processor() {
        let u = cpu_use(Duration::from_millis(300)).unwrap();
        assert!((0.0..=1.0).contains(&u), "{u}");
    }

    /// A background ffmpeg is held to its share; the same one isn't when someone waits for it.
    #[cfg(windows)]
    #[test]
    fn background_ffmpeg_is_held_to_its_share() {
        use crate::ffmpeg::OutputTied;
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        // Seconds of work on several cores: Windows evens the limit out over a second or
        // so, so a shorter run wouldn't show it.
        let go = || {
            let t = Instant::now();
            let o = crate::ffmpeg::cmd("ffmpeg")
                .args(["-hide_banner", "-benchmark", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60", "-t", "20", "-vf", "noise=alls=20:allf=t,gblur=sigma=3", "-f", "null", "-"])
                .output_tied()
                .unwrap();
            assert!(o.status.success());
            let text = String::from_utf8_lossy(&o.stderr).into_owned();
            let secs = |k: &str| text.split(k).nth(1).and_then(|s| s.split('s').next()).and_then(|s| s.parse::<f64>().ok()).unwrap();
            let cores = std::thread::available_parallelism().unwrap().get() as f64;
            (secs("utime=") + secs("stime=")) / t.elapsed().as_secs_f64() / cores
        };
        let free = go();
        let held = run(&|| false, go).unwrap();
        println!("share of the processor: {:.1}% on its own, {:.1}% in the background", free * 100.0, held * 100.0);
        // About one core at most, however long nobody used this PC.
        let cap = share() as f64 / 100.0;
        assert!(held < cap * 1.6, "{held} over {cap}");
        assert!(free > held * 1.5);
        let hurried = run(&|| false, || { hurry(); go() }).unwrap();
        assert!(hurried > held * 1.5, "{hurried}");
        assert!(run(&|| false, go).unwrap() < cap * 1.6, "limited again afterwards");
    }
}
