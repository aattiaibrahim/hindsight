//! Apps on their own tracks (Settings → Recording → Audio, "Split apps onto their own tracks").
//!
//! While a game runs, the desktop track holds only the game (audio::Source::GameElseAll),
//! and every other program playing sound is captured on its own (Windows' process
//! loopback, app_audio) and mixed into one of a few fixed tracks: the first three that keep
//! playing get a track each, everything else shares "Other apps", so no sound is lost.
//! Outside a game nothing is split: the desktop track is everything, as without this.
//!
//! A recording's tracks are fixed when it starts, so these tracks are always there. They
//! stay silent, and hold no memory, until an app plays. Each track remembers which apps
//! were heard on it and when: a saved clip names the track after them, and leaves out a
//! track nobody was heard on.

use crate::audio::{self, AudioRing};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Three apps on their own, and the shared one.
pub const SLOTS: usize = 4;
pub const OTHER: usize = SLOTS - 1;
pub const TITLES: [&str; SLOTS] = ["App 1", "App 2", "App 3", OTHER_TITLE];
pub const OTHER_TITLE: &str = "Other apps";
/// At most this many apps captured at once (each is a small Windows audio stream).
const MAX_SOURCES: usize = 12;
/// The tracks are mixed this far behind real time: each app's own capture fills its
/// quiet moments with silence up to 0.5 s behind (audio::IDLE_LAG), so by then
/// everything that was played has arrived.
const LAG: Duration = Duration::from_millis(800);
/// Each app's own capture only needs to hold what hasn't been mixed yet.
const SOURCE_SECS: u32 = 8;
/// How often the playing apps are looked at (and how much is judged each time).
const SCAN: Duration = Duration::from_secs(2);
/// An app gets a track of its own once it has been heard for this long (a beep doesn't).
const OWN_TRACK_AFTER: u32 = 2;
/// Louder than about -50 dB counts as heard.
const LOUD: f32 = 0.003;

/// Which apps were heard on one track, and when.
#[derive(Default)]
pub struct Heard(Mutex<Vec<(Instant, String)>>);

impl Heard {
    /// The apps heard between `from` and `to`, first heard first.
    pub fn names(&self, from: Instant, to: Instant) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (at, name) in self.0.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            // A mark stands for the SCAN before it.
            if *at >= from && *at <= to + SCAN && !out.contains(name) {
                out.push(name.clone());
            }
        }
        out
    }

    fn mark(&self, at: Instant, name: &str, keep: Duration) {
        let mut v = self.0.lock().unwrap_or_else(|e| e.into_inner());
        v.push((at, name.to_string()));
        v.retain(|(t, _)| at.saturating_duration_since(*t) <= keep);
    }
}

/// One of the app tracks: what's mixed into it, and who was heard on it.
pub struct Slot {
    pub ring: Arc<Mutex<AudioRing>>,
    pub heard: Arc<Heard>,
}

/// The track a clip gets for slot `title` with these apps heard in it: their names
/// ("Spotify", "Chrome, Edge"), or "Other apps (Steam, Edge)". None: nobody was heard.
pub fn track_title(title: &str, names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let list = names.join(", ");
    Some(if title == OTHER_TITLE { format!("{OTHER_TITLE} ({list})") } else { list })
}

/// Stops the app captures and the mixing when dropped.
pub struct Split {
    stop: Arc<AtomicBool>,
}

impl Drop for Split {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Source {
    name: String,
    _cap: audio::Capture,
    ring: Arc<Mutex<AudioRing>>,
    slot: usize,
    heard_secs: u32,
}

/// Start the app tracks for a buffer of `keep_secs`. `no_discord`: Discord has a track
/// of its own, so it isn't one of these apps.
pub fn start(keep_secs: u32, no_discord: bool) -> (Split, Vec<Slot>) {
    let rate = crate::app_audio::RATE;
    let ch = crate::app_audio::CHANNELS;
    let slots: Vec<Slot> = (0..SLOTS)
        .map(|_| Slot { ring: Arc::new(Mutex::new(AudioRing::empty(rate, ch, keep_secs))), heard: Arc::new(Heard::default()) })
        .collect();
    let stop = Arc::new(AtomicBool::new(false));
    let rings: Vec<(Arc<Mutex<AudioRing>>, Arc<Heard>)> = slots.iter().map(|s| (s.ring.clone(), s.heard.clone())).collect();
    let st = stop.clone();
    let _ = thread::Builder::new().name("rewind-app-tracks".into()).spawn(move || {
        // Listing who plays sound (audio_sessions) needs COM on this thread.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        run(&rings, keep_secs, no_discord, &st);
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    });
    (Split { stop }, slots)
}

fn run(slots: &[(Arc<Mutex<AudioRing>>, Arc<Heard>)], keep_secs: u32, no_discord: bool, stop: &AtomicBool) {
    let keep = Duration::from_secs(keep_secs as u64);
    let mut sources: HashMap<u32, Source> = HashMap::new();
    let mut failed: HashSet<u32> = HashSet::new();
    let mut empty_since: Vec<Option<Instant>> = vec![None; slots.len()];
    let mut last_scan: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(20));
        let now = Instant::now();
        if last_scan.is_none_or(|t| t.elapsed() >= SCAN) {
            last_scan = Some(now);
            scan(&mut sources, &mut failed, slots, keep, no_discord, now);
        }
        let Some(until) = now.checked_sub(LAG) else { continue };
        for (k, (ring, _)) in slots.iter().enumerate() {
            let members: Vec<&Arc<Mutex<AudioRing>>> = sources.values().filter(|s| s.slot == k).map(|s| &s.ring).collect();
            if members.is_empty() {
                // Nobody on it for a whole buffer: what it holds is all silence.
                let long = empty_since[k].get_or_insert(now).elapsed() > keep;
                let mut r = ring.lock().unwrap_or_else(|e| e.into_inner());
                if long {
                    r.forget();
                }
            } else {
                empty_since[k] = None;
            }
            mix_into(ring, &members, until);
        }
    }
}

/// Fill `slot` up to `until` with its `members` added together (silence with none).
fn mix_into(slot: &Mutex<AudioRing>, members: &[&Arc<Mutex<AudioRing>>], until: Instant) {
    let mut r = slot.lock().unwrap_or_else(|e| e.into_inner());
    let from = r.end_time();
    if until <= from {
        return;
    }
    let n = ((until - from).as_secs_f64() * r.rate as f64) as usize;
    if n == 0 {
        return;
    }
    if members.is_empty() {
        r.skip(n);
        return;
    }
    let mut mix = vec![0f32; n * r.channels as usize];
    for m in members {
        let pcm = m.lock().unwrap_or_else(|e| e.into_inner()).slice(from, n);
        for (a, x) in mix.iter_mut().zip(pcm) {
            *a += x;
        }
    }
    for a in &mut mix {
        *a = a.clamp(-1.0, 1.0);
    }
    r.push_mixed(&mix);
}

/// Every process in the tree under `root` (itself included).
fn tree(procs: &[(u32, u32, String)], root: u32) -> HashSet<u32> {
    let mut set = HashSet::from([root]);
    loop {
        let before = set.len();
        for p in procs {
            if set.contains(&p.1) && p.0 != p.1 {
                set.insert(p.0);
            }
        }
        if set.len() == before {
            return set;
        }
    }
}

fn scan(sources: &mut HashMap<u32, Source>, failed: &mut HashSet<u32>, slots: &[(Arc<Mutex<AudioRing>>, Arc<Heard>)], keep: Duration, no_discord: bool, now: Instant) {
    // Outside a game nothing is split: the desktop track has everything.
    let Some(game) = crate::games::game_pid() else {
        sources.clear();
        return;
    };
    let procs = crate::app_audio::processes();
    let mut skip = tree(&procs, game);
    skip.extend(tree(&procs, std::process::id()));
    if no_discord && let Some(d) = crate::app_audio::discord_root_of(&procs) {
        skip.extend(tree(&procs, d));
    }
    let alive: HashSet<u32> = procs.iter().map(|p| p.0).collect();
    sources.retain(|pid, _| alive.contains(pid) && !skip.contains(pid));
    failed.retain(|pid| alive.contains(pid));
    for pid in crate::audio_sessions::playing_pids() {
        if skip.contains(&pid) || sources.contains_key(&pid) || failed.contains(&pid) || sources.len() >= MAX_SOURCES {
            continue;
        }
        let exe = procs.iter().find(|p| p.0 == pid).map(|p| p.2.clone()).unwrap_or_default();
        match audio::start_ring(audio::Source::App(pid), SOURCE_SECS) {
            Ok((cap, ring)) => {
                let name = app_name(&exe);
                crate::log!("[rewind] app tracks: capturing {name} ({pid})");
                // Another process of the same app already has a track: share it.
                let slot = sources.values().find(|s| s.name == name).map(|s| s.slot).unwrap_or(OTHER);
                sources.insert(pid, Source { name, _cap: cap, ring, slot, heard_secs: 0 });
            }
            Err(e) => {
                crate::log!("[rewind] app tracks: couldn't capture {exe} ({pid}): {e}");
                failed.insert(pid);
            }
        }
    }
    // Who was heard over the last SCAN (judged where the mixing has got to).
    let Some(at) = now.checked_sub(LAG) else { return };
    let Some(from) = at.checked_sub(SCAN) else { return };
    let mut heard_now: Vec<u32> = Vec::new();
    for (pid, s) in sources.iter_mut() {
        let r = s.ring.lock().unwrap_or_else(|e| e.into_inner());
        let n = (SCAN.as_secs_f64() * r.rate as f64) as usize;
        let peak = r.slice(from, n).iter().fold(0f32, |a, x| a.max(x.abs()));
        drop(r);
        if peak > LOUD {
            s.heard_secs += SCAN.as_secs() as u32;
            heard_now.push(*pid);
        }
    }
    // An app that keeps playing moves from "Other apps" to a track of its own, while one is free.
    let mut order: Vec<u32> = sources.keys().copied().collect();
    order.sort_by_key(|pid| std::cmp::Reverse(sources[pid].heard_secs));
    for pid in order {
        if sources[&pid].slot != OTHER || sources[&pid].heard_secs < OWN_TRACK_AFTER {
            continue;
        }
        let name = sources[&pid].name.clone();
        let own = sources.values().find(|s| s.name == name && s.slot != OTHER).map(|s| s.slot);
        let free = own.or_else(|| (0..OTHER).find(|k| !sources.values().any(|s| s.slot == *k)));
        if let Some(k) = free {
            crate::log!("[rewind] app tracks: {name} gets a track of its own");
            for s in sources.values_mut().filter(|s| s.name == name) {
                s.slot = k;
            }
        }
    }
    for pid in heard_now {
        let s = &sources[&pid];
        slots[s.slot].1.mark(at, &s.name, keep + SCAN);
    }
}

/// A program's name as people know it: "chrome.exe" → "Chrome".
pub fn app_name(exe: &str) -> String {
    let stem = exe.trim_end_matches(".exe").trim_end_matches(".EXE");
    let known = match stem.to_ascii_lowercase().as_str() {
        "chrome" => "Chrome",
        "msedge" | "msedgewebview2" => "Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "opera" | "opera_gx" => "Opera",
        "spotify" => "Spotify",
        "steam" | "steamwebhelper" => "Steam",
        "vlc" => "VLC",
        "obs64" | "obs32" => "OBS",
        "discord" | "discordptb" | "discordcanary" | "vesktop" => "Discord",
        "applemusic" | "itunes" => "Apple Music",
        "tidal" => "TIDAL",
        "teams" | "ms-teams" => "Teams",
        "zoom" => "Zoom",
        "wmplayer" => "Media Player",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let mut c = stem.chars();
    match c.next() {
        Some(f) if !stem.is_empty() => f.to_uppercase().chain(c).collect(),
        _ => "An app".into(),
    }
}

#[cfg(test)]
mod live {
    use super::*;
    /// Lists the apps playing sound and listens to each for 3 s on its own. Plays nothing.
    #[test]
    #[ignore]
    fn live_app_levels() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let procs = crate::app_audio::processes();
        let pids = crate::audio_sessions::playing_pids();
        println!("playing: {:?}", pids.iter().map(|p| (p, procs.iter().find(|x| x.0 == *p).map(|x| x.2.clone()))).collect::<Vec<_>>());
        let caps: Vec<_> = pids.iter().filter(|p| **p != std::process::id()).filter_map(|p| audio::start_ring(audio::Source::App(*p), 8).ok().map(|c| (*p, c))).collect();
        std::thread::sleep(Duration::from_secs(4));
        for (pid, (_c, ring)) in &caps {
            let r = ring.lock().unwrap();
            let from = Instant::now() - Duration::from_secs(3);
            let peak = r.slice(from, r.rate as usize * 2).iter().fold(0f32, |a, x| a.max(x.abs()));
            println!("{pid}: peak {peak:.4}, held {} s", r.bytes() / 4 / 2 / r.rate as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_apps_people_know() {
        assert_eq!(app_name("chrome.exe"), "Chrome");
        assert_eq!(app_name("Spotify.exe"), "Spotify");
        assert_eq!(app_name("steamwebhelper.exe"), "Steam");
        assert_eq!(app_name("someplayer.exe"), "Someplayer");
        assert_eq!(app_name(""), "An app");
    }

    #[test]
    fn a_clip_track_is_named_after_who_was_heard_in_it() {
        let h = Heard::default();
        let t0 = Instant::now();
        let keep = Duration::from_secs(600);
        h.mark(t0 + Duration::from_secs(10), "Spotify", keep);
        h.mark(t0 + Duration::from_secs(12), "Spotify", keep);
        h.mark(t0 + Duration::from_secs(40), "Chrome", keep);
        // A clip of seconds 5-20 heard only Spotify; 5-60 both; 50-60 nobody.
        assert_eq!(h.names(t0 + Duration::from_secs(5), t0 + Duration::from_secs(20)), vec!["Spotify"]);
        assert_eq!(h.names(t0 + Duration::from_secs(5), t0 + Duration::from_secs(60)), vec!["Spotify", "Chrome"]);
        assert!(h.names(t0 + Duration::from_secs(50), t0 + Duration::from_secs(60)).is_empty());
        assert_eq!(track_title("App 1", &["Spotify".into()]).as_deref(), Some("Spotify"));
        assert_eq!(track_title(OTHER_TITLE, &["Steam".into(), "Edge".into()]).as_deref(), Some("Other apps (Steam, Edge)"));
        assert_eq!(track_title("App 2", &[]), None);
    }

    /// Two apps on one track add up; an empty track holds nothing but keeps time; a
    /// track that was silent a whole buffer lets go of what it held.
    #[test]
    fn app_tracks_mix_and_keep_time() {
        let t0 = Instant::now() - Duration::from_secs(5);
        let a = Arc::new(Mutex::new(AudioRing::new_for_test(100, 1, t0, 60)));
        let b = Arc::new(Mutex::new(AudioRing::new_for_test(100, 1, t0, 60)));
        a.lock().unwrap().push_for_test(&[0.25; 300]);
        b.lock().unwrap().push_for_test(&[0.5; 300]);
        let slot = Mutex::new(AudioRing::new_for_test(100, 1, t0, 60));
        mix_into(&slot, &[&a, &b], t0 + Duration::from_secs(2));
        let s = slot.lock().unwrap();
        assert!((s.end_time() - (t0 + Duration::from_secs(2))).as_secs_f64().abs() < 0.02);
        let got = s.slice(t0 + Duration::from_millis(500), 10);
        assert!(got.iter().all(|x| (x - 0.75).abs() < 1e-6), "{got:?}");
        drop(s);
        // Louder than full scale is held at full scale, not wrapped.
        a.lock().unwrap().push_for_test(&[0.9; 100]);
        b.lock().unwrap().push_for_test(&[0.9; 100]);
        let loud = Mutex::new(AudioRing::new_for_test(100, 1, t0, 60));
        mix_into(&loud, &[&a, &b], t0 + Duration::from_secs(4));
        assert!(loud.lock().unwrap().slice(t0 + Duration::from_millis(3500), 5).iter().all(|x| *x == 1.0));
        // Nobody on it: no memory, but the time moves on (a save doesn't wait for it).
        let empty = Mutex::new(AudioRing::new_for_test(100, 1, t0, 60));
        mix_into(&empty, &[], t0 + Duration::from_secs(3));
        let e = empty.lock().unwrap();
        assert_eq!(e.bytes(), 0);
        assert!((e.end_time() - (t0 + Duration::from_secs(3))).as_secs_f64().abs() < 0.02);
        drop(e);
        // Silent after holding sound: forget() lets go, the time stays.
        let mut held = slot.lock().unwrap();
        let end = held.end_time();
        held.forget();
        assert_eq!(held.bytes(), 0);
        assert_eq!(held.end_time(), end);
    }

    #[test]
    fn a_game_s_child_processes_count_as_the_game() {
        let procs = vec![(10, 1, "Game.exe".to_string()), (11, 10, "GameAudio.exe".into()), (12, 11, "Helper.exe".into()), (20, 1, "chrome.exe".into())];
        let t = tree(&procs, 10);
        assert!(t.contains(&10) && t.contains(&11) && t.contains(&12) && !t.contains(&20));
    }
}
