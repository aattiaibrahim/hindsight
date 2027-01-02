//! A Deadlock clip's match, from deadlock-api.com (unofficial, run by fans, not by Valve): off
//! until turned on in Settings, as finding your matches sends it your Steam ID. Nothing is
//! asked while a game runs. What it said is kept in deadlock.json.
//!
//! Kills aren't placed in the clip: the site's start time is when the lobby is made, and how
//! long everyone then took to load isn't in it, so their times would be wrong by that much.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::streamers::{Found, LobbyPlayer};

const API: &str = "https://api.deadlock-api.com/v1";
/// Your match list is asked for at most this often.
const AGAIN_MS: i64 = 2 * 60_000;
/// Loading in makes a match end later than its start and length say.
const LOADING_MS: i64 = 3 * 60_000;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Cache {
    /// The Steam account these matches are for; another one starts over.
    account: u32,
    fetched_ms: i64,
    history: Vec<Played>,
    /// Hero id → name
    heroes: BTreeMap<u64, String>,
    games: Vec<Game>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Played {
    id: u64,
    start_ms: i64,
    length_ms: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Game {
    id: u64,
    won: Option<bool>,
    length_s: u32,
    players: Vec<Seat>,
    /// Your team's souls beyond the enemy's, as (seconds into the match, souls)
    lead: Vec<(u32, i64)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Seat {
    slot: u32,
    hero: String,
    ally: bool,
    me: bool,
    kda: [u32; 3],
    souls: u32,
    level: Option<u32>,
    denies: Option<u32>,
}

/// The Steam account signed in on this PC (its 32-bit id). None: Steam is closed.
fn account() -> Option<u32> {
    #[cfg(windows)]
    return crate::diag::setting(true, r"Software\Valve\Steam\ActiveProcess", "ActiveUser")?.parse().ok().filter(|id| *id != 0);
    #[cfg(not(windows))]
    None
}

/// Errors never name the address: it has your Steam ID in it.
fn get(path: &str) -> Result<Value, String> {
    let r = crate::streamers::http_client()?.get(format!("{API}{path}")).send().map_err(|_| "Couldn't reach the Deadlock stats site.".to_string())?;
    match r.status().as_u16() {
        200 => r.json().map_err(|_| "The Deadlock stats site's answer couldn't be read.".to_string()),
        404 => Err("The Deadlock stats site doesn't have this match's details yet.".into()),
        429 => Err("The Deadlock stats site is busy. Try again in a few minutes.".into()),
        n => Err(format!("The Deadlock stats site isn't working right now ({n}).")),
    }
}

fn parse_history(v: &Value) -> Vec<Played> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some(Played { id: m["match_id"].as_u64()?, start_ms: m["start_time"].as_i64()? * 1000, length_ms: m["match_duration_s"].as_i64()? * 1000 }))
        .collect()
}

fn parse_heroes(v: &Value) -> BTreeMap<u64, String> {
    v.as_array().into_iter().flatten().filter_map(|h| Some((h["id"].as_u64()?, h["name"].as_str()?.to_string()))).collect()
}

fn parse_game(v: &Value, account: u32, heroes: &BTreeMap<u64, String>) -> Option<Game> {
    let m = v.get("match_info").unwrap_or(v);
    let players = m["players"].as_array().filter(|p| !p.is_empty())?;
    let num = |v: &Value| v.as_u64().map(|n| n as u32);
    let my_team = players.iter().find(|p| p["account_id"].as_u64() == Some(account as u64)).and_then(|p| p["team"].as_u64());
    let mut seats: Vec<Seat> = players
        .iter()
        .map(|p| Seat {
            slot: num(&p["player_slot"]).unwrap_or(0),
            hero: p["hero_id"].as_u64().and_then(|h| heroes.get(&h).cloned()).unwrap_or_else(|| "Unknown hero".into()),
            ally: my_team.is_some() && p["team"].as_u64() == my_team,
            me: p["account_id"].as_u64() == Some(account as u64),
            kda: ["kills", "deaths", "assists"].map(|k| num(&p[k]).unwrap_or(0)),
            souls: num(&p["net_worth"]).unwrap_or(0),
            level: num(&p["level"]),
            denies: num(&p["denies"]),
        })
        .collect();
    seats.sort_by_key(|s| (!s.ally, !s.me, std::cmp::Reverse(s.souls)));
    // Everyone's souls are noted at the same moments (every few minutes, then at the end);
    // someone who left keeps their last count.
    let stats = |p: &Value| -> Vec<(u32, i64)> { p["stats"].as_array().into_iter().flatten().filter_map(|s| Some((num(&s["time_stamp_s"])?, s["net_worth"].as_i64()?))).collect() };
    let all: Vec<(bool, Vec<(u32, i64)>)> = players.iter().map(|p| (p["team"].as_u64() == my_team, stats(p))).collect();
    let mut times: Vec<u32> = all.iter().flat_map(|(_, s)| s.iter().map(|x| x.0)).collect();
    times.sort_unstable();
    times.dedup();
    let mut lead = Vec::new();
    if my_team.is_some() && !times.is_empty() {
        lead.push((0, 0));
        lead.extend(times.iter().map(|t| {
            let at = |s: &[(u32, i64)]| s.iter().filter(|x| x.0 <= *t).max_by_key(|x| x.0).map_or(0, |x| x.1);
            (*t, all.iter().map(|(ours, s)| if *ours { at(s) } else { -at(s) }).sum())
        }));
    }
    let won = (m["match_outcome"].as_u64() == Some(0)).then(|| m["winning_team"].as_u64().zip(my_team).map(|(w, t)| w == t)).flatten();
    Some(Game { id: m["match_id"].as_u64()?, won, length_s: num(&m["duration_s"])?, players: seats, lead })
}

/// The match a clip is from: the last to start before the clip ended, if it wasn't over yet.
fn played(history: &[Played], start_ms: i64, end_ms: i64) -> Option<&Played> {
    history.iter().filter(|p| p.start_ms <= end_ms).max_by_key(|p| p.start_ms).filter(|p| start_ms <= p.start_ms + p.length_ms + LOADING_MS)
}

fn as_found(g: &Game) -> Found {
    Found {
        match_id: format!("deadlock:{}", g.id),
        won: g.won,
        length_s: Some(g.length_s),
        gold: g.lead.iter().map(|(t, n)| (*t as f64, *n)).collect(),
        began: Some(0.0),
        lobby: g
            .players
            .iter()
            .map(|p| LobbyPlayer {
                player: format!("deadlock:{}", p.slot),
                name: p.hero.clone(),
                agent: p.hero.clone(),
                ally: p.ally,
                me: p.me,
                kda: Some(p.kda),
                souls: Some(p.souls),
                level: p.level,
                denies: p.denies,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

/// The match of a clip that ran from `start_ms` to `end_ms`: from what's kept, then (with
/// `network`, and no game running) the site. None: no match it knows of covers the clip.
pub fn for_clip(dir: &Path, start_ms: i64, end_ms: i64, network: bool) -> Result<Option<Found>, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = dir.join("deadlock.json");
    let mut c: Cache = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if let Some(id) = account()
        && id != c.account
    {
        c = Cache { account: id, heroes: c.heroes, ..Default::default() };
    }
    let online = network && crate::streamers::waiting_for().is_none();
    if online && c.account == 0 {
        return Err("Open Steam, so Hindsight knows which Deadlock account is yours.".into());
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    // A list from before the clip's match was over may not have it, or only the one before.
    let old = c.fetched_ms < end_ms + 60 * 60_000 || played(&c.history, start_ms, end_ms).is_none();
    if online && old && now - c.fetched_ms > AGAIN_MS {
        c.history = parse_history(&get(&format!("/players/{}/match-history", c.account))?);
        c.fetched_ms = now;
        save(&file, &c);
    }
    let Some(p) = played(&c.history, start_ms, end_ms).cloned() else { return Ok(None) };
    if let Some(g) = c.games.iter().find(|g| g.id == p.id) {
        return Ok(Some(as_found(g)));
    }
    if !online {
        return Ok(None);
    }
    let v = get(&format!("/matches/{}/metadata", p.id))?;
    let ids = v.get("match_info").unwrap_or(&v)["players"].as_array().into_iter().flatten().filter_map(|p| p["hero_id"].as_u64()).collect::<Vec<_>>();
    if ids.iter().any(|h| !c.heroes.contains_key(h)) {
        c.heroes = parse_heroes(&get("/assets/heroes")?);
    }
    let g = parse_game(&v, c.account, &c.heroes).ok_or("The Deadlock stats site's answer couldn't be read.")?;
    let f = as_found(&g);
    c.games.push(g);
    save(&file, &c);
    Ok(Some(f))
}

fn save(file: &Path, c: &Cache) {
    let tmp = file.with_extension("json.part");
    if serde_json::to_vec(c).ok().is_some_and(|b| std::fs::write(&tmp, b).is_ok()) {
        let _ = std::fs::rename(&tmp, file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_clip_finds_its_match() {
        let h = parse_history(&json!([
            { "match_id": 2, "start_time": 5000, "match_duration_s": 1000 },
            { "match_id": 1, "start_time": 1000, "match_duration_s": 2000 },
            { "match_id": 3 }
        ]));
        assert_eq!(h.len(), 2, "one without times is left out");
        let at = |a: i64, b: i64| played(&h, a * 1000, b * 1000).map(|p| p.id);
        assert_eq!(at(1500, 1530), Some(1));
        assert_eq!(at(3100, 3130), Some(1), "loading in made it end later");
        assert_eq!(at(3400, 3430), None, "between matches");
        assert_eq!(at(4990, 5020), Some(2), "saved as the next one starts");
        assert_eq!(at(500, 530), None);
    }

    #[test]
    fn reads_a_match_from_your_side() {
        let p = |slot: u32, id: u32, team: u32, souls: [i64; 2]| {
            json!({ "player_slot": slot, "account_id": id, "team": team, "hero_id": slot, "kills": slot, "deaths": 1, "assists": 2,
                "net_worth": souls[1], "level": 20, "denies": 3, "stats": [{ "time_stamp_s": 180, "net_worth": souls[0] }, { "time_stamp_s": 360, "net_worth": souls[1] }] })
        };
        let mut v = json!({ "match_info": { "match_id": 9, "duration_s": 360, "match_outcome": 0, "winning_team": 1,
            "players": [p(1, 11, 0, [100, 900]), p(2, 22, 1, [300, 500]), p(3, 33, 1, [200, 800])] } });
        let heroes = BTreeMap::from([(1, "Haze".to_string()), (2, "Wraith".to_string())]);
        let g = parse_game(&v, 22, &heroes).unwrap();
        assert_eq!((g.won, g.length_s), (Some(true), 360));
        assert_eq!(g.lead, [(0, 0), (180, 400), (360, 400)]);
        assert_eq!(g.players.iter().map(|p| (p.hero.as_str(), p.ally, p.me)).collect::<Vec<_>>(), [("Wraith", true, true), ("Unknown hero", true, false), ("Haze", false, false)]);
        let f = as_found(&g);
        assert_eq!((f.lobby[0].kda, f.lobby[0].souls, f.moments.len()), (Some([2, 1, 2]), Some(500), 0));
        // From the other side it's the other way round.
        let g = parse_game(&v, 11, &heroes).unwrap();
        assert_eq!((g.won, g.lead[1]), (Some(false), (180, -400)));
        // An outcome that isn't a win for either team says nothing.
        v["match_info"]["match_outcome"] = json!(1);
        assert_eq!(parse_game(&v, 22, &heroes).unwrap().won, None);
        assert!(parse_game(&json!({}), 22, &heroes).is_none());
    }

    /// Your own clip of October 12 (its match number is on screen: 115279674).
    /// cargo test --lib deadlock::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        let dir = std::env::temp_dir().join(format!("hindsight-deadlock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let end = 1_791_795_951_000; // 2026-10-12 02:05:51 -0700
        let f = for_clip(&dir, end - 32_000, end, true).unwrap().expect("its match");
        assert_eq!(f.match_id, "deadlock:115279674");
        assert_eq!((f.lobby.len(), f.lobby[0].agent.as_str(), f.lobby[0].me), (12, "Wraith", true));
        println!("won {:?}, {:?} s, lead {:?}", f.won, f.length_s, f.gold);
        assert!(for_clip(&dir, end - 32_000, end, false).unwrap().is_some(), "kept, without the network");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
