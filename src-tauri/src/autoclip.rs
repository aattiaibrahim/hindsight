//! Auto clips: your kills saved by themselves, from the replay buffer.
//!
//! League of Legends here; Teamfight Tactics (tft_live.rs), Counter-Strike 2 (cs2_live.rs), Rainbow Six Siege (siege_replay.rs) and Fortnite (fortnite_live.rs) have their own watchers. While a match runs, League answers on this PC with the
//! match's events (league_live.rs): who killed whom, multikills and aces, each at the
//! game's own clock. `Watcher` turns those into moments: kills close together are one
//! moment, and it's over once no kill has followed for `WAIT_MS`. lib.rs then saves the
//! buffer from a little before the first kill. Nothing looks at the screen or reads the
//! game's memory.
//!
//! The clips wait in a hidden folder inside the clips folder (`DIR`), which the library,
//! the NAS copying, the health check and the rest all skip, until you keep them (they
//! move into the game's folder) or they're old enough to go to the Recycle Bin.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::library;

/// Where they wait, inside the clips folder.
pub const DIR: &str = ".hindsight-auto";
const INDEX: &str = "auto.json";
/// Clips folders that have held auto clips (in the app's data folder), so the ones left
/// in an earlier clips folder are still listed and still go when they're old.
const ROOTS: &str = "auto_roots.json";

/// League counts kills up to 10 s apart as one multikill.
const CHAIN_MS: i64 = 10_000;
/// A moment is over this long after its last kill: the 10 s, plus the second between looks.
const WAIT_MS: i64 = 11_000;
/// Kills older than this when first seen (Hindsight started mid-match) are only history.
const FRESH_MS: i64 = 20_000;
/// A death's clip goes on this long after it.
const DEATH_WAIT_MS: i64 = 4_000;
/// The furthest back a multikill's own kills are looked for (the fifth has 30 s).
const STREAK_MS: i64 = 60_000;

/// You, in the match being played.
#[derive(Clone, Debug, PartialEq)]
pub struct Me {
    /// Every way an event may name you, lower case.
    names: HashSet<String>,
    team: String,
    champion: String,
    /// Everyone's champion, by every way an event may name them.
    champions: HashMap<String, String>,
}

fn names_of(p: &Value) -> HashSet<String> {
    let (name, tag) = crate::league_live::riot_id(p);
    let t = |k: &str| p[k].as_str().unwrap_or("").trim().to_string();
    [name.clone(), format!("{name}#{tag}"), t("summonerName"), t("riotId")].into_iter().map(|n| n.to_lowercase()).filter(|n| !n.is_empty()).collect()
}

impl Me {
    /// From League's full live data; None when you aren't playing (spectating, a replay).
    pub fn from(body: &Value) -> Option<Me> {
        let key = crate::league_live::parse(body, 0)?.me;
        if key.is_empty() {
            return None;
        }
        let all = body["allPlayers"].as_array()?;
        let champions = all.iter().flat_map(|p| names_of(p).into_iter().map(|n| (n, p["championName"].as_str().unwrap_or("").trim().to_string()))).collect();
        all.iter().find_map(|p| {
            let (name, tag) = crate::league_live::riot_id(p);
            if name.is_empty() || crate::streamers::key_of(&name, &tag) != key {
                return None;
            }
            let t = |k: &str| p[k].as_str().unwrap_or("").trim().to_string();
            Some(Me { names: names_of(p), team: t("team"), champion: t("championName"), champions: HashMap::clone(&champions) })
        })
    }

    /// "Killed by Yasuo · Jinx": a champion, a tower, or whatever else it was.
    fn death_title(&self, killer: &Value) -> String {
        let k = killer.as_str().unwrap_or("").trim().to_lowercase();
        let what = match self.champions.get(&k) {
            Some(c) if !c.is_empty() && !self.names.contains(&k) => format!("Killed by {c}"),
            _ if k.starts_with("turret") => "Killed by a tower".into(),
            _ => "Died".into(),
        };
        if self.champion.is_empty() { what } else { format!("{what} · {}", self.champion) }
    }

    fn is(&self, v: &Value) -> bool {
        v.as_str().is_some_and(|n| self.names.contains(&n.trim().to_lowercase()))
    }
}

/// Kills close enough together to be one clip. Times are the wall clock's (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub kills: Vec<i64>,
    pub last: i64,
    /// 2 = double … 5 = penta
    pub streak: u32,
    /// Your team killed all of theirs, and at least one of the kills was yours
    pub ace: bool,
    pub champion: String,
}

impl Moment {
    /// Is it worth a clip, by "What to save" in Settings?
    pub fn passes(&self, min: &str) -> bool {
        match min {
            "kill" => true,
            "triple" => self.ace || self.streak >= 3,
            "ace" => self.ace || self.streak >= 5,
            _ => self.ace || self.streak >= 2,
        }
    }

    /// "Triple kill · Jinx", "Double kill and ace · Ahri"
    pub fn title(&self) -> String {
        let what = match (self.streak, self.ace) {
            (5.., _) => "Pentakill",
            (4, true) => "Quadra kill and ace",
            (4, _) => "Quadra kill",
            (3, true) => "Triple kill and ace",
            (3, _) => "Triple kill",
            (2, true) => "Double kill and ace",
            (2, _) => "Double kill",
            (_, true) => "Ace",
            _ => "Kill",
        };
        if self.champion.is_empty() { what.into() } else { format!("{what} · {}", self.champion) }
    }

}

/// How much of the buffer to save at `now_ms`: from `lead` seconds before `first` (the
/// first kill), as far as the buffer goes.
pub fn seconds(first: i64, now_ms: i64, lead: u32, buffer: u32) -> u32 {
    let since = (now_ms - first).max(0) as u64;
    (since.div_ceil(1000) + lead as u64).min(buffer as u64) as u32
}

/// Seconds to cut off a clip's end: Siege tells about a kill only once the round is over, so
/// the last one can be long past. `AFTER_S` stay after it, and a short wait isn't worth a cut.
pub fn waiting(last: i64, now_ms: i64) -> f64 {
    const AFTER_S: f64 = 10.0;
    let extra = (now_ms - last) as f64 / 1000.0 - AFTER_S;
    if extra > 15.0 { extra } else { 0.0 }
}

/// Follows a match's events and says when there's a moment to save.
#[derive(Default)]
pub struct Watcher {
    pub me: Option<Me>,
    /// The game clock when last asked: going back means another match.
    clock: f64,
    /// Events already taken in: their number and time.
    seen: HashSet<(u64, u64)>,
    kills: Vec<i64>,
    run: Option<Moment>,
    /// Your deaths not handed out yet: when, and what to call the clip.
    deaths: Vec<(i64, String)>,
}

fn event_key(e: &Value) -> Option<(u64, u64)> {
    Some((e["EventID"].as_u64()?, e["EventTime"].as_f64().filter(|t| t.is_finite())?.to_bits()))
}

impl Watcher {
    /// Anything in League's events that hasn't been taken in yet?
    pub fn has_news(&self, events: &Value) -> bool {
        events["Events"].as_array().into_iter().flatten().filter_map(event_key).any(|k| !self.seen.contains(&k))
    }

    /// The game clock now. Another match than before: you may be someone else in it.
    pub fn tick(&mut self, game_s: f64) {
        if game_s + 1.0 < self.clock {
            self.me = None;
            self.seen.clear();
        }
        self.clock = game_s;
    }

    /// Take in the new events, with the game clock at `game_s` when it was `now_ms`.
    pub fn feed(&mut self, events: &Value, game_s: f64, now_ms: i64) {
        let Some(me) = self.me.clone() else { return };
        for e in events["Events"].as_array().into_iter().flatten() {
            let Some(key) = event_key(e) else { continue };
            if !self.seen.insert(key) {
                continue;
            }
            let at = now_ms - ((game_s - f64::from_bits(key.1)).max(0.0) * 1000.0).round() as i64;
            let fresh = now_ms - at <= FRESH_MS;
            match e["EventName"].as_str().unwrap_or("") {
                "ChampionKill" if me.is(&e["KillerName"]) => {
                    self.kills.retain(|k| at - k <= STREAK_MS);
                    self.kills.push(at);
                    if !fresh {
                        continue;
                    }
                    let run = self.run.get_or_insert_with(|| Moment { kills: Vec::new(), last: at, streak: 1, ace: false, champion: me.champion.clone() });
                    run.kills.push(at);
                    run.last = run.last.max(at);
                    run.streak = run.streak.max(chain(&run.kills));
                }
                "ChampionKill" if fresh && me.is(&e["VictimName"]) => self.deaths.push((at, me.death_title(&e["KillerName"]))),
                "Multikill" if fresh && me.is(&e["KillerName"]) => {
                    let n = e["KillStreak"].as_u64().unwrap_or(0).min(5) as u32;
                    if let Some(run) = &mut self.run {
                        run.streak = run.streak.max(n);
                        // The fifth kill may come 30 s after the fourth, when the clip of the
                        // first four is already saved: this one starts at the first kill too.
                        let from = self.kills.len().saturating_sub(n as usize);
                        for k in &self.kills[from..] {
                            if !run.kills.contains(k) {
                                run.kills.push(*k);
                            }
                        }
                        run.kills.sort_unstable();
                    }
                }
                "Ace" if fresh && !me.team.is_empty() && e["AcingTeam"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(&me.team)) => {
                    if let Some(run) = &mut self.run {
                        run.ace = true;
                        run.last = run.last.max(at);
                    }
                }
                _ => {}
            }
        }
    }

    /// Kills or a death seen, still waiting for what follows?
    pub fn pending(&self) -> bool {
        self.run.is_some() || !self.deaths.is_empty()
    }

    /// A death whose clip can be saved by `now_ms` (handed out once). Not while a fight's
    /// kills are waiting: their clip has the death in it, if it's one you save.
    pub fn due_death(&mut self, now_ms: i64) -> Option<(i64, String)> {
        let ready = self.run.is_none() && self.deaths.first().is_some_and(|(at, _)| now_ms - at >= DEATH_WAIT_MS);
        ready.then(|| self.deaths.remove(0))
    }

    /// The fight's clip was saved: the deaths until now are in it.
    pub fn deaths_saved(&mut self) {
        self.deaths.clear();
    }

    /// The moment that's over by `now_ms`, if any (handed out once).
    pub fn due(&mut self, now_ms: i64) -> Option<Moment> {
        self.run.take_if(|r| now_ms - r.last >= WAIT_MS)
    }
}

/// The most kills in a row with no more than 10 s between them.
fn chain(kills: &[i64]) -> u32 {
    let (mut best, mut n) = (0, 0);
    for (i, k) in kills.iter().enumerate() {
        n = if i > 0 && k - kills[i - 1] <= CHAIN_MS { n + 1 } else { 1 };
        best = best.max(n);
    }
    best.min(5)
}

// ---------- The clips waiting ----------

static LOCK: Mutex<()> = Mutex::new(());

/// What's remembered about a clip, by its file name.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub file: String,
    pub title: String,
    /// The game's folder it moves into when kept
    pub folder: String,
    pub saved_ms: i64,
    pub seconds: f64,
    /// Each kill, in seconds before the clip's end
    pub from_end: Vec<f64>,
    /// That's your death, not a kill
    pub death: bool,
}

/// One clip for the Auto clips page.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoClip {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub saved_ms: i64,
    pub modified: i64,
    pub size: u64,
    pub seconds: f64,
    /// Where each kill is, in seconds from the start
    pub kills: Vec<f64>,
    /// Your death instead of a kill, in seconds from the start
    pub death: Option<f64>,
}

fn read_json<T: serde::de::DeserializeOwned + Default>(p: &Path) -> T {
    fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Written to the side and swapped in, so a crash never leaves half a file.
fn write_json(p: &Path, v: &impl Serialize) -> Result<(), String> {
    let tmp = p.with_extension("part");
    fs::write(&tmp, serde_json::to_vec(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&tmp, p).map_err(|e| e.to_string())
}

/// Every folder auto clips may be waiting in: this clips folder's, and earlier ones'.
pub fn roots(data: &Path, clips_dir: &str) -> Vec<PathBuf> {
    let mut out = vec![PathBuf::from(clips_dir).join(DIR)];
    for r in read_json::<Vec<PathBuf>>(&data.join(ROOTS)) {
        if !out.iter().any(|o| library::same_path(o, &r)) {
            out.push(r);
        }
    }
    out
}

/// Remember a clip that was just saved into `root`.
pub fn add(data: &Path, root: &Path, entry: Entry) -> Result<(), String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut known: Vec<PathBuf> = read_json(&data.join(ROOTS));
    if !known.iter().any(|k| library::same_path(k, root)) {
        known.push(root.to_path_buf());
        write_json(&data.join(ROOTS), &known)?;
    }
    let file = root.join(INDEX);
    let mut all: Vec<Entry> = read_json(&file);
    // Clips that are gone are forgotten after a while, not at once: Undo may bring them back.
    let old = entry.saved_ms - 60 * 86_400_000;
    all.retain(|e| e.file != entry.file && (e.saved_ms > old || root.join(&e.file).exists()));
    all.push(entry);
    write_json(&file, &all)
}

fn ms(t: std::time::SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The clips waiting in `roots`, newest first. One the index doesn't know (it was lost,
/// or a save finished after a crash) is listed too, so no file is ever stuck out of sight.
pub fn list(roots: &[PathBuf]) -> Vec<AutoClip> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(files) = fs::read_dir(root) else { continue };
        let index: Vec<Entry> = read_json(&root.join(INDEX));
        for f in files.flatten() {
            let p = f.path();
            let name = f.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !library::is_video(&p) {
                continue;
            }
            let Ok(meta) = f.metadata() else { continue };
            let modified = meta.modified().map(ms).unwrap_or(0);
            let e = index.iter().find(|e| e.file == name).cloned().unwrap_or(Entry {
                title: "Auto clip".into(),
                folder: "League of Legends".into(),
                saved_ms: modified,
                ..Default::default()
            });
            let mut at: Vec<f64> = e.from_end.iter().map(|k| e.seconds - k).filter(|k| *k >= 0.0).collect();
            let death = if e.death { at.pop() } else { None };
            out.push(AutoClip {
                path: p.to_string_lossy().into_owned(),
                title: e.title,
                folder: e.folder,
                saved_ms: e.saved_ms,
                modified,
                size: meta.len(),
                seconds: e.seconds,
                kills: at,
                death,
            });
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.saved_ms));
    out
}

/// The clip at `path`, only if it's one of the waiting ones.
pub fn find(roots: &[PathBuf], path: &str) -> Option<AutoClip> {
    list(roots).into_iter().find(|c| library::same_path(Path::new(&c.path), Path::new(path)))
}

/// A clip you keep, moved to `dest` (its place in the library, a free name).
pub fn move_to(from: &Path, dest: &Path) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Can't create the game's folder: {e}"))?;
    }
    if library::rename_patiently(from, dest).is_ok() {
        return Ok(());
    }
    if !from.exists() {
        return Err("That clip isn't there any more.".into());
    }
    // Another drive (the clips folder was changed): a checked copy, then the old one goes.
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dest.with_file_name(format!(".{name}.part"));
    let copied = crate::nas::copy_verified(from, &tmp, &mut |_, _| {}).and_then(|_| fs::rename(&tmp, dest).map_err(|e| e.to_string()));
    if let Err(e) = copied {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Couldn't move the clip into your library: {e}"));
    }
    let _ = fs::remove_file(from);
    Ok(())
}

/// The ones to delete by themselves now: saved more than `days` ago (0 = never).
pub fn too_old(roots: &[PathBuf], days: u32, now_ms: i64) -> Vec<PathBuf> {
    if days == 0 {
        return Vec::new();
    }
    let before = now_ms - days as i64 * 86_400_000;
    list(roots).into_iter().filter(|c| c.saved_ms > 0 && c.saved_ms < before).map(|c| PathBuf::from(c.path)).collect()
}

/// The tag a kept auto clip keeps its kills in: its length, then each kill in seconds
/// from the start ("29.5:9.9,15.9,19.9"). The length is there because an edit copies the
/// tag to its new file, where the kills are no longer in those places.
pub const KILLS_TAG: &str = "HINDSIGHT_KILLS";
/// Your deaths in the clip, written the same way (CS2).
pub const DEATHS_TAG: &str = "HINDSIGHT_DEATHS";

pub fn kills_tag(seconds: f64, kills: &[f64]) -> String {
    format!("{seconds:.2}:{}", kills.iter().map(|k| format!("{k:.2}")).collect::<Vec<_>>().join(","))
}

/// The kills in a clip `duration` long, from its tag: none when the tag was written for
/// a clip of another length (an edit of it).
pub fn parse_kills(tag: &str, duration: f64) -> Vec<f64> {
    let Some((len, list)) = tag.split_once(':') else { return Vec::new() };
    match len.trim().parse::<f64>() {
        Ok(len) if (len - duration).abs() <= 0.5 => {
            list.split(',').filter_map(|k| k.trim().parse::<f64>().ok()).filter(|k| k.is_finite() && *k >= 0.0 && *k <= duration).collect()
        }
        _ => Vec::new(),
    }
}

/// The tag for an edit that keeps `pieces` of the clip (seconds of the original), in order.
pub fn cut_kills(tag: &str, duration: f64, pieces: &[(f64, f64)]) -> String {
    let (own, mut out, mut at) = (parse_kills(tag, duration), Vec::new(), 0.0);
    for &(a, b) in pieces {
        let b = b.min(duration);
        out.extend(own.iter().filter(|k| (a..b).contains(*k)).map(|k| k - a + at));
        at += b - a;
    }
    if out.is_empty() { String::new() } else { kills_tag(at, &out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body() -> Value {
        json!({
            "activePlayer": { "riotId": "Me#NA1", "riotIdGameName": "Me", "riotIdTagLine": "NA1" },
            "allPlayers": [
                { "riotIdGameName": "Me", "riotIdTagLine": "NA1", "summonerName": "Me", "team": "ORDER", "championName": "Jinx" },
                { "riotIdGameName": "Friend", "riotIdTagLine": "NA1", "summonerName": "Friend", "team": "ORDER", "championName": "Ahri" },
                { "riotIdGameName": "Foe", "riotIdTagLine": "X", "summonerName": "Foe", "team": "CHAOS", "championName": "Zed" }
            ],
            "gameData": { "gameTime": 100.0, "mapName": "Map11" },
            "events": { "Events": [] }
        })
    }
    fn kill(id: u64, at: f64, who: &str) -> Value {
        json!({ "EventID": id, "EventName": "ChampionKill", "EventTime": at, "KillerName": who, "VictimName": "Foe", "Assisters": [] })
    }
    fn multi(id: u64, at: f64, who: &str, n: u64) -> Value {
        json!({ "EventID": id, "EventName": "Multikill", "EventTime": at, "KillerName": who, "KillStreak": n })
    }
    fn ace(id: u64, at: f64, team: &str) -> Value {
        json!({ "EventID": id, "EventName": "Ace", "EventTime": at, "Acer": "Friend", "AcingTeam": team })
    }
    fn watcher() -> Watcher {
        Watcher { me: Me::from(&body()), ..Default::default() }
    }
    /// Plays a match second by second, as Hindsight sees it, and returns what it would save
    /// and when (game seconds).
    fn play(w: &mut Watcher, all: &[Value], from: i64, to: i64) -> Vec<(i64, Moment)> {
        let mut out = Vec::new();
        for s in from..=to {
            let so_far: Vec<Value> = all.iter().filter(|e| e["EventTime"].as_f64().unwrap() <= s as f64).cloned().collect();
            let ev = json!({ "Events": so_far });
            if w.has_news(&ev) {
                w.tick(s as f64);
                w.feed(&ev, s as f64, s * 1000);
            }
            out.extend(w.due(s * 1000).map(|m| (s, m)));
        }
        out
    }

    fn died(id: u64, at: f64, by: &str) -> Value {
        json!({ "EventID": id, "EventName": "ChampionKill", "EventTime": at, "KillerName": by, "VictimName": "Me#NA1", "Assisters": [] })
    }

    /// Each death once, a few seconds after it, named after what killed you; one that comes
    /// with your kills waits for them, and is dropped only when their clip is saved.
    #[test]
    fn deaths_are_handed_out_once_the_fight_is_over() {
        let all = [died(1, 10.0, "Foe"), died(2, 40.0, "Turret_T2_C_05_A"), kill(3, 60.0, "Me"), died(4, 62.0, "Foe#X"), died(5, 100.0, "SRU_Baron"), died(6, 130.0, "Friend"), kill(7, 131.0, "Foe")];
        for saved in [true, false] {
            let mut w = watcher();
            let mut out = Vec::new();
            for s in 0..=140i64 {
                let so_far: Vec<Value> = all.iter().filter(|e| e["EventTime"].as_f64().unwrap() <= s as f64).cloned().collect();
                w.tick(s as f64);
                w.feed(&json!({ "Events": so_far }), s as f64, s * 1000);
                if w.due(s * 1000).is_some() && saved {
                    w.deaths_saved();
                }
                out.extend(w.due_death(s * 1000).map(|(at, t)| (s, at, t)));
            }
            let mut want = vec![(14, 10_000, "Killed by Zed · Jinx"), (44, 40_000, "Killed by a tower · Jinx"), (71, 62_000, "Killed by Zed · Jinx"), (104, 100_000, "Died · Jinx"), (134, 130_000, "Killed by Ahri · Jinx")];
            if saved {
                want.remove(2);
            }
            assert_eq!(out.iter().map(|(s, at, t)| (*s, *at, t.as_str())).collect::<Vec<_>>(), want, "fight saved: {saved}");
            assert!(!w.pending());
        }
    }

    #[test]
    fn knows_who_you_are() {
        let me = Me::from(&body()).unwrap();
        assert_eq!((me.team.as_str(), me.champion.as_str()), ("ORDER", "Jinx"));
        assert!(me.is(&json!("me")) && me.is(&json!("Me#NA1")) && !me.is(&json!("Foe")));
        let mut spectating = body();
        spectating["activePlayer"] = json!({ "error": "Spectator mode doesn't currently support this feature" });
        assert_eq!(Me::from(&spectating), None);
    }

    /// Keep writes the kills into the file next to the marks, and Studio reads them back.
    #[test]
    fn kills_go_into_the_kept_file() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("hs-kills-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let clip = d.join("auto.mkv");
        let mut a = crate::ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-t", "4", "-c:v", "mpeg4"]);
        a.push(clip.clone().into());
        crate::ffmpeg::run("ffmpeg", &a).unwrap();
        let len = library::probe(&clip.to_string_lossy()).unwrap().duration;
        library::set_format_tags(&clip, &[("HINDSIGHT_MARKS", "2.0"), (KILLS_TAG, &kills_tag(len, &[1.0, 2.5]))]).unwrap();
        let p = clip.to_string_lossy();
        assert_eq!(library::format_tag(&p, "HINDSIGHT_MARKS"), "2.0");
        assert_eq!(parse_kills(&library::format_tag(&p, KILLS_TAG), len), [1.0, 2.5]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn kills_stay_with_the_clip_but_not_its_edits() {
        let tag = kills_tag(29.505, &[9.9, 15.94, 19.9]);
        assert_eq!(tag, "29.50:9.90,15.94,19.90");
        assert_eq!(parse_kills(&tag, 29.52), [9.9, 15.94, 19.9]);
        assert!(parse_kills(&tag, 12.0).is_empty(), "a trim of it");
        assert_eq!(cut_kills(&tag, 29.52, &[(8.0, 12.0), (15.0, 99.0)]), "18.52:1.90,4.94,8.90", "moved along with what's kept");
        assert_eq!(cut_kills(&tag, 29.52, &[(0.0, 5.0)]), "");
        assert!(parse_kills("", 30.0).is_empty());
        assert!(parse_kills("junk", 30.0).is_empty());
        assert_eq!(parse_kills("10:2,x,40,-1", 10.0), [2.0]);
    }

    #[test]
    fn kills_in_a_row_are_one_clip() {
        let ev = [kill(1, 100.4, "Me"), kill(2, 108.0, "Me"), multi(3, 108.0, "Me", 2), kill(4, 112.5, "Friend"), kill(5, 116.2, "Me"), multi(6, 116.2, "Me", 3)];
        let got = play(&mut watcher(), &ev, 90, 200);
        assert_eq!(got.len(), 1, "{got:?}");
        let (at, m) = &got[0];
        assert_eq!((m.streak, m.kills.len(), m.title().as_str()), (3, 3, "Triple kill · Jinx"));
        assert_eq!(m.kills[0], 100_400, "on the wall clock, from the game's own");
        assert!((127..=129).contains(at), "about 11 s after the last kill: {at}");
        // From 10 s before the first kill; never more than the buffer holds.
        assert_eq!(seconds(m.kills[0], 128_000, 10, 120), 38);
        assert_eq!(seconds(m.kills[0], 128_000, 10, 30), 30);
        // A long wait after the last kill is cut to 10 s; a short one stays.
        assert_eq!((waiting(0, 76_000), waiting(0, 25_000), waiting(0, 9_000)), (66.0, 0.0, 0.0));
    }

    #[test]
    fn only_your_kills_and_only_once() {
        assert!(play(&mut watcher(), &[kill(1, 100.0, "Friend"), kill(2, 101.0, "Foe"), ace(3, 101.0, "ORDER")], 90, 150).is_empty(), "an ace with none of your kills isn't yours");
        let mut w = watcher();
        let ev = [kill(1, 100.0, "Me"), kill(2, 140.0, "Me")];
        let got = play(&mut w, &ev, 90, 200);
        assert_eq!(got.len(), 2, "40 s apart: two moments");
        assert!(got.iter().all(|(_, m)| m.title() == "Kill · Jinx"));
        // League not answering for a moment, then the same events again: nothing twice.
        assert!(!w.has_news(&json!({ "Events": ev })));
        assert!(play(&mut w, &ev, 201, 260).is_empty());
    }

    #[test]
    fn aces_are_your_teams() {
        let got = play(&mut watcher(), &[kill(1, 100.0, "Me"), kill(2, 103.0, "Friend"), ace(3, 103.0, "ORDER")], 90, 150);
        assert_eq!((got.len(), got[0].1.title().as_str()), (1, "Ace · Jinx"));
        let got = play(&mut watcher(), &[kill(1, 100.0, "Me"), ace(2, 103.0, "CHAOS")], 90, 150);
        assert_eq!(got[0].1.title(), "Kill · Jinx", "their ace isn't yours");
    }

    #[test]
    fn a_late_fifth_kill_still_shows_all_five() {
        let mut ev = vec![kill(1, 100.0, "Me")];
        for (i, at) in [105.0, 110.0, 115.0].into_iter().enumerate() {
            ev.push(kill(2 + 2 * i as u64, at, "Me"));
            ev.push(multi(3 + 2 * i as u64, at, "Me", 2 + i as u64));
        }
        ev.push(kill(9, 140.0, "Me"));
        ev.push(multi(10, 140.0, "Me", 5));
        let got = play(&mut watcher(), &ev, 90, 200);
        let titles: Vec<String> = got.iter().map(|(_, m)| m.title()).collect();
        assert_eq!(titles, ["Quadra kill · Jinx", "Pentakill · Jinx"]);
        assert_eq!(got[1].1.kills, [100_000, 105_000, 110_000, 115_000, 140_000]);
    }

    #[test]
    fn started_mid_match_and_the_next_match() {
        let mut w = watcher();
        let old = [kill(1, 100.0, "Me"), multi(2, 100.0, "Me", 2)];
        assert!(play(&mut w, &old, 600, 660).is_empty(), "kills from before Hindsight looked aren't in the buffer");
        w.tick(12.0);
        assert_eq!(w.me, None, "the clock went back: another match, so ask who you are again");
        w.me = Me::from(&body());
        assert_eq!(play(&mut w, &[kill(1, 100.0, "Me")], 13, 150).len(), 1, "the same event number in the next match is new");
    }

    #[test]
    fn what_to_save() {
        let m = |streak, ace| Moment { kills: vec![0], last: 0, streak, ace, champion: String::new() };
        let sums: Vec<[bool; 4]> = ["kill", "double", "triple", "ace"].iter().map(|min| [m(1, false), m(2, false), m(3, false), m(1, true)].map(|x| x.passes(min))).collect();
        assert_eq!(sums, [[true; 4], [false, true, true, true], [false, false, true, true], [false, false, false, true]]);
        assert!(m(5, false).passes("ace"), "a penta counts as one");
        assert_eq!(m(5, true).title(), "Pentakill");
    }

    /// Kept from Studio: the player still has it open while its marks are written and it moves.
    #[test]
    fn kept_while_its_playing() {
        let d = std::env::temp_dir().join(format!("hindsight-auto-open-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join(DIR)).unwrap();
        let (from, part, to) = (d.join(DIR).join("a.mkv"), d.join(DIR).join(".a.part"), d.join("League of Legends").join("a.mkv"));
        fs::write(&from, b"clip").unwrap();
        fs::write(&part, b"clip with marks").unwrap();
        let playing = fs::File::open(&from).unwrap();
        library::rename_patiently(&part, &from).unwrap();
        let playing_still = fs::File::open(&from).unwrap();
        move_to(&from, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"clip with marks");
        assert!(!from.exists());
        drop((playing, playing_still));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn waits_until_kept() {
        let base = std::env::temp_dir().join(format!("hs-auto-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (data, clips, old_clips) = (base.join("data"), base.join("clips"), base.join("old"));
        let (root, old_root) = (clips.join(DIR), old_clips.join(DIR));
        for d in [&data, &root, &old_root] {
            fs::create_dir_all(d).unwrap();
        }
        let day = 86_400_000;
        let now = 100 * day;
        let entry = |file: &str, at: i64| Entry { file: file.into(), title: "Triple kill · Jinx".into(), folder: "League of Legends".into(), saved_ms: at, seconds: 40.0, from_end: vec![30.0, 11.0, 55.0], ..Default::default() };
        fs::write(old_root.join("a.mkv"), b"old one").unwrap();
        add(&data, &old_root, entry("a.mkv", now - 8 * day)).unwrap();
        fs::write(root.join("b.mkv"), b"new one").unwrap();
        add(&data, &root, entry("b.mkv", now - day)).unwrap();
        fs::write(root.join(".c.saving.mkv"), b"half").unwrap();

        // Nothing else in Hindsight sees them: not the library, not the NAS copying.
        assert!(library::scan(&clips, &[]).is_empty());
        assert!(crate::nas::scan_nas(&clips).is_empty());

        let roots = roots(&data, &clips.to_string_lossy());
        let all = list(&roots);
        assert_eq!(all.iter().map(|c| Path::new(&c.path).file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>(), ["b.mkv", "a.mkv"], "an earlier clips folder's too");
        assert_eq!(all[0].kills, [10.0, 29.0], "a kill from before the clip's start isn't on its bar");
        assert_eq!(too_old(&roots, 7, now), [old_root.join("a.mkv")]);
        assert!(too_old(&roots, 0, now).is_empty() && too_old(&roots, 30, now).is_empty());

        // Only the waiting ones can be kept or deleted.
        fs::write(clips.join("mine.mkv"), b"mine").unwrap();
        assert!(find(&roots, &clips.join("mine.mkv").to_string_lossy()).is_none());
        let c = find(&roots, &root.join("b.mkv").to_string_lossy()).unwrap();
        let dest = clips.join(&c.folder).join("b.mkv");
        move_to(Path::new(&c.path), &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"new one");
        assert_eq!((list(&roots).len(), library::scan(&clips, &[]).len()), (1, 2));

        // A file the index doesn't know still shows.
        fs::write(root.join("lost.mkv"), b"x").unwrap();
        assert!(list(&roots).iter().any(|c| c.title == "Auto clip" && c.saved_ms > 0));
        let _ = fs::remove_dir_all(&base);
    }
}
