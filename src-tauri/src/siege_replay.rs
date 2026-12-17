//! Who was in a Rainbow Six Siege match, from the match replays Siege saves on this PC
//! (Options → Gameplay → Match Replay). No account, key or network: each round's
//! replay file (`MatchReplay\Match-<date>\Match-<date>-R01.rec`) starts with a plain
//! header listing the ten players (name, team, operator), when the round started and
//! who recorded it. Only that header is read; the rest of the file (compressed) isn't.
//!
//! The header's layout follows r6-dissect (MIT, github.com/redraskal/r6-dissect):
//! "dissect", a version block that ends at the second run of seven zero bytes, then
//! key/value strings, each a length byte, seven zero bytes and the text, until
//! "teamscore1". Checked against replays from Y11S4.

use crate::streamers::{Match, Player};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The most of a replay read for its header (a header is about 4 KB).
const HEADER_MAX: usize = 64 * 1024;
/// A clip made before a match's first round file was written (that round, its
/// operator pick and the loading before it) or after its last (the end screen).
const BEFORE_MS: i64 = 8 * 60 * 1000;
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
            "starttime" => round.start_ms = v.parse().ok(),
            "teamscore1" => break,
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
        for (f, _) in folders.into_iter().take(MATCHES_MAX) {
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
        Match { id: format!("siege:{}", saved.name), map: String::new(), started_ms, length_ms: (last - started_ms).max(1), players, kills: Vec::new(), teams: Vec::new(), me: String::new(), region: String::new() },
        me,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn as_a_match_with_you_in_it() {
        let r = parse_header(&header()).unwrap();
        let saved = Saved { name: "Match-1".into(), rounds: vec![(PathBuf::from("a"), 1_796_198_400_000)] };
        let (m, me) = as_match(&saved, &r);
        assert_eq!(me, crate::streamers::key_of("Me_Here", ""));
        assert_eq!(m.started_ms, 1_796_198_280_391);
        assert_eq!(m.players.iter().filter(|p| p.team == "1").count(), 2);
        assert_eq!(m.id, "siege:Match-1");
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
