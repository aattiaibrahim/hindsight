//! Is the recorder really getting what's on the screen?
//!
//! Windows sends a new picture only when the screen changes, so "nothing new" normally
//! means a still screen and the recorder repeats the last picture. But Desktop
//! Duplication can also go quiet, or keep showing the desktop, after a game takes the
//! whole screen: a 90 s clip of VALORANT came out as the Discord window that had been
//! there before it, and nothing noticed.
//!
//! So: while a game fills the recorded screen and suspiciously few new pictures come,
//! first start the capture again, which can't be seen. If that doesn't bring pictures,
//! take a short look with a second, fresh capture (Windows can show its yellow border
//! for that second). Only if that one plainly sees something else, also after starting
//! again, is the capture method changed. A game that records well is left alone, so it
//! costs nothing.
//!
//! This also keeps what the diagnostics report tells about the picture: what was in
//! front, and how many new pictures came in each second.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D11::{D3D11_BIND_RENDER_TARGET, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use super::capture::{Capture, Latest};
use super::duplication::{self, Duplication};
use super::gpu::{self, Converter, Gpu};
use crate::diag::event;

/// How long a game has to fill the screen before it's judged (it's still switching).
const SETTLE: Duration = Duration::from_secs(2);
/// The new pictures are counted over this long.
const COUNT_OVER: Duration = Duration::from_secs(2);
/// Fewer new pictures a second than this looks stuck.
const STUCK: u32 = 5;
/// Pictures at least this alike are the same one.
const SAME: f64 = 0.99;
const FIRST_WAIT: Duration = Duration::from_secs(5);
const MOST_WAIT: Duration = Duration::from_secs(60);
/// Starting Desktop Duplication again is cheap, so it can be done more often...
const MOST_RENEW_WAIT: Duration = Duration::from_secs(15);
/// ...and is done this often before a second look: quickly while a game has just come up,
/// patiently once it has recorded well (then it's nearly always a still menu).
const RENEW_FIRST: u32 = 2;
const RENEW_PROVEN: u32 = 8;
/// A game that came up and changes slowly, all this time, could be a desktop behind it.
const SLOW_FOR: Duration = Duration::from_secs(13);
/// Between second looks next to Desktop Duplication, twice as long each time.
const LOOK_WAIT: Duration = Duration::from_secs(60);
const MOST_LOOK_WAIT: Duration = Duration::from_secs(16 * 60);

// ---------- What the recorder got, second by second ----------

/// What was in front, as `Second::front`.
const NO_GAME: u8 = 0;
const GAME_FILLS: u8 = 1;
const GAME_ELSEWHERE: u8 = 2;
const GAME_WINDOWED: u8 = 3;

#[derive(Clone, Copy)]
struct Second {
    at: Instant,
    /// New pictures from Windows, and frames recorded later than planned.
    new: u32,
    late: u32,
    front: u8,
}

static SECONDS: Mutex<VecDeque<Second>> = Mutex::new(VecDeque::new());
const KEEP_SECONDS: usize = 3700;
static FRONT: AtomicU8 = AtomicU8::new(NO_GAME);
static FRONT_TEXT: Mutex<String> = Mutex::new(String::new());
static LOOKS: AtomicU32 = AtomicU32::new(0);
static LAST_LOOK: Mutex<String> = Mutex::new(String::new());
static RENEWS: AtomicU32 = AtomicU32::new(0);
/// Warnings for the page, taken by lib.rs: a game the screen capture can't see.
static NOTICES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static WARNED: Mutex<Option<Instant>> = Mutex::new(None);
/// The last saved clip was mostly a picture standing still while a game filled the screen.
static FROZEN_SAVE: AtomicBool = AtomicBool::new(false);

pub fn take_notices() -> Vec<String> {
    std::mem::take(&mut *NOTICES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Was the clip just saved a frozen picture (see clip_saved)? Asked once per save.
pub fn take_frozen_save() -> bool {
    FROZEN_SAVE.swap(false, Ordering::Relaxed)
}

/// A game fills the screen but neither the recorder nor a second look gets new pictures:
/// Windows gave it the screen to itself (true exclusive fullscreen), which no screen
/// capture sees, so clips would be the last picture before it, standing still. Once every
/// 10 minutes at most.
fn warn_blind(front_text: &str) {
    let mut last = WARNED.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
        return;
    }
    *last = Some(Instant::now());
    let game = front_text.split(" filling the recorded screen").next().unwrap_or("The game");
    event(&format!("{game} can't be seen: it has the screen to itself; told the user"));
    NOTICES.lock().unwrap_or_else(|e| e.into_inner()).push(format!(
        "Hindsight can't see {game}: Windows gave it the screen to itself (exclusive fullscreen), so clips would only show a frozen picture. Alt-Tab out and back in, or set {game}'s display mode to Windowed fullscreen."
    ));
}

/// The recorder's counting, kept on its own thread.
pub struct Counter {
    since: Instant,
    pictures: u64,
    late: u32,
}

impl Counter {
    pub fn new() -> Counter {
        Counter { since: Instant::now(), pictures: 0, late: 0 }
    }

    /// After each recorded frame.
    pub fn frame(&mut self, pictures: u64, late: bool) {
        self.late += late as u32;
        if self.since.elapsed() < Duration::from_secs(1) {
            return;
        }
        let s = Second {
            at: Instant::now(),
            new: pictures.saturating_sub(self.pictures) as u32,
            late: self.late,
            front: FRONT.load(Ordering::Relaxed),
        };
        (self.since, self.pictures, self.late) = (s.at, pictures, 0);
        let mut q = SECONDS.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back(s);
        if q.len() > KEEP_SECONDS {
            q.pop_front();
        }
    }
}

/// One line about a stretch of recording.
fn describe<'a>(secs: impl Iterator<Item = &'a Second>) -> String {
    let (mut n, mut new, mut late) = (0u32, 0u32, 0u32);
    let (mut still, mut longest, mut still_in_game, mut longest_in_game) = (0u32, 0u32, 0u32, 0u32);
    let mut fronts = [0u32; 4];
    for s in secs {
        n += 1;
        new += s.new;
        late += s.late;
        still = if s.new == 0 { still + 1 } else { 0 };
        still_in_game = if s.new == 0 && s.front == GAME_FILLS { still_in_game + 1 } else { 0 };
        longest = longest.max(still);
        longest_in_game = longest_in_game.max(still_in_game);
        fronts[(s.front as usize).min(3)] += 1;
    }
    if n == 0 {
        return "no numbers kept".into();
    }
    let mut out = format!("{:.1} new pictures a second on average, longest without one {longest} s, {late} frames late", new as f64 / n as f64);
    for (count, what) in [
        (fronts[GAME_FILLS as usize], "a game filled the recorded screen"),
        (fronts[GAME_WINDOWED as usize], "a game was in front in a window"),
        (fronts[GAME_ELSEWHERE as usize], "a game was in front on ANOTHER screen than the recorded one"),
        (fronts[NO_GAME as usize], "no game was in front"),
    ] {
        if count > 0 {
            out.push_str(&format!("; {count} s {what}"));
        }
    }
    if longest_in_game >= 5 {
        out.push_str(&format!("; SUSPICIOUS: the picture stood still for {longest_in_game} s while a game filled the screen"));
    }
    out
}

/// A clip that's mostly a still picture: at least 10 s, and a quarter of it, of a game
/// filling the screen with no new picture (the warn_blind case).
fn frozen(secs: &[Second]) -> bool {
    let still = secs.iter().filter(|s| s.front == GAME_FILLS && s.new == 0).count();
    still >= 10 && still * 4 >= secs.len()
}

/// Note a saved clip in the capture history, with what the recorder got during it.
pub fn clip_saved(file: &std::path::Path, from: Instant, to: Instant) {
    let secs: Vec<Second> = SECONDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|s| s.at > from && s.at <= to + Duration::from_secs(1))
        .copied()
        .collect();
    FROZEN_SAVE.store(frozen(&secs), Ordering::Relaxed);
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    event(&format!("clip saved: \"{name}\" ({:.0} s, {}): {}", (to - from).as_secs_f64(), super::capture::method(), describe(secs.iter())));
}

/// For the diagnostics report.
pub fn report() -> String {
    let q = SECONDS.lock().unwrap_or_else(|e| e.into_inner());
    let recent = |secs: u64| describe(q.iter().filter(|s| s.at.elapsed() < Duration::from_secs(secs)));
    let or = |m: &Mutex<String>, none: &str| {
        let s = m.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if s.is_empty() { none.to_string() } else { s }
    };
    format!(
        "Method: {}{}\nInterruptions by Windows this run: {}\nIn front now: {}\nLast minute: {}\nLast 10 minutes: {}\nStarted again to be sure, this run: {}\nSecond looks this run: {} (last: {})",
        super::capture::method(),
        if duplication::given_up() { " (Desktop Duplication was given up on, see the history)" } else { "" },
        duplication::losses(),
        or(&FRONT_TEXT, "unknown"),
        recent(60),
        recent(600),
        RENEWS.load(Ordering::Relaxed),
        LOOKS.load(Ordering::Relaxed),
        or(&LAST_LOOK, "none needed"),
    )
}

// ---------- Deciding when to look ----------

/// What to do about a suspicious recording.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Start Desktop Duplication again.
    Renew,
    /// A second look.
    Look,
}

/// When something is due. No Windows in here, so it can be tested.
struct Tracker {
    /// Recording with Desktop Duplication, which can be started again first.
    renewable: bool,
    /// Started again this often without the pictures coming back.
    renewed: u32,
    looked_at: bool,
    slow_since: Option<Instant>,
    next_look: Instant,
    look_wait: Duration,
    filling_since: Option<Instant>,
    losses: u64,
    /// Good pictures were seen since the game came up.
    proven: bool,
    next: Instant,
    wait: Duration,
    counts: VecDeque<(Instant, u64)>,
    /// New pictures a second that prove a game is being recorded.
    plenty: u32,
}

impl Tracker {
    fn new(now: Instant, fps: u32, renewable: bool) -> Tracker {
        // Desktops rarely change this often; games nearly always do, also at 30 fps.
        let plenty = (fps * 2 / 3).clamp(STUCK, 25);
        Tracker {
            renewable,
            renewed: 0,
            looked_at: false,
            slow_since: None,
            next_look: now,
            look_wait: LOOK_WAIT,
            filling_since: None,
            losses: 0,
            proven: false,
            next: now,
            wait: FIRST_WAIT,
            counts: VecDeque::new(),
            plenty,
        }
    }

    fn start_over(&mut self, now: Instant) {
        self.proven = false;
        self.next = now;
        self.wait = FIRST_WAIT;
        (self.renewed, self.looked_at, self.slow_since) = (0, false, None);
        (self.next_look, self.look_wait) = (now, LOOK_WAIT);
        self.counts.clear();
    }

    /// Once a tick: does a game fill the recorded screen, new pictures so far, and
    /// interruptions so far. What to do now, if anything.
    fn due(&mut self, now: Instant, fills: bool, pictures: u64, losses: u64) -> Option<Step> {
        if !fills {
            self.filling_since = None;
            self.losses = losses;
            return None;
        }
        // A game came up, or the capture was started over behind it.
        if self.filling_since.is_none() || losses != self.losses {
            self.filling_since = Some(now);
            self.losses = losses;
            self.start_over(now);
        }
        self.counts.push_back((now, pictures));
        while self.counts.len() > 2 && now - self.counts[1].0 >= COUNT_OVER {
            self.counts.pop_front();
        }
        if self.filling_since.is_some_and(|t| now - t < SETTLE) {
            return None;
        }
        let (at, had) = self.counts[0];
        let span = (now - at).as_secs_f64();
        if span < COUNT_OVER.as_secs_f64() * 0.75 {
            return None;
        }
        let rate = pictures.saturating_sub(had) as f64 / span;
        if rate >= self.plenty as f64 {
            self.proven = true;
            self.wait = FIRST_WAIT;
            (self.renewed, self.slow_since) = (0, None);
            return None;
        }
        let quiet = rate < STUCK as f64;
        if quiet {
            self.slow_since = None;
        } else if self.proven {
            self.renewed = 0;
            return None;
        }
        if now < self.next {
            return None;
        }
        if !self.renewable {
            return Some(Step::Look);
        }
        let may_look = now >= self.next_look;
        if !quiet {
            // Pictures do come, so starting again would tell nothing.
            let since = *self.slow_since.get_or_insert(now);
            return (may_look && now - since >= SLOW_FOR).then_some(Step::Look);
        }
        let first = if self.proven || self.looked_at { RENEW_PROVEN } else { RENEW_FIRST };
        Some(if may_look && self.renewed >= first { Step::Look } else { Step::Renew })
    }

    /// Desktop Duplication was started again: are there pictures now?
    fn started_again(&mut self, now: Instant) {
        self.renewed += 1;
        if self.proven || self.looked_at {
            self.next = now + self.wait;
            self.wait = (self.wait * 2).min(MOST_RENEW_WAIT);
        }
        self.counts.clear();
    }

    /// After a look that didn't change anything: not again for a while.
    fn looked(&mut self, now: Instant, verdict: &Verdict) {
        self.proven |= *verdict == Verdict::Right;
        self.next = now + self.wait;
        self.wait = (self.wait * 2).min(if self.renewable { MOST_RENEW_WAIT } else { MOST_WAIT });
        self.next_look = now + self.look_wait;
        self.look_wait = (self.look_wait * 2).min(MOST_LOOK_WAIT);
        (self.renewed, self.looked_at, self.slow_since) = (0, true, None);
        self.counts.clear();
    }
}

#[derive(Debug, PartialEq)]
enum Verdict {
    /// The recorder sees what's on the screen.
    Right,
    /// It doesn't, and why.
    Wrong(&'static str),
    /// The screen hardly changes, or only in a detail: nothing can be told.
    Unknown,
}

/// `fresh` and `ours`: new pictures during the look, from the second capture and the
/// recorder's. `alike`: how alike their pictures were (1 = the same), None = too plain to tell.
fn judge(fresh: u32, ours: u32, alike: &[Option<f64>]) -> Verdict {
    let same = alike.len() >= 3 && alike.iter().all(|a| a.is_some_and(|a| a >= SAME));
    if fresh < 20 {
        // A slow game, and the recorder has all of it.
        return if same && ours >= STUCK { Verdict::Right } else { Verdict::Unknown };
    }
    if ours < STUCK {
        // But it has the same picture: nothing is lost, only something small moved (a
        // music app's lyrics). Were it stuck, the game would soon look different, and
        // the next look sees that. Changing the method for this put Windows' yellow
        // border on a friend's screen.
        if same {
            return Verdict::Unknown;
        }
        return Verdict::Wrong("no new pictures while the screen was changing");
    }
    // Every time, so a cut between the two pictures can't do it.
    if alike.len() >= 3 && alike.iter().all(|a| a.is_some_and(|a| a < 0.5)) {
        return Verdict::Wrong("a different picture than the one on the screen");
    }
    Verdict::Right
}

/// How alike two small BGRA pictures are: correlation of their brightness, so a
/// different colour range (HDR) doesn't count as a different picture.
fn likeness(a: &[u8], b: &[u8]) -> Option<f64> {
    let luma = |p: &[u8]| p.chunks_exact(4).map(|c| 0.11 * c[0] as f64 + 0.59 * c[1] as f64 + 0.3 * c[2] as f64).collect::<Vec<_>>();
    let (a, b) = (luma(a), luma(b));
    if a.is_empty() || a.len() != b.len() {
        return None;
    }
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(&b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma).powi(2);
        bb += (y - mb).powi(2);
    }
    if (aa / n).sqrt() < 3.0 || (bb / n).sqrt() < 3.0 {
        return None;
    }
    Some(ab / (aa * bb).sqrt())
}

// ---------- Looking ----------

/// The recorder's capture, held weakly: watching never keeps a capture open.
pub struct Watched {
    pub monitor: String,
    pub fps: u32,
    pub latest: Weak<Mutex<Latest>>,
    pub duplication: Option<Weak<Duplication>>,
}

/// Watch a screen recording until it stops. Its own thread, so a look never holds up a frame.
pub fn start(w: Watched, stop: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new().name("rewind-watch".into()).spawn(move || watch(&w, &stop));
}

fn watch(w: &Watched, stop: &AtomicBool) {
    let mut t = Tracker::new(Instant::now(), w.fps, w.duplication.is_some());
    let mut said = String::new();
    let mut noted_well = false;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let Some(latest) = w.latest.upgrade() else { return };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let pictures = {
            let l = latest.lock().unwrap_or_else(|e| e.into_inner());
            if l.size_changed {
                return;
            }
            l.pictures
        };
        let seen = super::away::front();
        let (front, text) = in_front(&w.monitor);
        // The game to hide the screen for once you tab out (the same window, before and after).
        match (front, seen) {
            (GAME_FILLS, Some(id)) if super::away::front() == seen => super::away::set_game(Some((id, w.monitor.as_str()))),
            (GAME_WINDOWED | GAME_ELSEWHERE, _) => super::away::set_game(None),
            _ => {}
        }
        FRONT.store(front, Ordering::Relaxed);
        if text != said {
            event(&format!("in front: {text}"));
            *FRONT_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = text.clone();
            said = text;
        }
        // Record only the game: its own window once a capture of it gets pictures.
        if front == GAME_FILLS && super::window::game_only() && may_try_window() {
            match game_window_sees(&w.monitor) {
                Ok((id, n)) if n >= 10 => {
                    event(&format!("Record only the game: the game's window gives {n} new pictures in a second, recording it"));
                    super::window::set_auto(Some(id));
                    return;
                }
                Ok((_, n)) => event(&format!("Record only the game: the game's window gives {n} new pictures in a second, so the screen stays")),
                Err(e) => event(&format!("Record only the game: couldn't look at the game's window: {e}")),
            }
        }
        let tried = t.renewed;
        let step = t.due(Instant::now(), front == GAME_FILLS, pictures, duplication::losses());
        if tried > 0 && t.renewed == 0 && front == GAME_FILLS {
            event("new pictures are coming again");
        }
        if !t.proven {
            noted_well = false;
        } else if !noted_well && front == GAME_FILLS {
            noted_well = true;
            event(&format!("the game records well: {}", screen_facts(&w.monitor)));
        }
        let Some(step) = step else { continue };
        let dup = w.duplication.as_ref().and_then(Weak::upgrade);
        if step == Step::Renew
            && let Some(d) = &dup
        {
            if t.renewed == 0 {
                event("hardly any new pictures from the game: starting Desktop Duplication again to be sure");
            }
            RENEWS.fetch_add(1, Ordering::Relaxed);
            d.renew();
            t.started_again(Instant::now());
            continue;
        }
        let looked = look(&w.monitor, &latest, dup.as_deref());
        // Valorant normally gives 30+ in a look; this is nothing at all from either.
        let blind = matches!(&looked, Ok((fresh, ours, _)) if *fresh <= 2 && *ours <= 2);
        // It may have been stopped or changed meanwhile: then there's nothing to judge.
        if stop.load(Ordering::Relaxed) || latest.lock().unwrap_or_else(|e| e.into_inner()).size_changed {
            return;
        }
        LOOKS.fetch_add(1, Ordering::Relaxed);
        let (verdict, note) = match looked {
            Ok((fresh, ours, alike)) => {
                let v = judge(fresh, ours, &alike);
                let alike: Vec<String> = alike.iter().map(|a| a.map_or("-".into(), |a| format!("{a:.2}"))).collect();
                let note = format!(
                    "{v:?}; new pictures: {fresh} in a second look, {ours} in the recorder; likeness {}",
                    if alike.is_empty() { "-".into() } else { alike.join("/") }
                );
                (v, note)
            }
            Err(e) => (Verdict::Unknown, format!("couldn't look: {e}")),
        };
        event(&format!("second look at the screen ({}): {note}", super::capture::method()));
        if blind && in_front(&w.monitor).0 == GAME_FILLS {
            // Record the game's own window instead, if that sees it (this recorder ends,
            // and the engine starts one on the window). Otherwise say so.
            match game_window_sees(&w.monitor) {
                Ok((id, n)) if n >= 10 => {
                    event(&format!("the game's window gives {n} new pictures in a second: recording it instead of the screen"));
                    super::window::set_auto(Some(id));
                    return;
                }
                Ok((_, n)) => event(&format!("the game's window gives {n} new pictures in a second too")),
                Err(e) => event(&format!("couldn't look at the game's window: {e}")),
            }
            event(&format!("why the game can't be seen: {}", screen_facts(&w.monitor)));
            let back = in_front(&w.monitor).0 == GAME_FILLS
                && match nudge(&w.monitor, &latest, dup.as_deref()) {
                    Ok((shown, after)) => {
                        event(&format!("a dot on top of the game for a moment: {shown} new pictures in a second with it, {after} after it"));
                        after >= 10
                    }
                    Err(e) => {
                        event(&format!("couldn't put a dot on top of the game: {e}"));
                        false
                    }
                };
            if !back && in_front(&w.monitor).0 == GAME_FILLS {
                warn_blind(&said);
            }
        }
        *LAST_LOOK.lock().unwrap_or_else(|e| e.into_inner()) = note;
        // Still the same game in front? (It may have closed during the look.)
        if let Verdict::Wrong(why) = verdict
            && in_front(&w.monitor).0 == GAME_FILLS
        {
            match &dup {
                // Only for good once starting again didn't help either.
                Some(d) if t.renewed < RENEW_FIRST => {
                    event("starting Desktop Duplication again");
                    RENEWS.fetch_add(1, Ordering::Relaxed);
                    d.renew();
                    t.started_again(Instant::now());
                    continue;
                }
                Some(d) => {
                    d.wrong(why);
                    return;
                }
                None if may_start_over() => {
                    event(&format!("Windows Graphics Capture gave {why}: starting it again"));
                    super::capture::end_wrong(&latest);
                    return;
                }
                None => {}
            }
        }
        t.looked(Instant::now(), &verdict);
    }
}

/// Windows Graphics Capture has nothing to fall back to but a fresh start: once a minute at most.
fn may_start_over() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return false;
    }
    *last = Some(Instant::now());
    true
}

/// Looking at the game's window takes a second of capture: every 15 s at most.
fn may_try_window() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(15)) {
        return false;
    }
    *last = Some(Instant::now());
    true
}

/// The window in front (the game), and how many new pictures a capture of it gets in a second.
fn game_window_sees(monitor: &str) -> Result<(super::window::WindowId, u64), String> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let hwnd = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let id = super::window::WindowId { handle: hwnd.0 as usize, pid };
    let (adapter, hmon, name) = gpu::find_output(monitor).ok_or("the screen is gone")?;
    let g = Gpu::new(&adapter, name).map_err(|e| e.to_string())?;
    // As a preview: it must not be noted as the way the recorder captures.
    let cap = Capture::start_preview(&g, monitor, hmon, Some(id), false).map_err(|e| e.to_string())?;
    let count = || cap.latest.lock().unwrap_or_else(|e| e.into_inner()).pictures;
    std::thread::sleep(Duration::from_millis(300));
    let first = count();
    std::thread::sleep(Duration::from_secs(1));
    Ok((id, count() - first))
}

/// Get Windows to show the captures the game again (nudge.rs). The recorder's new pictures
/// in a second with the dot on top, and in one after it.
fn nudge(monitor: &str, ours: &Mutex<Latest>, dup: Option<&Duplication>) -> Result<(u64, u64), String> {
    let (_, hmon, _) = gpu::find_output(monitor).ok_or("the screen is gone")?;
    let count = || ours.lock().unwrap_or_else(|e| e.into_inner()).pictures;
    let dot = super::nudge::Dot::show(hmon)?;
    if let Some(d) = dup {
        d.renew();
    }
    dot.wait(Duration::from_millis(300));
    let first = count();
    dot.wait(Duration::from_secs(1));
    let shown = count().saturating_sub(first);
    drop(dot);
    std::thread::sleep(Duration::from_millis(500));
    let first = count();
    std::thread::sleep(Duration::from_secs(1));
    Ok((shown, count().saturating_sub(first)))
}

/// What's in front, for counting and in words. Other programs than games aren't named.
fn in_front(recorded: &str) -> (u8, String) {
    let Some(f) = crate::games::front() else { return (NO_GAME, "nothing".into()) };
    // A music app over the whole screen counts as a game elsewhere, but it can stand still.
    let Some(game) = f.game.filter(|g| !crate::listening::is_music_app(g)) else { return (NO_GAME, "not a game".into()) };
    if f.screen != recorded {
        return (GAME_ELSEWHERE, format!("{game} on {} while {recorded} is recorded", f.screen));
    }
    if !f.fullscreen {
        return (GAME_WINDOWED, format!("{game} in a window ({}x{})", f.width, f.height));
    }
    let how = if exclusive() { "exclusive fullscreen" } else { "borderless fullscreen" };
    (GAME_FILLS, format!("{game} filling the recorded screen ({how})"))
}

/// Does Windows say a Direct3D program has the screen to itself?
fn exclusive() -> bool {
    use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// How the game has the recorded screen, for the history: the same line is noted when it
/// records well and when it can't be seen, so the two can be compared.
fn screen_facts(monitor: &str) -> String {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindowLongW};
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let (style, ex) = unsafe {
        let _ = EnumDisplaySettingsW(&windows::core::HSTRING::from(monitor), ENUM_CURRENT_SETTINGS, &mut mode);
        let front = GetForegroundWindow();
        (GetWindowLongW(front, GWL_STYLE), GetWindowLongW(front, GWL_EXSTYLE))
    };
    format!(
        "{}; screen {}x{} at {} Hz; window style {style:08X}/{ex:08X}; {}",
        owner_text(screen_owner(monitor)),
        mode.dmPelsWidth,
        mode.dmPelsHeight,
        mode.dmDisplayFrequency,
        super::capture::method()
    )
}

/// Asks the graphics kernel whether a program owns this screen outright. Unlike
/// exclusive(), which also says yes for a game you've tabbed out of. The raw status.
fn screen_owner(monitor: &str) -> Option<i32> {
    use windows::Wdk::Graphics::Direct3D::*;
    let mut a = D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME::default();
    for (to, c) in a.DeviceName.iter_mut().take(31).zip(monitor.encode_utf16()) {
        *to = c;
    }
    unsafe {
        if D3DKMTOpenAdapterFromGdiDisplayName(&mut a).is_err() {
            return None;
        }
        let s = D3DKMTCheckVidPnExclusiveOwnership(&D3DKMT_CHECKVIDPNEXCLUSIVEOWNERSHIP { hAdapter: a.hAdapter, VidPnSourceId: a.VidPnSourceId });
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: a.hAdapter });
        Some(s.0)
    }
}

fn owner_text(status: Option<i32>) -> String {
    /// STATUS_GRAPHICS_PRESENT_OCCLUDED: another program owns the screen.
    const OWNED: i32 = 0xC01E_0006_u32 as i32;
    match status {
        Some(0) => "no program owns the screen".into(),
        Some(OWNED) => "the game owns the screen outright".into(),
        Some(s) => format!("who owns the screen is unclear (0x{s:08X})"),
        None => "couldn't ask who owns the screen".into(),
    }
}

/// Shrinks a picture to thumbnail size on the GPU and reads it back.
struct Small {
    conv: Converter,
    out: ID3D11Texture2D,
    staging: ID3D11Texture2D,
}

impl Small {
    fn new(g: &Gpu, w: u32, h: u32) -> windows::core::Result<Small> {
        let conv = Converter::preview(g, w, h, 64, 36)?;
        let out = g.texture(64, 36, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET)?;
        let staging = g.bgra_staging(&out)?;
        Ok(Small { conv, out, staging })
    }
    fn read(&self, g: &Gpu, latest: &Mutex<Latest>, tex: &ID3D11Texture2D) -> windows::core::Result<Vec<u8>> {
        {
            let _still = latest.lock().unwrap_or_else(|e| e.into_inner());
            self.conv.convert(tex, &self.out)?;
        }
        Ok(g.read_bgra_staged(&self.out, &self.staging)?.2)
    }
}

type Look = (u32, u32, Vec<Option<f64>>);

/// Watch the screen for a second with a fresh capture on its own device, next to the
/// recorder's. The pictures are only compared for Desktop Duplication (a Windows
/// Graphics Capture is judged by its count: its picture is on the recorder's device).
fn look(monitor: &str, ours: &Mutex<Latest>, dup: Option<&Duplication>) -> Result<Look, String> {
    let text = |e: windows::core::Error| e.to_string();
    let (adapter, hmon, name) = gpu::find_output(monitor).ok_or("the screen is gone")?;
    let g = Gpu::new(&adapter, name).map_err(text)?;
    let fresh = Capture::start_second(&g, hmon).map_err(text)?;
    let count = |l: &Mutex<Latest>| l.lock().unwrap_or_else(|e| e.into_inner()).pictures;
    let until = Instant::now() + Duration::from_secs(1);
    while count(&fresh.latest) == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let size = |l: &Mutex<Latest>| {
        let l = l.lock().unwrap_or_else(|e| e.into_inner());
        (l.width, l.height)
    };
    let pair = match dup {
        Some(d) => {
            let ((w, h), (fw, fh)) = (size(ours), size(&fresh.latest));
            let tex = fresh.latest.lock().unwrap_or_else(|e| e.into_inner()).texture.clone();
            Some((Small::new(&g, w, h).map_err(text)?, d.texture_on(&g).map_err(text)?, Small::new(&g, fw, fh).map_err(text)?, tex))
        }
        None => None,
    };
    let (f0, o0) = (count(&fresh.latest), count(ours));
    let mut alike = Vec::new();
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(330));
        if let Some((mine, my_tex, theirs, their_tex)) = &pair {
            let a = mine.read(&g, ours, my_tex).map_err(text)?;
            let b = theirs.read(&g, &fresh.latest, their_tex).map_err(text)?;
            alike.push(likeness(&a, &b));
        }
    }
    Ok(((count(&fresh.latest) - f0) as u32, count(ours).saturating_sub(o0) as u32, alike))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_owns_the_screen_is_told_apart() {
        assert_eq!(owner_text(Some(0)), "no program owns the screen");
        assert_eq!(owner_text(Some(0xC01E_0006_u32 as i32)), "the game owns the screen outright");
        assert!(owner_text(Some(0xC000_000D_u32 as i32)).contains("0xC000000D"));
    }

    /// cargo test --lib screen_facts_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn screen_facts_live() {
        let at = Instant::now();
        println!("{} ({:?})", screen_facts(r"\\.\DISPLAY1"), at.elapsed());
        assert_eq!(screen_owner(r"\\.\DISPLAY1"), Some(0), "with no fullscreen game open");
    }

    #[test]
    fn a_clip_of_a_game_hidden_from_capture_is_frozen() {
        let at = Instant::now();
        let sec = |new, front| Second { at, new, late: 0, front };
        // The 10:44 PM Valorant clip: 113 s of the game filling the screen, almost no pictures.
        let mut hidden: Vec<Second> = (0..7).map(|_| sec(0, NO_GAME)).collect();
        hidden.extend((0..113).map(|i| sec(if i % 14 == 0 { 1 } else { 0 }, GAME_FILLS)));
        assert!(frozen(&hidden));
        // A normal clip, and a desktop that stands still with no game in front.
        assert!(!frozen(&(0..120).map(|_| sec(60, GAME_FILLS)).collect::<Vec<_>>()));
        assert!(!frozen(&(0..120).map(|_| sec(0, NO_GAME)).collect::<Vec<_>>()));
        // A short pause in a long clip (a loading screen) isn't.
        let mut pause: Vec<Second> = (0..110).map(|_| sec(60, GAME_FILLS)).collect();
        pause.extend((0..10).map(|_| sec(0, GAME_FILLS)));
        assert!(!frozen(&pause));
    }

    /// Runs the tracker at `rate` new pictures a second for `secs`; when it asked for a second look.
    fn run(t: &mut Tracker, now: &mut Instant, pics: &mut u64, rate: u64, secs: u64, fills: bool, losses: u64) -> Vec<f64> {
        let start = *now;
        let mut asked = Vec::new();
        for _ in 0..secs * 2 {
            *now += Duration::from_millis(500);
            *pics += rate / 2;
            match t.due(*now, fills, *pics, losses) {
                Some(Step::Look) => {
                    asked.push((*now - start).as_secs_f64());
                    t.looked(*now, &Verdict::Unknown);
                }
                Some(Step::Renew) => t.started_again(*now),
                None => {}
            }
        }
        asked
    }

    #[test]
    fn a_game_stuck_on_the_desktop_is_looked_at_within_seconds() {
        for (renewable, within) in [(false, 4.0), (true, 10.0)] {
            let (mut now, mut pics) = (Instant::now(), 0);
            let mut t = Tracker::new(now, 60, renewable);
            assert!(run(&mut t, &mut now, &mut pics, 0, 60, false, 0).is_empty(), "a still desktop is fine");
            // The friend's clip: VALORANT comes up, Windows interrupts, then nothing new.
            let asked = run(&mut t, &mut now, &mut pics, 0, 300, true, 1);
            assert!(asked[0] <= within, "{asked:?}");
            assert!(asked.len() < if renewable { 4 } else { 12 }, "and not over and over: {asked:?}");
        }
    }

    #[test]
    fn starting_again_comes_before_a_second_look() {
        let mut now = Instant::now();
        let mut t = Tracker::new(now, 60, true);
        let mut step = |t: &mut Tracker, pics: u64| loop {
            now += Duration::from_millis(500);
            if let Some(s) = t.due(now, true, pics, 1) {
                return (s, now);
            }
        };
        for _ in 0..RENEW_FIRST {
            let (s, at) = step(&mut t, 0);
            assert_eq!(s, Step::Renew);
            t.started_again(at);
        }
        assert_eq!(step(&mut t, 0).0, Step::Look);
        assert!(t.renewed >= RENEW_FIRST, "a wrong picture now means the other way");
    }

    #[test]
    fn a_still_menu_is_started_again_but_hardly_looked_at() {
        let (mut now, mut pics) = (Instant::now(), 0);
        let mut t = Tracker::new(now, 60, true);
        run(&mut t, &mut now, &mut pics, 60, 10, true, 0);
        assert!(run(&mut t, &mut now, &mut pics, 0, 60, true, 0).is_empty(), "a minute's pause");
        assert_eq!(run(&mut t, &mut now, &mut pics, 0, 120, true, 0).len(), 1, "but not stuck forever");
        // A game at 30 fps needs no look, and neither does a slow start.
        let (mut t, mut pics) = (Tracker::new(now, 60, true), 0);
        assert!(run(&mut t, &mut now, &mut pics, 10, 12, true, 0).is_empty(), "loading");
        assert!(run(&mut t, &mut now, &mut pics, 30, 600, true, 0).is_empty());
    }

    #[test]
    fn a_game_that_records_well_is_never_looked_at() {
        let (mut now, mut pics) = (Instant::now(), 0);
        let mut t = Tracker::new(now, 60, false);
        assert!(run(&mut t, &mut now, &mut pics, 60, 600, true, 0).is_empty());
        // Slower for a while (a menu) is fine once it has proven itself...
        assert!(run(&mut t, &mut now, &mut pics, 20, 60, true, 0).is_empty());
        // ...stopping isn't, and neither is the same slow picture after an interruption.
        assert!(!run(&mut t, &mut now, &mut pics, 0, 10, true, 0).is_empty());
        for renewable in [false, true] {
            let (mut t, mut pics) = (Tracker::new(now, 60, renewable), 0);
            run(&mut t, &mut now, &mut pics, 60, 10, true, 0);
            assert!(!run(&mut t, &mut now, &mut pics, 20, 20, true, 1).is_empty());
        }
        // 30 fps recording can't get more than 30.
        let (mut t, mut pics) = (Tracker::new(now, 30, true), 0);
        assert!(run(&mut t, &mut now, &mut pics, 30, 60, true, 0).is_empty());
    }

    #[test]
    fn verdicts() {
        let same = [Some(0.99), Some(0.97), Some(0.98)];
        let other = [Some(0.1), Some(-0.2), Some(0.3)];
        assert_eq!(judge(0, 0, &[]), Verdict::Unknown, "a still menu");
        assert!(matches!(judge(90, 0, &other), Verdict::Wrong(_)), "stuck");
        assert!(matches!(judge(90, 0, &same), Verdict::Wrong(_)), "stuck a moment ago: the game moved on a little");
        assert!(matches!(judge(90, 0, &[]), Verdict::Wrong(_)), "stuck, with no pictures to compare");
        assert!(matches!(judge(90, 0, &[None, None, None]), Verdict::Wrong(_)), "stuck on black");
        assert_eq!(judge(41, 3, &[Some(1.0), Some(1.0), Some(1.0)]), Verdict::Unknown, "a friend's Apple Music: the same picture");
        assert!(matches!(judge(90, 30, &other), Verdict::Wrong(_)), "a moving desktop behind the game");
        assert_eq!(judge(90, 60, &same), Verdict::Right);
        assert_eq!(judge(90, 60, &[Some(0.1), Some(0.9), Some(0.1)]), Verdict::Right, "cuts");
        assert_eq!(judge(90, 60, &[None, None, None]), Verdict::Right, "a black loading screen");
        assert_eq!(judge(10, 10, &[Some(1.0), Some(1.0), Some(0.99)]), Verdict::Right, "a slow game, recorded well");
        assert_eq!(judge(3, 60, &other), Verdict::Unknown, "the second look is the stuck one");
    }

    #[test]
    fn pictures_are_compared_by_shape_not_brightness() {
        let pic = |f: &dyn Fn(usize) -> u8| (0..64 * 36).flat_map(|i| [f(i), f(i), f(i), 255]).collect::<Vec<u8>>();
        let a = pic(&|i| (i % 64) as u8 * 2);
        let brighter = pic(&|i| (i % 64) as u8 * 3 + 40);
        let other = pic(&|i| (i / 64) as u8 * 6);
        assert!(likeness(&a, &brighter).unwrap() > 0.99);
        assert!(likeness(&a, &other).unwrap() < 0.1);
        assert_eq!(likeness(&a, &pic(&|_| 0)), None);
    }

    #[test]
    fn a_stuck_clip_says_so() {
        let now = Instant::now();
        let s = |new, front| Second { at: now, new, late: 0, front };
        let stuck = describe([s(60, NO_GAME)].iter().chain(vec![s(0, GAME_FILLS); 89].iter()));
        assert!(stuck.contains("SUSPICIOUS") && stuck.contains("89 s a game filled"), "{stuck}");
        assert!(!describe(vec![s(60, GAME_FILLS); 90].iter()).contains("SUSPICIOUS"));
        assert!(!describe(vec![s(0, NO_GAME); 90].iter()).contains("SUSPICIOUS"), "a still desktop is normal");
        assert!(describe([s(60, GAME_ELSEWHERE)].iter()).contains("ANOTHER screen"));
    }

    /// The real screen, both ways at once (nothing is shown on it). Never while a game is open.
    /// cargo test --lib second_look_live -- --ignored --nocapture
    #[test]
    #[ignore = "needs an interactive Windows desktop"]
    fn second_look_live() {
        let name = crate::monitors::list().into_iter().find(|m| m.primary).unwrap().name;
        let d = Duplication::open(&name, false).expect("duplication");
        let (d2, stop) = (d.clone(), Arc::new(AtomicBool::new(false)));
        let s2 = stop.clone();
        let recorder = std::thread::spawn(move || {
            while !s2.load(Ordering::Relaxed) {
                d2.refresh();
                std::thread::sleep(Duration::from_millis(16));
            }
        });
        let t = Instant::now();
        let (fresh, ours, alike) = look(&name, &d.latest, Some(&d)).expect("look");
        println!("fresh {fresh}, recorder {ours}, alike {alike:?}, took {:?}", t.elapsed());
        println!("in front: {:?}", in_front(&name));
        assert!(alike.iter().flatten().all(|a| *a > 0.9), "the same screen: {alike:?}");
        assert!(!matches!(judge(fresh, ours, &alike), Verdict::Wrong(_)));
        stop.store(true, Ordering::Relaxed);
        recorder.join().unwrap();
        // A recorder on the wrong picture: it's told to start over, and then captures the other way.
        crate::ffmpeg::init(None);
        let m = crate::monitors::list().into_iter().find(|m| m.primary).unwrap();
        let s = crate::settings::Settings { buffer_seconds: 10, desktop_audio: false, mic_enabled: false, ..Default::default() };
        let start = || super::super::pipeline::Pipeline::start(&s, &m, 1280, 720, "t".into()).expect("recorder");
        let p = start();
        assert!(super::super::capture::method().starts_with("Desktop Duplication"));
        d.wrong("test");
        let t = Instant::now();
        while p.failed().is_none() && t.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("stopped after {:?}: {:?}", t.elapsed(), p.failed());
        assert!(p.failed().unwrap().contains("instead of your game") && duplication::given_up());
        drop(p);
        let p = start();
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!(super::super::capture::method(), "Windows Graphics Capture");
        assert!(p.failed().is_none() && p.buffers.video.lock().unwrap().packets.len() > 100);
        println!("{}", report());
    }
}
