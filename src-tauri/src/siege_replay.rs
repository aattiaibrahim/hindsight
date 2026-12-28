//! Who was in a Rainbow Six Siege match, from the match replays Siege saves on this PC
//! (Options → Gameplay → Match Replay). No account, key or network: each round's
//! replay file (`MatchReplay\Match-<date>\Match-<date>-R01.rec`) starts with a plain
//! header listing the ten players (name, team, operator), when the round started and
//! who recorded it, the score before and after the round, and its number. The rest of
//! the file is zstd-compressed game data; kills are read from it (see `kills_in`).
//!
//! The header's layout follows r6-dissect (MIT, github.com/redraskal/r6-dissect):
//! "dissect", a version block that ends at the second run of seven zero bytes, then
//! key/value strings, each a length byte, seven zero bytes and the text, until
//! "endtime". The kill events follow r6-dissect's reader too. Checked against replays
//! from Y11S4.

use crate::autoclip::Moment;
use crate::streamers::{Match, Player};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The most of a replay read for its header (a header is about 4 KB).
const HEADER_MAX: usize = 64 * 1024;
/// A clip made before a match's first round file was written (that round, its
/// operator pick and the loading before it) or after its last (the end screen).
const BEFORE_MS: i64 = 8 * 60 * 1000;
/// How long a match's result stays on your Discord status: shorter than the next one's first round.
const RESULT_MS: i64 = 3 * 60 * 1000;
const AFTER_MS: i64 = 3 * 60 * 1000;
/// The newest matches looked at in a replay folder.
const MATCHES_MAX: usize = 400;

#[derive(Debug, Clone, PartialEq)]
pub struct SiegePlayer {
    pub id: String,
    pub name: String,
    pub team: String,
    pub operator: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Round {
    /// When the round started (ms), if the replay says.
    pub start_ms: Option<i64>,
    /// The player id of who recorded it (you).
    pub recorder: String,
    pub players: Vec<SiegePlayer>,
    /// Overtime round number (0: not overtime)
    pub overtime: u32,
    /// Each team's rounds won before this round and after it (by team "0" and "1")
    pub before: [Option<u32>; 2],
    pub after: [Option<u32>; 2],
    /// The match's rounds, and the most overtime adds (0: not said)
    pub rounds: u32,
    pub overtime_rounds: u32,
    /// The map, as Siege's own number
    pub map: String,
}

const PLAYER_KEYS: &[&str] = &["playerid", "profileid", "playername", "team", "heroname", "alliance", "roleimage", "rolename", "roleportrait"];

/// "TUBARÃO" → "Tubarão", "IQ" stays "IQ".
fn operator_name(raw: &str) -> String {
    if raw.chars().count() <= 2 {
        return raw.to_string();
    }
    let mut out = String::new();
    let mut first = true;
    for c in raw.chars() {
        if first {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        first = !c.is_alphanumeric();
    }
    out
}

/// A round's header, from the start of its replay file. None: not a replay, or a layout
/// this doesn't know.
pub fn parse_header(b: &[u8]) -> Option<Round> {
    if b.get(..7)? != b"dissect" {
        return None;
    }
    // The version block ends at the second run of seven zero bytes.
    let mut o = 7;
    let (mut zeros, mut runs) = (0, 0);
    while runs < 2 {
        let x = *b.get(o)?;
        o += 1;
        if x == 0 {
            if zeros == 6 {
                zeros = 0;
                runs += 1;
            } else {
                zeros += 1;
            }
        } else {
            zeros = 0;
        }
    }
    let mut text = || -> Option<String> {
        let len = *b.get(o)? as usize;
        if b.get(o + 1..o + 8)? != [0u8; 7] {
            return None;
        }
        let s = String::from_utf8_lossy(b.get(o + 8..o + 8 + len)?).into_owned();
        o += 8 + len;
        Some(s)
    };
    let mut round = Round::default();
    let mut current: Option<SiegePlayer> = None;
    for _ in 0..2000 {
        // A string this doesn't understand ends the header: the players read so far count.
        let Some(k) = text() else { break };
        let Some(v) = text() else { break };
        if k == "playerid" {
            if let Some(p) = current.take() {
                round.players.push(p);
            }
            current = Some(SiegePlayer { id: v, name: String::new(), team: String::new(), operator: String::new() });
            continue;
        }
        if let Some(p) = current.as_mut().filter(|_| PLAYER_KEYS.contains(&k.as_str())) {
            match k.as_str() {
                "playername" => p.name = v,
                "team" => p.team = v,
                "rolename" => p.operator = operator_name(&v),
                _ => {}
            }
            continue;
        }
        if let Some(p) = current.take() {
            round.players.push(p);
        }
        match k.as_str() {
            "recordingplayerid" => round.recorder = v,
            "worldid" => round.map = v,
            "starttime" => round.start_ms = v.parse().ok(),
            "overtimeroundnumber" => round.overtime = v.parse().unwrap_or(0),
            "startingteamscore0" => round.before[0] = v.parse().ok(),
            "startingteamscore1" => round.before[1] = v.parse().ok(),
            "teamscore0" => round.after[0] = v.parse().ok(),
            "teamscore1" => round.after[1] = v.parse().ok(),
            "roundspermatch" => round.rounds = v.parse().unwrap_or(0),
            "roundspermatchovertime" => round.overtime_rounds = v.parse().unwrap_or(0),
            // The last string of the header.
            "endtime" => break,
            _ => {}
        }
    }
    if let Some(p) = current.take() {
        round.players.push(p);
    }
    round.players.retain(|p| !p.name.is_empty());
    (!round.players.is_empty()).then_some(round)
}

pub fn read_header(path: &Path) -> Option<Round> {
    let mut f = fs::File::open(path).ok()?;
    let mut b = Vec::with_capacity(HEADER_MAX);
    f.by_ref().take(HEADER_MAX as u64).read_to_end(&mut b).ok()?;
    parse_header(&b)
}

/// One death in a round: who killed whom (no killer: they died some other way, like
/// falling or their own gadget), and whether it was a headshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kill {
    pub killer: String,
    pub victim: String,
    pub headshot: bool,
    /// Milliseconds after the round's start time in the header, if the round's clock was read
    #[serde(default)]
    pub at_ms: Option<i64>,
}

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
/// A kill feed message in the game data, and the bytes that say it's a kill.
const KILL_EVENT: [u8; 5] = [0x59, 0x34, 0xE5, 0x8B, 0x04];
const KILL_MARK: [u8; 5] = [0x22, 0xD9, 0x13, 0x3C, 0xBA];
/// The round clock (whole seconds left), then its size (4) and value.
const CLOCK: [u8; 5] = [0x1F, 0x07, 0xEF, 0xC9, 4];
/// The clock starts this long after the header's start time (measured against the kill feed
/// in a real clip: within about a second).
const CLOCK_START_MS: i64 = 3000;

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// A round's game data: every zstd frame after the header, decompressed and joined. None:
/// not a replay. A few tens of MB, and a fraction of a second to a second to read.
pub fn round_data(path: &Path) -> Option<Vec<u8>> {
    let b = fs::read(path).ok()?;
    if b.get(..7)? != b"dissect" {
        return None;
    }
    let mut out = Vec::new();
    let mut o = 7;
    while let Some(i) = find(&b[o..], &ZSTD_MAGIC) {
        let start = o + i;
        let mut src: &[u8] = &b[start..];
        let left = src.len();
        if let Ok(mut d) = ruzstd::decoding::StreamingDecoder::new(&mut src) {
            let mut part = Vec::new();
            // A frame cut short still gives what it decoded.
            let _ = d.read_to_end(&mut part);
            out.extend_from_slice(&part);
        }
        // Past the frame read (or just its magic, if it wasn't one).
        o = start + (left - src.len()).max(ZSTD_MAGIC.len());
    }
    (!out.is_empty()).then_some(out)
}

/// The kills in a round's game data, in order, once each (a player dies once a round).
pub fn kills_in(d: &[u8]) -> Vec<Kill> {
    let mut out: Vec<Kill> = Vec::new();
    let clock = clock(d);
    let mut at = 0;
    while let Some(i) = find(&d[at..], &KILL_EVENT) {
        at += i + KILL_EVENT.len();
        if let Some(mut k) = kill_at(d, at)
            && !out.iter().any(|x| x.victim == k.victim)
        {
            k.at_ms = clock.iter().take_while(|(o, _)| *o < at).last().map(|(_, s)| CLOCK_START_MS + s * 1000);
            out.push(k);
        }
    }
    out
}

/// Where the round's clock ticks in the game data, and the seconds counted by then. It counts
/// down, and jumps when a phase starts (preparation, action, defuser): only steps count.
fn clock(d: &[u8]) -> Vec<(usize, i64)> {
    let mut out = Vec::new();
    let (mut at, mut passed, mut was) = (0, 0i64, None);
    while let Some(i) = find(&d[at..], &CLOCK) {
        at += i + CLOCK.len();
        let Some(v) = d.get(at..at + 4) else { break };
        let left = i64::from(u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
        if let Some(w) = was
            && (1..=3).contains(&(w - left))
        {
            passed += w - left;
        }
        was = Some(left);
        out.push((at, passed));
    }
    out
}

/// A kill feed message starting at `o` (just past KILL_EVENT), if it's a kill.
fn kill_at(d: &[u8], mut o: usize) -> Option<Kill> {
    o += 38;
    // A message with text (not a kill) has its length here.
    if *d.get(o)? != 0 {
        return None;
    }
    o += 1;
    if d.get(o..o + KILL_MARK.len())? != KILL_MARK {
        return None;
    }
    o += KILL_MARK.len();
    let text = |o: &mut usize| -> Option<String> {
        let n = *d.get(*o)? as usize;
        let s = String::from_utf8_lossy(d.get(*o + 1..*o + 1 + n)?).into_owned();
        *o += 1 + n;
        Some(s)
    };
    let killer = text(&mut o)?;
    o += 15;
    let victim = text(&mut o)?;
    if victim.is_empty() {
        return None;
    }
    let headshot = !killer.is_empty() && d.get(o + 56) == Some(&1);
    Some(Kill { killer, victim, headshot, at_ms: None })
}

/// Where Siege keeps its replays: its folder in each Steam library, Ubisoft Connect's
/// usual place, and the folder of the Siege program Hindsight has seen running.
pub fn replay_dirs() -> Vec<PathBuf> {
    const GAME: &str = "Tom Clancy's Rainbow Six Siege";
    let mut dirs: Vec<PathBuf> = crate::game_icons::steam_libraries().into_iter().map(|l| l.join("common").join(GAME).join("MatchReplay")).collect();
    for root in [r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games", r"C:\Program Files\Ubisoft\Ubisoft Game Launcher\games"] {
        dirs.push(Path::new(root).join(GAME).join("MatchReplay"));
    }
    if let Some(exe) = crate::game_icons::known_program(GAME)
        && let Some(d) = exe.parent()
    {
        dirs.push(d.join("MatchReplay"));
    }
    dirs.sort();
    dirs.dedup();
    dirs.retain(|d| d.is_dir());
    dirs
}

/// A saved match: its folder name and its round files with when each was written (ms).
#[derive(Debug, Clone)]
pub struct Saved {
    pub name: String,
    pub rounds: Vec<(PathBuf, i64)>,
}

fn mtime_ms(p: &Path) -> Option<i64> {
    let t = fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// The matches saved in these folders, newest first.
pub fn saved(dirs: &[PathBuf]) -> Vec<Saved> {
    newest(dirs, MATCHES_MAX)
}

/// The newest `max` matches of each folder, newest first.
fn newest(dirs: &[PathBuf], max: usize) -> Vec<Saved> {
    let mut out = Vec::new();
    for d in dirs {
        let mut folders: Vec<(PathBuf, i64)> = fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| Some((e.path(), mtime_ms(&e.path())?)))
            .collect();
        folders.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
        for (f, _) in folders.into_iter().take(max) {
            let mut rounds: Vec<(PathBuf, i64)> = fs::read_dir(&f)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rec")))
                .filter_map(|p| Some((p.clone(), mtime_ms(&p)?)))
                .collect();
            if rounds.is_empty() {
                continue;
            }
            rounds.sort_by_key(|(_, t)| *t);
            out.push(Saved { name: f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), rounds });
        }
    }
    out.sort_by_key(|m| std::cmp::Reverse(m.rounds.last().map(|r| r.1).unwrap_or(0)));
    out
}

/// The saved match a clip (from `start_ms` to `end_ms`) was in, and the round file to
/// read: the round that was on when the clip ended (each file is written as its round
/// ends), else the last one.
pub fn round_for<'a>(matches: &'a [Saved], start_ms: i64, end_ms: i64) -> Option<(&'a Saved, &'a Path)> {
    let m = matches.iter().find(|m| {
        let first = m.rounds.first().map(|r| r.1).unwrap_or(0);
        let last = m.rounds.last().map(|r| r.1).unwrap_or(0);
        end_ms >= first - BEFORE_MS && start_ms <= last + AFTER_MS
    })?;
    let file = m.rounds.iter().find(|(_, t)| *t >= end_ms).or(m.rounds.last()).map(|(p, _)| p.as_path())?;
    Some((m, file))
}

/// A round as a match the streamer finder can use, and your own key in it.
pub fn as_match(saved: &Saved, round: &Round) -> (Match, String) {
    let first = saved.rounds.first().map(|r| r.1).unwrap_or(0);
    let last = saved.rounds.last().map(|r| r.1).unwrap_or(0);
    let started_ms = round.start_ms.map(|s| s.min(first)).unwrap_or(first - BEFORE_MS);
    let players: Vec<Player> =
        round.players.iter().map(|p| Player { name: p.name.clone(), tag: String::new(), team: p.team.clone(), agent: p.operator.clone(), ..Default::default() }).collect();
    let me = round.players.iter().find(|p| p.id == round.recorder).map(|p| crate::streamers::key_of(&p.name, "")).unwrap_or_default();
    (
        Match { id: format!("siege:{}", saved.name), map: String::new(), started_ms, length_ms: (last - started_ms).max(1), players, kills: Vec::new(), teams: Vec::new(), ..Default::default() },
        me,
    )
}

/// A map from Siege's own number for it. A reworked map gets a new number. "" for one this
/// doesn't know. (From r6-dissect, MIT, and other replay readers that agree.)
pub fn map_name(number: &str) -> &'static str {
    match number {
        "355496559878" | "413779563590" => "Bank",
        "2697268122" => "Bartlett University",
        "305979357167" | "407987100456" => "Border",
        "419965653950" => "Calypso Casino",
        "259816839773" | "407558616688" => "Chalet",
        "407193663917" | "837214085" => "Clubhouse",
        "42090092951" | "436375283234" => "Coastline",
        "2609221242" | "379218689149" | "418126004176" => "Consulate",
        "365284490964" => "Emerald Plains",
        "329867321446" => "Favela",
        "126196841359" | "398899676157" => "Fortress",
        "127951053400" => "Hereford Base",
        "237873412352" => "House",
        "1378191338" | "413845419788" => "Kafe Dostoyevsky",
        "1460220617" | "441408792952" => "Kanal",
        "388073319671" | "417890697769" => "Lair",
        "378595635123" | "418119057546" => "Nighthaven Labs",
        "231702797556" | "434715462383" => "Oregon",
        "362605108559" | "441825219764" => "Outback",
        "2609218856" => "Presidential Plane",
        "276279025182" => "Skyscraper",
        "270063334510" => "Stadium Bravo",
        "405306299908" => "Stadium",
        "199824623654" | "430788891316" => "Theme Park",
        "454245490351" | "53627213396" => "Tower",
        "409325881472" | "88107330328" => "Villa",
        "1767965020" => "Yacht",
        _ => "",
    }
}

/// What a match came to for you, kept for good: Siege clears its old replays away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Its replay folder's name
    pub id: String,
    pub started_ms: i64,
    pub ended_ms: i64,
    /// As Siege's own number
    pub map: String,
    pub won: u32,
    pub lost: u32,
    /// The rounds left to play when its replays end: you left, or it was cut short
    pub unfinished: bool,
    /// Your kills, deaths and headshot kills. None: not every round could be read.
    pub kills: Option<[u32; 3]>,
    /// Your operator each round
    pub ops: Vec<String>,
}

fn outcome(m: &Saved) -> Option<Outcome> {
    let rounds: Vec<Round> = m.rounds.iter().filter_map(|(p, _)| read_header(p)).collect();
    let kills: Option<Vec<Vec<Kill>>> = m.rounds.iter().map(|(p, _)| quietly(|| round_data(p).map(|d| kills_in(&d)))).collect();
    outcome_of(m, &rounds, kills.filter(|_| rounds.len() == m.rounds.len()))
}

fn outcome_of(m: &Saved, rounds: &[Round], kills: Option<Vec<Vec<Kill>>>) -> Option<Outcome> {
    let last = rounds.last()?;
    let me = last.players.iter().find(|p| p.id == last.recorder)?;
    let team: usize = me.team.parse().ok().filter(|t| *t < 2)?;
    let count = |f: &dyn Fn(&Kill) -> bool| kills.iter().flatten().flatten().filter(|k| f(k)).count() as u32;
    Some(Outcome {
        id: m.name.clone(),
        started_ms: rounds[0].start_ms.unwrap_or(m.rounds.first()?.1),
        ended_ms: m.rounds.last()?.1,
        map: last.map.clone(),
        won: last.after[team]?,
        lost: last.after[1 - team]?,
        unfinished: standing(last).is_some(),
        // No kills at all: a format Siege changed.
        kills: kills.as_ref().is_some_and(|k| k.iter().any(|r| !r.is_empty())).then(|| {
            [count(&|k| k.killer == me.name), count(&|k| k.victim == me.name), count(&|k| k.killer == me.name && k.headshot)]
        }),
        ops: rounds.iter().map(|r| r.players.iter().find(|p| p.id == r.recorder).map(|p| p.operator.clone()).unwrap_or_default()).collect(),
    })
}

/// Keep what each finished match came to in siege_matches.json, the oldest first (they go
/// first), until `stop`. The replays themselves are only read.
pub fn keep_outcomes(dir: &Path, replays: &[Saved], now_ms: i64, stop: impl Fn() -> bool) {
    let file = dir.join("siege_matches.json");
    let Some(mut all) = crate::streamers::kept::<Outcome>(&file) else { return };
    for m in replays.iter().rev() {
        if stop() {
            return;
        }
        if m.rounds.last().is_none_or(|(_, t)| now_ms - t < BEFORE_MS) || all.iter().any(|o| o.id == m.name) {
            continue;
        }
        if let Some(o) = outcome(m) {
            all.push(o);
            crate::streamers::save(&file, &all);
        }
    }
}

/// The match being played, for your Discord status, as its rounds are saved (Siege writes
/// each one about 8 seconds after it ends).
#[derive(Default)]
pub struct Live {
    dirs: Option<Vec<PathBuf>>,
    /// Your kills and deaths in each round read so far (None: it couldn't be read).
    kd: HashMap<PathBuf, Option<(u32, u32)>>,
    /// The last round's file, what it came to, and how long that shows.
    last: Option<(PathBuf, Option<String>, i64)>,
    /// The map of the last round read (None: one this doesn't know).
    pub map: Option<String>,
}

impl Live {
    /// "Winning 3–2 · K/D 1.5" (your score first), then "Won 4–2 · K/D 1.5" for a few minutes.
    /// None: no match on, or its first round.
    pub fn line(&mut self, now_ms: i64) -> Option<String> {
        let dirs = self.dirs.get_or_insert_with(replay_dirs);
        let m = newest(dirs, 1).into_iter().next()?;
        let (file, written) = m.rounds.last()?;
        // Long after its last round: you left it.
        if now_ms - written > BEFORE_MS {
            return None;
        }
        // Nothing new, or it may still be being written.
        if now_ms - written < 3000 || self.last.as_ref().is_some_and(|(f, ..)| f == file) {
            return self.last.as_ref().filter(|(f, _, shows)| f != file || now_ms - written <= *shows).and_then(|(_, line, _)| line.clone());
        }
        let h = read_header(file);
        self.map = h.as_ref().map(|h| map_name(&h.map)).filter(|m| !m.is_empty()).map(Into::into);
        let result = h.as_ref().and_then(result);
        let shows = if result.is_some() { RESULT_MS } else { BEFORE_MS };
        let line = h.and_then(|h| {
            let mut s = result.or_else(|| standing(&h))?;
            for (p, _) in &m.rounds {
                if !self.kd.contains_key(p) {
                    self.kd.insert(p.clone(), quietly(|| your_kd(p)));
                }
            }
            // Every round's, or none: part of them would be a wrong number.
            if let Some(all) = m.rounds.iter().map(|(p, _)| self.kd[p]).collect::<Option<Vec<_>>>() {
                s = format!("{s} · {}", crate::discord_rpc::kd(all.iter().map(|k| u64::from(k.0)).sum(), all.iter().map(|k| u64::from(k.1)).sum()));
            }
            Some(s)
        });
        self.last = Some((file.clone(), line.clone(), shows));
        line.filter(|_| now_ms - written <= shows)
    }
}

/// A round's file is read once it's this old (it's written whole within a second), and only
/// while it's this new: older ones are history (Hindsight started mid-match).
const SETTLED_MS: i64 = 3000;
const FRESH_MS: i64 = 30_000;

/// Your kills in each round, for auto clips, as Siege saves the round's replay.
pub struct Follower {
    dirs: Vec<PathBuf>,
    last: Option<PathBuf>,
    /// The match was decided by the last round read
    pub over: bool,
}

impl Follower {
    pub fn new() -> Self {
        Follower { dirs: replay_dirs(), last: None, over: false }
    }

    /// Your kills in the round that just ended, once.
    pub fn look(&mut self, now_ms: i64) -> Option<Moment> {
        let m = newest(&self.dirs, 1).into_iter().next()?;
        let (file, written) = m.rounds.last()?;
        if now_ms - written < SETTLED_MS || self.last.as_ref() == Some(file) {
            return None;
        }
        self.last = Some(file.clone());
        if now_ms - written > FRESH_MS {
            return None;
        }
        let h = read_header(file)?;
        self.over = standing(&h).is_none();
        your_moment(&h, &quietly(|| round_data(file).map(|d| kills_in(&d)))?)
    }
}

/// Your kills of the other team in a round, at the wall clock's times. None: you got none,
/// or their times couldn't be read.
fn your_moment(h: &Round, kills: &[Kill]) -> Option<Moment> {
    let start = h.start_ms?;
    let me = h.players.iter().find(|p| p.id == h.recorder)?;
    let enemy = |name: &str| h.players.iter().any(|p| p.name == name && p.team != me.team);
    let at: Vec<i64> = kills.iter().filter(|k| k.killer == me.name && enemy(&k.victim)).filter_map(|k| Some(start + k.at_ms?)).collect();
    Some(Moment { last: *at.last()?, streak: at.len() as u32, ace: at.len() >= 5, champion: me.operator.clone(), kills: at })
}

/// The score after this round. None: the match is over, or the
/// replay doesn't say.
fn standing(h: &Round) -> Option<String> {
    let (you, them, over) = tally(h)?;
    (!over).then(|| crate::discord_rpc::score(you.into(), them.into()))
}

/// How the match ended. None: it isn't over, or the replay doesn't say.
fn result(h: &Round) -> Option<String> {
    let (you, them, over) = tally(h)?;
    let how = if you > them { "Won" } else if you < them { "Lost" } else { "Draw" };
    over.then(|| format!("{how} {you}–{them}"))
}

/// Your score, theirs, and whether that decided the match.
fn tally(h: &Round) -> Option<(u32, u32, bool)> {
    let me: usize = h.players.iter().find(|p| p.id == h.recorder)?.team.parse().ok().filter(|t| *t < 2)?;
    let (you, them) = (h.after[me]?, h.after[1 - me]?);
    let half = h.rounds / 2;
    let (most, least) = (you.max(them), you.min(them));
    // Won outright (4–2), or in overtime (5–4), or every round played (a draw).
    let over = h.rounds > 0 && ((most > half && least < half) || most > half + h.overtime_rounds / 2 || you + them >= h.rounds + h.overtime_rounds);
    Some((you, them, over))
}

/// Your kills and deaths in a round. None: not read, or no kills in it (a format Siege
/// changed reads as none).
fn your_kd(path: &Path) -> Option<(u32, u32)> {
    let h = read_header(path)?;
    let me = &h.players.iter().find(|p| p.id == h.recorder)?.name;
    let kills = kills_in(&round_data(path)?);
    let count = |f: fn(&Kill) -> &String| kills.iter().filter(|k| f(k) == me).count() as u32;
    (!kills.is_empty()).then(|| (count(|k| &k.killer), count(|k| &k.victim)))
}

/// "1.5", "2"; with no deaths, the kills.
/// Runs `f` only on time the game leaves over (processor, disk and memory).
fn quietly<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END};
        struct Normal;
        impl Drop for Normal {
            fn drop(&mut self) {
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
            }
        }
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        let _normal = Normal;
        f()
    }
    #[cfg(not(windows))]
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(me: &str, score: [u32; 2], rounds: u32, overtime_rounds: u32) -> Round {
        let p = |id: &str, team: &str| SiegePlayer { id: id.into(), name: id.into(), team: team.into(), operator: String::new() };
        Round { recorder: "me".into(), players: vec![p("me", me), p("x", "0")], after: score.map(Some), rounds, overtime_rounds, ..Default::default() }
    }

    #[test]
    fn the_match_so_far_and_when_its_over() {
        let ranked = |me, score| standing(&round(me, score, 6, 3));
        assert_eq!(ranked("0", [3, 2]).as_deref(), Some("Winning 3–2"));
        assert_eq!(ranked("1", [3, 2]).as_deref(), Some("Losing 2–3"), "your score first");
        assert_eq!(ranked("1", [3, 3]).as_deref(), Some("Tied 3–3"), "overtime");
        assert_eq!(ranked("1", [4, 3]).as_deref(), Some("Losing 3–4"));
        assert_eq!(ranked("1", [4, 4]).as_deref(), Some("Tied 4–4"));
        for over in [[4, 0], [2, 4], [5, 3], [4, 5]] {
            assert_eq!(ranked("0", over), None, "{over:?}");
        }
        // First to three, with one overtime round; and a mode that can draw.
        assert_eq!(standing(&round("0", [2, 2], 4, 1)).as_deref(), Some("Tied 2–2"));
        assert_eq!(standing(&round("0", [3, 2], 4, 1)), None);
        assert_eq!(standing(&round("0", [2, 2], 4, 0)), None);
        assert_eq!(standing(&round("0", [4, 0], 0, 0)).as_deref(), Some("Winning 4–0"), "not said how many: no guess");
        assert_eq!(standing(&round("7", [1, 0], 6, 3)), None);
        let ended = |me, score| result(&round(me, score, 6, 3));
        assert_eq!([ended("1", [1, 4]), ended("0", [4, 5]), ended("0", [3, 1])], [Some("Won 4–1".into()), Some("Lost 4–5".into()), None]);
        assert_eq!(result(&round("0", [2, 2], 4, 0)).as_deref(), Some("Draw 2–2"));
    }

    #[test]
    fn what_a_match_came_to() {
        let m = Saved { name: "m1".into(), rounds: vec![(PathBuf::from("1"), 1000), (PathBuf::from("2"), 2000)] };
        let k = |killer: &str, victim: &str, headshot| Kill { killer: killer.into(), victim: victim.into(), headshot, at_ms: None };
        let rounds = [round("1", [2, 3], 6, 3), round("1", [2, 4], 6, 3)];
        let got = outcome_of(&m, &rounds, Some(vec![vec![k("me", "x", true), k("x", "me", false)], vec![k("me", "x", false)]])).unwrap();
        assert_eq!((got.won, got.lost, got.unfinished, got.kills, got.ended_ms, got.ops.len()), (4, 2, false, Some([2, 1, 1]), 2000, 2));
        assert!(outcome_of(&m, &rounds[..1], None).unwrap().unfinished, "3–2 isn't over");
        assert_eq!(outcome_of(&m, &rounds, None).unwrap().kills, None);
        assert_eq!(outcome_of(&m, &rounds, Some(vec![vec![], vec![]])).unwrap().kills, None, "no kills read at all");
    }

    /// This PC's replays, into OUT: OUT=folder cargo test --lib siege_replay::tests::live_outcomes -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_outcomes() {
        let dir = PathBuf::from(std::env::var("OUT").unwrap());
        let from = std::time::Instant::now();
        keep_outcomes(&dir, &saved(&replay_dirs()), i64::MAX / 2, || from.elapsed().as_secs() > 60);
        let all = crate::streamers::kept::<Outcome>(&dir.join("siege_matches.json")).unwrap();
        println!("{} matches in {:?}, {} bytes", all.len(), from.elapsed(), fs::metadata(dir.join("siege_matches.json")).unwrap().len());
        for o in all {
            println!("{}-{}{} {:?} {:?} map {}", o.won, o.lost, if o.unfinished { " unfinished" } else { "" }, o.kills, o.ops, o.map);
        }
    }

    #[test]
    fn kd_reads_short() {
        use crate::discord_rpc::kd;
        assert_eq!([kd(3, 2), kd(4, 2), kd(5, 0), kd(0, 3), kd(2, 3)], ["K/D 1.5", "K/D 2.0", "K/D 5.0", "K/D 0.0", "K/D 0.7"]);
        assert_eq!([crate::discord_rpc::score(3, 2), crate::discord_rpc::score(2, 3), crate::discord_rpc::score(3, 3)], ["Winning 3–2", "Losing 2–3", "Tied 3–3"]);
    }

    #[test]
    fn a_match_shows_until_you_leave_it() {
        let dir = std::env::temp_dir().join(format!("hindsight-live-{}", std::process::id()));
        let m = dir.join("Match-1");
        fs::create_dir_all(&m).unwrap();
        let mut live = Live { dirs: Some(vec![dir.clone()]), ..Default::default() };
        assert_eq!(live.line(0), None, "nothing saved yet");
        fs::write(m.join("R01.rec"), header()).unwrap();
        let at = mtime_ms(&m.join("R01.rec")).unwrap();
        assert_eq!(live.line(at + 1000), None, "just written: not read yet");
        // No kills in it: the score alone.
        assert_eq!(live.line(at + 5000).as_deref(), Some("Winning 2–1"));
        assert_eq!(live.line(at + BEFORE_MS + 1), None);
        // The round that decides it: the result, for a while.
        let mut won = header();
        for (k, v) in [("roundspermatch", "2"), ("roundspermatchovertime", "0"), ("worldid", "407193663917")] {
            let mut pair = Vec::new();
            s(&mut pair, k);
            s(&mut pair, v);
            let before = won.windows(10).position(|w| w == b"teamscore0").unwrap() - 8;
            won.splice(before..before, pair);
        }
        fs::write(m.join("R02.rec"), won).unwrap();
        let at = mtime_ms(&m.join("R02.rec")).unwrap();
        assert_eq!(live.line(at + 5000).as_deref(), Some("Won 2–1"));
        assert_eq!(live.map.as_deref(), Some("Clubhouse"));
        assert_eq!(live.line(at + RESULT_MS).as_deref(), Some("Won 2–1"));
        assert_eq!(live.line(at + RESULT_MS + 1), None);
        // Hindsight started after that: not shown late.
        assert_eq!(Live { dirs: Some(vec![dir.clone()]), ..Default::default() }.line(at + RESULT_MS + 1), None);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Plays this PC's real matches again, a round at a time, and times each (ignored:
    /// needs Siege's replays here).
    #[test]
    #[ignore]
    fn live_line() {
        for m in saved(&replay_dirs()).iter().take(2) {
            let dir = std::env::temp_dir().join(format!("hindsight-replay-{}", std::process::id()));
            let to = dir.join(&m.name);
            fs::create_dir_all(&to).unwrap();
            let mut live = Live { dirs: Some(vec![dir.clone()]), ..Default::default() };
            for (p, _) in &m.rounds {
                let f = to.join(p.file_name().unwrap());
                fs::write(&f, fs::read(p).unwrap()).unwrap();
                let now = mtime_ms(&f).unwrap() + 5000;
                let t = std::time::Instant::now();
                let line = live.line(now);
                let first = t.elapsed();
                let t = std::time::Instant::now();
                assert_eq!(live.line(now), line);
                println!("{line:?} in {} ms, then {} us", first.as_millis(), t.elapsed().as_micros());
            }
            let _ = fs::remove_dir_all(&dir);
        }
    }

    fn s(out: &mut Vec<u8>, t: &str) {
        out.push(t.len() as u8);
        out.extend([0u8; 7]);
        out.extend(t.as_bytes());
    }

    /// A header laid out like Y11S4's: players, the match, then the other team.
    fn header() -> Vec<u8> {
        let mut b = b"dissect".to_vec();
        b.extend([5, 0, 0, 0, 0, 0, 0, 0, 9, 1, 0, 0, 0, 0, 0, 0, 0]);
        let player = |b: &mut Vec<u8>, id: &str, name: &str, team: &str, op: &str| {
            for (k, v) in [("playerid", id), ("profileid", "x"), ("playername", name), ("team", team), ("heroname", "1"), ("alliance", "4"), ("rolename", op)] {
                s(b, k);
                s(b, v);
            }
        };
        player(&mut b, "1", "EnemyOne", "0", "TUBARÃO");
        player(&mut b, "2", "enemy.two", "0", "IQ");
        for (k, v) in [("version", "Y11S4"), ("recordingplayerid", "3"), ("roundnumber", "2"), ("starttime", "1796198280391")] {
            s(&mut b, k);
            s(&mut b, v);
        }
        player(&mut b, "3", "Me_Here", "1", "BLITZ");
        player(&mut b, "4", "Mate", "1", "ASH");
        for (k, v) in [("teamscore0", "1"), ("teamscore1", "2"), ("after", "not read")] {
            s(&mut b, k);
            s(&mut b, v);
        }
        b
    }

    #[test]
    fn reads_a_rounds_players() {
        let r = parse_header(&header()).expect("a header");
        assert_eq!(r.start_ms, Some(1_796_198_280_391));
        assert_eq!(r.recorder, "3");
        let who: Vec<(&str, &str, &str)> = r.players.iter().map(|p| (p.name.as_str(), p.team.as_str(), p.operator.as_str())).collect();
        assert_eq!(who, [("EnemyOne", "0", "Tubarão"), ("enemy.two", "0", "IQ"), ("Me_Here", "1", "Blitz"), ("Mate", "1", "Ash")]);
    }

    #[test]
    fn anything_else_is_not_a_replay() {
        assert!(parse_header(b"").is_none());
        assert!(parse_header(b"not a replay at all").is_none());
        let mut cut = header();
        cut.truncate(60);
        assert!(parse_header(&cut).is_none(), "cut off before any player");
        let mut bad = header();
        let at = bad.len() - 30;
        bad[at] = 7;
        // A broken string after the players: still the players read so far.
        assert!(parse_header(&bad).is_some_and(|r| r.players.len() == 4));
    }

    #[test]
    fn a_clip_finds_its_match_and_round() {
        let t0 = 1_800_000_000_000i64;
        let m = |name: &str, at: &[i64]| Saved { name: name.into(), rounds: at.iter().enumerate().map(|(i, t)| (PathBuf::from(format!("{name}-R0{}.rec", i + 1)), *t)).collect() };
        let list = vec![m("late", &[t0 + 3_600_000, t0 + 3_900_000]), m("early", &[t0, t0 + 240_000, t0 + 480_000])];
        // During round 2 of the early match.
        let (s, f) = round_for(&list, t0 + 100_000, t0 + 200_000).unwrap();
        assert_eq!((s.name.as_str(), f.to_string_lossy().as_ref()), ("early", "early-R02.rec"));
        // Saved on the end screen: the last round.
        assert_eq!(round_for(&list, t0 + 490_000, t0 + 520_000).map(|(_, f)| f.to_string_lossy().into_owned()), Some("early-R03.rec".into()));
        // During the first round, before any file was written.
        assert_eq!(round_for(&list, t0 - 200_000, t0 - 100_000).map(|(s, _)| s.name.as_str()), Some("early"));
        // Between matches, long after: none.
        assert!(round_for(&list, t0 + 1_800_000, t0 + 1_900_000).is_none());
    }

    #[test]
    fn a_kill_gets_the_rounds_time() {
        let tick = |s: u32| [&CLOCK[..], &s.to_le_bytes()].concat();
        let mut d = Vec::new();
        // Preparation 45 → 43, then the action phase from 180: the jump isn't time passing.
        for s in [45, 44, 43, 180, 179, 178] {
            d.extend(tick(s));
        }
        d.extend(KILL_EVENT);
        d.extend([0u8; 39]);
        d.extend(KILL_MARK);
        d.extend([1, b'A']);
        d.extend([0u8; 15]);
        d.extend([1, b'B']);
        d.extend([0u8; 60]);
        let k = kills_in(&d);
        assert_eq!((k.len(), k[0].killer.as_str(), k[0].victim.as_str(), k[0].at_ms), (1, "A", "B", Some(CLOCK_START_MS + 4000)));
        // No clock in it (a changed format): the kill still counts, without a time.
        assert_eq!(kills_in(&d[6 * 9..])[0].at_ms, None);
    }

    #[test]
    fn your_kills_in_a_round() {
        let r = parse_header(&header()).unwrap();
        let k = |killer: &str, victim: &str, at_ms| Kill { killer: killer.into(), victim: victim.into(), headshot: false, at_ms };
        let m = your_moment(&r, &[k("Me_Here", "EnemyOne", Some(60_000)), k("Mate", "x", Some(61_000)), k("Me_Here", "Mate", Some(62_000)), k("Me_Here", "enemy.two", Some(70_000))]).unwrap();
        let t = r.start_ms.unwrap();
        assert_eq!((m.kills.as_slice(), m.last, m.streak, m.ace), (&[t + 60_000, t + 70_000][..], t + 70_000, 2, false), "a teammate isn't a kill");
        assert_eq!(crate::cs2_live::title(&m), "2 kills · Blitz");
        assert_eq!(your_moment(&r, &[k("EnemyOne", "Me_Here", Some(1))]), None);
        assert_eq!(your_moment(&r, &[k("Me_Here", "EnemyOne", None)]), None, "no time, no clip");
    }

    /// Follows this PC's newest real match as if it were being played (ignored: needs Siege's
    /// replays here). Prints no names.
    #[test]
    #[ignore]
    fn live_follow() {
        let dirs = replay_dirs();
        let mut found = 0;
        for m in newest(&dirs, 6) {
            for (p, written) in &m.rounds {
                // One round alone in a folder of its own, looked at as it's written.
                let at = std::env::temp_dir().join(format!("hindsight-siege-follow-{}", std::process::id()));
                let copy = at.join("Match-1").join("Match-1-R01.rec");
                fs::create_dir_all(copy.parent().unwrap()).unwrap();
                fs::copy(p, &copy).unwrap();
                let now = mtime_ms(&copy).unwrap();
                let mut f = Follower { dirs: vec![at.clone()], last: None, over: false };
                assert!(f.look(now + 1000).is_none(), "may still be being written");
                let t = std::time::Instant::now();
                if let Some(got) = f.look(now + 4000) {
                    found += 1;
                    let ages: Vec<i64> = got.kills.iter().map(|k| (written + 4000 - k) / 1000).collect();
                    println!("{} | {ages:?} s ago, over {}, read in {} ms", crate::cs2_live::title(&got), f.over, t.elapsed().as_millis());
                    assert!(ages.iter().all(|a| (0..600).contains(a)));
                }
                assert!(f.look(now + 6000).is_none(), "once each");
                let _ = fs::remove_dir_all(&at);
            }
        }
        assert!(found > 0);
    }

    #[test]
    fn as_a_match_with_you_in_it() {
        let r = parse_header(&header()).unwrap();
        let saved = Saved { name: "Match-1".into(), rounds: vec![(PathBuf::from("a"), 1_796_198_400_000)] };
        let (m, me) = as_match(&saved, &r);
        assert_eq!(me, crate::streamers::key_of("Me_Here", ""));
        assert_eq!(m.started_ms, 1_796_198_280_391);
        assert_eq!(m.players.iter().filter(|p| p.team == "1").count(), 2);
        assert_eq!(m.id, "siege:Match-1");
    }

    /// Reads every round of this PC's newest real match, kills too (ignored: needs Siege's
    /// replays here). Prints counts only, no names.
    #[test]
    #[ignore]
    fn live_kills() {
        let all = saved(&replay_dirs());
        let m = all.first().expect("a saved match");
        let mut total = 0;
        for (p, _) in &m.rounds {
            let h = read_header(p).expect("its header");
            let t = std::time::Instant::now();
            let k = kills_in(&round_data(p).expect("its data"));
            let names: Vec<&str> = h.players.iter().map(|p| p.name.as_str()).collect();
            assert!(k.iter().all(|x| names.contains(&x.victim.as_str()) && (x.killer.is_empty() || names.contains(&x.killer.as_str()))), "a kill names someone not in the round");
            let dead = |team: &str| k.iter().filter(|x| h.players.iter().any(|p| p.name == x.victim && p.team == team)).count();
            assert!(dead("0") <= 5 && dead("1") <= 5);
            println!("round {}: {} kills ({} headshots), deaths {}+{}, score {:?} -> {:?}, ot {}, read in {} ms", p.file_stem().map(|s| s.to_string_lossy().rsplit('-').next().unwrap_or_default().to_string()).unwrap_or_default(), k.len(), k.iter().filter(|x| x.headshot).count(), dead("0"), dead("1"), h.before, h.after, h.overtime, t.elapsed().as_millis());
            total += k.len();
        }
        assert!(total > 0, "no kills read at all");
    }

    /// Reads this PC's newest real replay (ignored: needs Siege's replays here).
    #[test]
    #[ignore]
    fn live() {
        let all = saved(&replay_dirs());
        let m = all.first().expect("a saved match");
        let r = read_header(&m.rounds.last().unwrap().0).expect("its header");
        assert_eq!(r.players.len(), 10);
        assert!(r.players.iter().any(|p| p.id == r.recorder));
        assert!(r.start_ms.is_some());
    }
}
