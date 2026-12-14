//! Back to Desktop Duplication after the backup was needed.
//!
//! Windows Graphics Capture is the backup, and some PCs show Windows' yellow border
//! around the screen for as long as it runs, even when told not to. So it's only for
//! the game that needed it: once that game has closed and nothing has filled the screen
//! for a minute, the recorder goes back. The replay buffer carries over.
//!
//! Where Desktop Duplication really doesn't work (a screen turned on its side, or one
//! Windows keeps interrupting), each try waits twice as long as the one before.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::duplication::{self, Duplication};

const FIRST_WAIT: Duration = Duration::from_secs(60);
/// The wait doubles this many times at most (to about half an hour).
const MOST_DOUBLINGS: u32 = 5;
/// Going well for this long: the next time starts from the first wait again.
const GOING_WELL: Duration = Duration::from_secs(10 * 60);

/// When to go back. No Windows in here, so it can be tested.
struct Comeback {
    calm_since: Option<Instant>,
    tries: u32,
    back_at: Option<Instant>,
}

impl Comeback {
    const fn new() -> Comeback {
        Comeback { calm_since: None, tries: 0, back_at: None }
    }

    /// The recorder isn't on the backup.
    fn normal(&mut self, now: Instant) {
        self.calm_since = None;
        if self.back_at.is_some_and(|t| now - t >= GOING_WELL) {
            (self.tries, self.back_at) = (0, None);
        }
    }

    /// On the backup: has it been calm for long enough to try?
    fn due(&mut self, now: Instant, busy: bool) -> bool {
        if busy {
            self.calm_since = None;
            return false;
        }
        let since = *self.calm_since.get_or_insert(now);
        now - since >= FIRST_WAIT * (1 << self.tries.min(MOST_DOUBLINGS))
    }

    fn tried(&mut self, now: Instant, worked: bool) {
        self.tries += 1;
        self.calm_since = None;
        self.back_at = worked.then_some(now);
    }
}

static STATE: Mutex<(Comeback, Option<u32>)> = Mutex::new((Comeback::new(), None));

/// Once a supervisor tick while the screen is recorded. `busy`: recording or streaming,
/// which a restart would cut. True = start the recorder over now, it gets Desktop
/// Duplication again.
pub fn step(monitor: &str, busy: bool) -> bool {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (comeback, game) = &mut *st;
    if !super::capture::on_backup() {
        *game = None;
        comeback.normal(Instant::now());
        return false;
    }
    // The last game that filled a screen, until it closes: tabbing out isn't the end of it.
    match crate::games::filling_pid() {
        Some(pid) => *game = Some(pid),
        None => *game = game.filter(|pid| crate::games::still_running(*pid)),
    }
    if !comeback.due(Instant::now(), busy || game.is_some()) {
        return false;
    }
    // Only if it can be had: else the recorder would start over for nothing.
    let can = Duplication::open(monitor, false);
    comeback.tried(Instant::now(), can.is_ok());
    match can {
        Ok(_) => {
            crate::diag::event("no game is open anymore: back to Desktop Duplication");
            duplication::forgive();
            true
        }
        Err(e) => {
            crate::diag::event(&format!("Desktop Duplication still can't capture this screen ({e}): staying on Windows Graphics Capture"));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::capture::on_backup;
    use super::*;

    /// Seconds until it's due, ticking twice a second.
    fn wait(c: &mut Comeback, now: &mut Instant) -> u64 {
        let start = *now;
        while !c.due(*now, false) {
            *now += Duration::from_millis(500);
        }
        (*now - start).as_secs()
    }

    #[test]
    fn goes_back_a_minute_after_the_game() {
        let (mut c, mut now) = (Comeback::new(), Instant::now());
        for _ in 0..7200 {
            now += Duration::from_millis(500);
            assert!(!c.due(now, true), "never during a game or a recording");
        }
        assert_eq!(wait(&mut c, &mut now), 60);
        c.tried(now, true);
        // A game in the middle of the wait starts it over.
        let mut c = Comeback::new();
        assert!(!c.due(now, false));
        now += Duration::from_secs(50);
        assert!(!c.due(now, true));
        assert_eq!(wait(&mut c, &mut now), 60);
    }

    #[test]
    fn keeps_trying_less_and_less_where_it_fails() {
        let (mut c, mut now) = (Comeback::new(), Instant::now());
        let mut waits = Vec::new();
        for _ in 0..7 {
            waits.push(wait(&mut c, &mut now) / 60);
            c.tried(now, false);
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 32]);
    }

    #[test]
    fn a_long_good_stretch_is_forgiven() {
        let (mut c, mut now) = (Comeback::new(), Instant::now());
        wait(&mut c, &mut now);
        c.tried(now, true);
        c.normal(now + Duration::from_secs(30));
        now += Duration::from_secs(40);
        assert_eq!(wait(&mut c, &mut now), 120, "it broke again right away");
        c.tried(now, true);
        now += GOING_WELL;
        c.normal(now);
        assert_eq!(wait(&mut c, &mut now), 60);
    }

    /// The whole recorder on the real screen: it goes to the backup, comes back by itself
    /// about a minute later, and a clip saved then still has what was before.
    /// Never while a game is open.
    /// cargo test --lib comeback_live -- --ignored --nocapture
    #[test]
    #[ignore = "needs an interactive Windows desktop"]
    fn comeback_live() {
        use std::sync::Arc;
        crate::ffmpeg::init(None);
        let dir = std::env::temp_dir().join("rewind-comeback");
        let s = crate::settings::Settings { buffer_seconds: 120, ..Default::default() };
        let e = crate::engine::Engine::start(Arc::new(Mutex::new(s)), dir.join("buffer"));
        let method = super::super::capture::method;
        let until = |what: &str, most: u64| {
            let t = Instant::now();
            while !method().starts_with(what) {
                assert!(t.elapsed() < Duration::from_secs(most), "still {} after {most} s", method());
                std::thread::sleep(Duration::from_millis(100));
            }
            t.elapsed()
        };
        until("Desktop Duplication", 20);
        std::thread::sleep(Duration::from_secs(8));
        let name = crate::monitors::list().into_iter().find(|m| m.primary).unwrap().name;
        Duplication::open(&name, true).unwrap().wrong("test");
        println!("on the backup after {:?}", until("Windows Graphics Capture", 10));
        // A recording holds it off, well past the minute.
        std::thread::sleep(Duration::from_secs(5));
        let rec = dir.join("rec.mkv");
        e.start_recording(&rec).expect("recording");
        std::thread::sleep(Duration::from_secs(70));
        assert!(on_backup(), "it restarted during a recording");
        println!("recorded: {:?}", e.stop_recording().expect("stop"));
        println!("back after {:?}", until("Desktop Duplication", 80));
        std::thread::sleep(Duration::from_secs(6));
        assert!(!on_backup() && !duplication::given_up());
        let st = e.status();
        println!("restarts {}, error {:?}, buffered {}", st.restarts, st.last_error, st.buffered_seconds);
        assert_eq!(st.restarts, 1, "only the first one counts as a problem");
        let out = dir.join("clip.mkv");
        e.save_clip(100, &out).expect("save");
        let info = crate::library::probe(&out.to_string_lossy()).unwrap();
        println!("clip over the switch: {:.1} s, {} sound tracks", info.duration, info.audio_tracks);
        assert!(info.duration > 60.0, "{}", info.duration);
        e.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
