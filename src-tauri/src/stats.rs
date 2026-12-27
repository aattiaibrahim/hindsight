//! Your Siege, League, CS2 and TFT matches for the Stats page, from what's kept on this PC (no network).
//! Valorant's are streamers::stats.

use crate::{league_live, siege_replay, streamers};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A League game shorter than this was a remake.
const REMAKE_MS: i64 = 5 * 60_000;
const LEAGUE_FILE: &str = "league_stats.json";
pub const CS2_FILE: &str = "cs2_matches.json";
pub const TFT_FILE: &str = "tft_matches.json";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Row {
    pub id: String,
    pub started_ms: i64,
    pub ended_ms: i64,
    pub map: String,
    pub mode: String,
    /// The operator you played most, or your champion
    pub agent: String,
    /// Every operator you played, or your final TFT board
    pub agents: Vec<String>,
    /// Kills, deaths, and assists (League). Empty: not known.
    pub kda: Vec<u32>,
    /// Siege: the share of your kills that were headshots
    pub hs: Option<u32>,
    pub cs: Option<u32>,
    /// TFT: where you finished, 1 to 8
    pub place: Option<u32>,
    /// Rounds; for League, and a top 4 in TFT, 1–0 or 0–1. None: not known who won.
    pub won: Option<u32>,
    pub lost: Option<u32>,
    pub unfinished: bool,
}

pub fn siege(dir: &Path) -> Vec<Row> {
    let all: Vec<siege_replay::Outcome> = streamers::kept(&dir.join("siege_matches.json")).unwrap_or_default();
    let mut rows: Vec<Row> = all.into_iter().map(siege_row).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.started_ms));
    rows
}

fn siege_row(o: siege_replay::Outcome) -> Row {
    let mut agents: Vec<(String, usize)> = Vec::new();
    for op in o.ops.into_iter().filter(|op| !op.is_empty()) {
        match agents.iter_mut().find(|(a, _)| *a == op) {
            Some((_, n)) => *n += 1,
            None => agents.push((op, 1)),
        }
    }
    agents.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let agents: Vec<String> = agents.into_iter().map(|(a, _)| a).collect();
    Row {
        id: o.id,
        started_ms: o.started_ms,
        ended_ms: o.ended_ms,
        map: siege_replay::map_name(&o.map).into(),
        agent: agents.first().cloned().unwrap_or_default(),
        agents,
        hs: o.kills.filter(|k| k[0] > 0).map(|k| (100.0 * k[2] as f64 / k[0] as f64).round() as u32),
        kda: o.kills.map(|k| vec![k[0], k[1]]).unwrap_or_default(),
        won: Some(o.won),
        lost: Some(o.lost),
        unfinished: o.unfinished,
        ..Default::default()
    }
}

pub fn league(dir: &Path) -> Vec<Row> {
    let mut rows: Vec<Row> = streamers::kept(&dir.join(LEAGUE_FILE)).unwrap_or_default();
    rows.extend(league_live::saved(dir).into_iter().filter_map(league_row));
    rows.sort_by_key(|r| std::cmp::Reverse(r.started_ms));
    rows
}

/// CS2's and TFT's: they're only ever told once, so each is kept as it ends.
pub fn ended(dir: &Path, file: &str) -> Vec<Row> {
    let mut rows: Vec<Row> = streamers::kept(&dir.join(file)).unwrap_or_default();
    rows.sort_by_key(|r| std::cmp::Reverse(r.started_ms));
    rows
}

/// Keep a match that ended, or what's now known of it.
pub fn keep(dir: &Path, file: &str, row: Row) {
    let file = dir.join(file);
    let Some(mut rows) = streamers::kept::<Row>(&file) else { return };
    // Watching your own CS2 match again (a demo) tells it again, with the same numbers.
    let again = |r: &Row| r.id != row.id && !row.kda.is_empty() && (&r.map, r.won, r.lost, &r.kda) == (&row.map, row.won, row.lost, &row.kda);
    if rows.contains(&row) || rows.iter().any(again) {
        return;
    }
    rows.retain(|r| r.id != row.id);
    rows.push(row);
    streamers::save(&file, &rows);
}

/// Keep your numbers from games league_live is about to forget.
pub fn keep_league(dir: &Path, old: Vec<league_live::Saved>) {
    let file = dir.join(LEAGUE_FILE);
    if let Some(mut rows) = streamers::kept::<Row>(&file) {
        rows.extend(old.into_iter().filter_map(league_row));
        streamers::save(&file, &rows);
    }
}

/// None: a remake, or a game you only watched.
fn league_row(g: league_live::Saved) -> Option<Row> {
    let me = g.m.players.iter().find(|p| streamers::key_of(&p.name, &p.tag) == g.me).filter(|_| g.m.length_ms >= REMAKE_MS)?;
    Some(Row {
        started_ms: g.m.started_ms,
        ended_ms: g.m.started_ms + g.m.length_ms,
        agent: me.agent.clone(),
        agents: vec![me.agent.clone()],
        kda: me.kda?.to_vec(),
        cs: me.cs,
        won: g.won.map(u32::from),
        lost: g.won.map(|w| u32::from(!w)),
        id: g.m.id,
        map: g.m.map,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_siege_match_keeps_its_main_operator_and_share_of_headshots() {
        let o = siege_replay::Outcome {
            id: "M".into(), started_ms: 1, ended_ms: 2, map: "441825219764".into(), won: 4, lost: 2, unfinished: false,
            kills: Some([3, 2, 1]), ops: ["Ash", "Jäger", "", "Jäger"].map(String::from).to_vec(),
        };
        let r = siege_row(o.clone());
        assert_eq!((r.map.as_str(), r.agent.as_str(), r.agents.len(), r.hs, r.kda), ("Outback", "Jäger", 2, Some(33), vec![3, 2]));
        let none = siege_row(siege_replay::Outcome { kills: None, map: "1".into(), ..o });
        assert_eq!((none.map.as_str(), none.hs, none.kda), ("", None, vec![]), "nothing made up");
    }

    #[test]
    fn a_league_game_needs_you_and_a_real_length() {
        let p = streamers::Player { name: "Me".into(), tag: "EUW".into(), agent: "Jinx".into(), kda: Some([5, 1, 7]), cs: Some(200), ..Default::default() };
        let g = |me: &str, length_ms: i64, won: Option<bool>| league_live::Saved {
            m: streamers::Match { id: "g".into(), length_ms, players: vec![p.clone()], ..Default::default() },
            me: me.into(),
            won,
        };
        let me = streamers::key_of("Me", "EUW");
        let r = league_row(g(&me, 1_800_000, None)).unwrap();
        assert_eq!((r.won, r.lost, r.kda, r.cs), (None, None, vec![5, 1, 7], Some(200)), "who won isn't guessed");
        assert_eq!(league_row(g(&me, 1_800_000, Some(false))).map(|r| (r.won, r.lost)), Some((Some(0), Some(1))));
        assert_eq!(league_row(g(&me, 120_000, None)), None, "a remake");
        assert_eq!(league_row(g("", 1_800_000, None)), None, "only watched");

        let dir = std::env::temp_dir().join(format!("hindsight-stats-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        keep_league(&dir, vec![g(&me, 1_800_000, Some(true))]);
        keep_league(&dir, vec![g(&me, 1_900_000, None)]);
        assert_eq!(league(&dir).iter().map(|r| (r.agent.as_str(), r.won)).collect::<Vec<_>>(), [("Jinx", Some(1)), ("Jinx", None)], "kept once forgotten");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_ended_match_is_kept_once() {
        let dir = std::env::temp_dir().join(format!("hindsight-ended-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = Row { id: "1".into(), started_ms: 1, map: "Mirage".into(), kda: vec![20, 11, 4], won: Some(12), lost: Some(8), ..Default::default() };
        let last = Row { won: Some(13), ..r.clone() };
        keep(&dir, CS2_FILE, r);
        keep(&dir, CS2_FILE, last.clone());
        keep(&dir, CS2_FILE, Row { id: "2".into(), started_ms: 2, ..last.clone() });
        assert_eq!(ended(&dir, CS2_FILE), [last], "the last word on it, and not its demo");
        for id in ["a", "b"] {
            keep(&dir, TFT_FILE, Row { id: id.into(), place: Some(1), won: Some(1), lost: Some(0), ..Default::default() });
        }
        assert_eq!(ended(&dir, TFT_FILE).len(), 2, "two wins alike are two matches");
        std::fs::write(dir.join(TFT_FILE), "half").unwrap();
        keep(&dir, TFT_FILE, Row::default());
        assert_eq!(std::fs::read_to_string(dir.join(TFT_FILE)).unwrap(), "half", "never written over when it can't be read");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// This PC's: cargo test --lib stats::tests::live_stats -- --ignored --nocapture --exact
    #[test]
    #[ignore]
    fn live_stats() {
        let dir = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.rewind.app");
        for (game, rows) in [("siege", siege(&dir)), ("league", league(&dir))] {
            println!("{game}: {} matches, no map name: {}", rows.len(), rows.iter().filter(|r| r.map.is_empty()).count());
            for r in rows.iter().take(6) {
                println!("  {:?}-{:?} {} on {} {:?} hs {:?} cs {:?}", r.won, r.lost, r.agents.join(", "), r.map, r.kda, r.hs, r.cs);
            }
        }
    }
}
