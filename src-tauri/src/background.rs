//! One place for everything Hindsight does on its own while you use the PC: preparing
//! thumbnails, checking clips for damage, looking for duplicates and for clips already
//! trimmed, fingerprints for sorting.
//!
//! Each job used to start its own ffmpeg whenever it liked. On a PC with thousands of
//! clips five of them ran at once for an hour after every start, on top of everything
//! Windows does then. Now they take turns: one clip at a time between all of them, at
//! idle priority, held to about one processor core together (a job object's CPU limit,
//! see ffmpeg::adopt), and they wait while the PC is busy with something else.
//!
//! Work you asked for and are looking at (opening a clip, an export) never goes through here.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

static TURN: Mutex<()> = Mutex::new(());
/// When the PC was last looked at (and found free, or waited for long enough).
static LOOKED: Mutex<Option<Instant>> = Mutex::new(None);
static HURRIED: AtomicBool = AtomicBool::new(false);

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

struct Working;
impl Drop for Working {
    fn drop(&mut self) {
        ACTIVE.with(|a| a.set(false));
        if HURRIED.swap(false, Ordering::SeqCst) {
            crate::ffmpeg::limit_background(true);
        }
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
        if HURRIED.swap(false, Ordering::SeqCst) {
            crate::ffmpeg::limit_background(true);
        }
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
        crate::ffmpeg::limit_background(false);
    }
}

/// Wait while the rest of the PC is busy. Called with the turn held, so none of our own
/// background work counts. False if `stop` said so.
fn wait_until_free(stop: &dyn Fn() -> bool) -> bool {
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
                .args(["-hide_banner", "-benchmark", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60", "-t", "30", "-vf", "noise=alls=20:allf=t,gblur=sigma=3", "-f", "null", "-"])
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
        let cap = crate::ffmpeg::background_share() as f64 / 100.0;
        assert!(held < cap * 1.5, "{held} over {cap}");
        assert!(free > held * 1.5);
        let hurried = run(&|| false, || { hurry(); go() }).unwrap();
        assert!(hurried > held * 1.5, "{hurried}");
        assert!(run(&|| false, go).unwrap() < cap * 1.5, "limited again afterwards");
    }
}
