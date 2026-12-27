//! Who was in a League of Legends game, from League's own live game data on this PC.
//!
//! While a game runs, League answers at https://127.0.0.1:2999/liveclientdata/allgamedata
//! with everyone in it (Riot ID, team, champion, kills / deaths / assists) and the game's
//! kills. Nothing else can see that list, and it's gone when the game ends, so Hindsight
//! asks every few seconds while League is running and keeps each game in
//! `league_games.json`. No account, key or internet: the address is this PC. Twitch is
//! checked later, like Valorant's (streamers.rs), never while a game is running.

use crate::streamers::{Kill, Match, Player, key_of};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const URL: &str = "https://127.0.0.1:2999/liveclientdata/";
/// How often to ask while League is running.
pub const EVERY: Duration = Duration::from_secs(10);
/// The most games kept whole; older ones keep only your own numbers (stats.rs).
const GAMES_MAX: usize = 500;
/// The same game seen again: its start this close to the last one's (game time stops
/// while a game is paused, so its start moves a little).
const SAME_START_MS: i64 = 5 * 60 * 1000;
const GOLD_EVERY_MS: i64 = 30_000;

static LOCK: Mutex<()> = Mutex::new(());

/// One game, and which of its players was you ("name#tag", lowercase).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Saved {
    #[serde(rename = "match")]
    pub m: Match,
    pub me: String,
    /// Whether you won, when League said so before it closed. None: not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub won: Option<bool>,
}

pub fn games_file(dir: &Path) -> PathBuf {
    dir.join("league_games.json")
}

pub fn saved(dir: &Path) -> Vec<Saved> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::read_to_string(games_file(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// A client for Riot's programs on this PC only (League's game, the Riot app): its certificate is Riot's own, not one Windows
/// trusts, so it isn't checked. Short timeouts: it's this PC.
pub fn client() -> Result<reqwest::blocking::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::blocking::Client::builder()
        .danger_accept_invalid_certs(true)
        .no_proxy()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| e.to_string())
}

/// League's live game data, or None when no game is running (only the client, or loading).
pub fn fetch(c: &reqwest::blocking::Client) -> Option<Value> {
    get(c, "allgamedata")
}

/// Only the match's events (kills, multikills, aces), for auto clips: far smaller.
pub fn events(c: &reqwest::blocking::Client) -> Option<Value> {
    get(c, "eventdata")
}

/// The game's own clock, in seconds.
pub fn clock(c: &reqwest::blocking::Client) -> Option<f64> {
    get(c, "gamestats")?["gameTime"].as_f64().filter(|t| t.is_finite() && *t >= 0.0)
}

fn get(c: &reqwest::blocking::Client, what: &str) -> Option<Value> {
    let r = c.get(format!("{URL}{what}")).send().ok()?;
    if !r.status().is_success() {
        return None;
    }
    r.json().ok()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

/// A player's Riot ID as (name, tag): the game name and tag line, else "Name#TAG", else
/// the old summoner name.
pub(crate) fn riot_id(p: &Value) -> (String, String) {
    let (name, tag) = (text(&p["riotIdGameName"]), text(&p["riotIdTagLine"]));
    if !name.is_empty() {
        return (name, tag);
    }
    let id = text(&p["riotId"]);
    if let Some((n, t)) = id.split_once('#')
        && !n.trim().is_empty()
    {
        return (n.trim().to_string(), t.trim().to_string());
    }
    if !id.is_empty() {
        return (id, String::new());
    }
    (text(&p["summonerName"]), String::new())
}

fn map_name(d: &Value) -> String {
    match text(&d["mapName"]).as_str() {
        "Map11" => "Summoner's Rift".into(),
        "Map12" => "Howling Abyss".into(),
        "Map21" => "Nexus Blitz".into(),
        "Map30" => "Arena".into(),
        _ => match text(&d["gameMode"]).as_str() {
            "CLASSIC" => "Summoner's Rift".into(),
            "ARAM" => "Howling Abyss".into(),
            "CHERRY" => "Arena".into(),
            _ => String::new(),
        },
    }
}

/// The game in League's live data, seen at `now_ms`, and who you are in it ("" when you
/// aren't playing, e.g. spectating). None: no players yet.
pub fn parse(body: &Value, now_ms: i64) -> Option<Saved> {
    let game_s = body["gameData"]["gameTime"].as_f64().filter(|t| t.is_finite() && *t >= 0.0)?;
    let started_ms = now_ms - (game_s * 1000.0) as i64;
    let mut players = Vec::new();
    // Every way a kill event may name a player → their key.
    let mut names: HashMap<String, String> = HashMap::new();
    for p in body["allPlayers"].as_array()? {
        let (name, tag) = riot_id(p);
        if name.is_empty() {
            continue;
        }
        let key = key_of(&name, &tag);
        for n in [name.clone(), format!("{name}#{tag}"), text(&p["summonerName"]), text(&p["riotId"])] {
            if !n.trim().is_empty() {
                names.entry(n.trim().to_lowercase()).or_insert_with(|| key.clone());
            }
        }
        let sc = &p["scores"];
        let kda = match (sc["kills"].as_u64(), sc["deaths"].as_u64(), sc["assists"].as_u64()) {
            (Some(k), Some(d), Some(a)) => Some([k as u32, d as u32, a as u32]),
            _ => None,
        };
        let cs = sc["creepScore"].as_u64().and_then(|v| u32::try_from(v).ok());
        let small = |v: &Value| v.as_u64().and_then(|v| u32::try_from(v).ok());
        let items: Vec<&Value> = p["items"].as_array().into_iter().flatten().collect();
        // What the items they hold cost in all: gold not yet spent can't be seen.
        let item_gold = p["items"].is_array().then(|| {
            items.iter().filter_map(|i| Some(small(&i["price"])?.saturating_mul(small(&i["count"]).unwrap_or(1)))).fold(0u32, u32::saturating_add)
        });
        players.push(Player {
            name,
            tag,
            team: text(&p["team"]),
            agent: text(&p["championName"]),
            kda,
            cs,
            level: small(&p["level"]),
            vision: sc["wardScore"].as_f64().filter(|v| v.is_finite() && *v >= 0.0).map(|v| v.round() as u32),
            items: items.iter().filter_map(|i| small(&i["itemID"])).filter(|i| *i > 0).collect(),
            item_gold,
            ..Default::default()
        });
    }
    if players.is_empty() {
        return None;
    }
    let kills = body["events"]["Events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["EventName"].as_str() == Some("ChampionKill"))
        .filter_map(|e| {
            let at = e["EventTime"].as_f64().filter(|t| t.is_finite() && *t >= 0.0)?;
            let killer = names.get(&text(&e["KillerName"]).to_lowercase())?.clone();
            let victim = names.get(&text(&e["VictimName"]).to_lowercase())?.clone();
            Some(Kill { at_ms: started_ms + (at * 1000.0) as i64, killer, victim, round: None })
        })
        .collect();
    let a = &body["activePlayer"];
    let (mut me_name, mut me_tag) = riot_id(a);
    if me_tag.is_empty()
        && let Some((n, t)) = me_name.clone().split_once('#')
    {
        (me_name, me_tag) = (n.to_string(), t.to_string());
    }
    let me = if me_name.is_empty() { String::new() } else { names.get(&me_name.to_lowercase()).cloned().unwrap_or_else(|| key_of(&me_name, &me_tag)) };
    let me = if players.iter().any(|p| key_of(&p.name, &p.tag) == me) { me } else { String::new() };
    let worth = |team: &str| -> Option<i64> { players.iter().filter(|p| p.team == team).map(|p| p.item_gold.map(i64::from)).sum() };
    let gold = match (worth("ORDER"), worth("CHAOS")) {
        (Some(a), Some(b)) => vec![((game_s * 1000.0) as i64, a - b)],
        _ => Vec::new(),
    };
    let m = Match {
        id: format!("league:{}", started_ms / 1000),
        map: map_name(&body["gameData"]),
        started_ms,
        length_ms: (game_s * 1000.0) as i64,
        players,
        kills,
        gold,
        ..Default::default()
    };
    let result = body["events"]["Events"].as_array().into_iter().flatten().find(|e| e["EventName"].as_str() == Some("GameEnd")).and_then(|e| e["Result"].as_str());
    let won = match result {
        Some("Win") => Some(true),
        Some("Lose") => Some(false),
        _ => None,
    };
    Some(Saved { m, me, won })
}

fn same_people(a: &Match, b: &Match) -> bool {
    let keys = |m: &Match| {
        let mut k: Vec<String> = m.players.iter().map(|p| key_of(&p.name, &p.tag)).collect();
        k.sort();
        k
    };
    keys(a) == keys(b)
}

/// Add what was just seen to `games`: the game it's part of is updated (keeping when it
/// was first seen to start), or it's a new game. True if anything changed.
pub fn merge(games: &mut Vec<Saved>, seen: Saved, now_ms: i64) -> bool {
    let at = games.iter().rposition(|g| (g.m.started_ms - seen.m.started_ms).abs() <= SAME_START_MS && same_people(&g.m, &seen.m));
    let next = match at {
        Some(i) => {
            let was = &games[i];
            let mut m = seen.m;
            m.id = was.m.id.clone();
            m.started_ms = was.m.started_ms;
            // On the wall clock (a pause stops the game's own clock).
            m.length_ms = (now_ms - m.started_ms).max(m.length_ms).max(was.m.length_ms);
            // The gold graph grows a point every half minute.
            let now = std::mem::replace(&mut m.gold, was.m.gold.clone());
            m.gold.extend(now.into_iter().filter(|(t, _)| was.m.gold.last().is_none_or(|(l, _)| t - l >= GOLD_EVERY_MS)));
            let me = if seen.me.is_empty() { was.me.clone() } else { seen.me };
            let next = Saved { m, me, won: seen.won.or(was.won) };
            if *was == next {
                return false;
            }
            games[i] = next;
            return true;
        }
        None => seen,
    };
    games.push(next);
    games.sort_by_key(|g| g.m.started_ms);
    true
}

/// Note League's live data (seen now) in `dir`'s games.
pub fn note(dir: &Path, body: &Value, now_ms: i64) -> Result<(), String> {
    let Some(seen) = parse(body, now_ms) else { return Ok(()) };
    let mut games = saved(dir);
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !merge(&mut games, seen, now_ms) {
        return Ok(());
    }
    if games.len() > GAMES_MAX {
        let old = games.drain(..games.len() - GAMES_MAX).collect();
        crate::stats::keep_league(dir, old);
    }
    let file = games_file(dir);
    let tmp = file.with_extension("part");
    std::fs::write(&tmp, serde_json::to_vec(&games).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

/// The game a clip (from `start_ms` to `end_ms`) was in: the one it overlaps most.
pub fn game_for(games: &[Saved], start_ms: i64, end_ms: i64) -> Option<&Saved> {
    let slack = crate::streamers::SLACK_MS;
    games
        .iter()
        .map(|g| (g, end_ms.min(g.m.started_ms + g.m.length_ms + slack) - start_ms.max(g.m.started_ms - slack)))
        .filter(|(_, o)| *o > 0)
        .max_by_key(|(_, o)| *o)
        .map(|(g, _)| g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(game_s: f64, kills: u64) -> Value {
        let p = |name: &str, tag: &str, team: &str, champ: &str, k: u64| {
            serde_json::json!({"riotId": format!("{name}#{tag}"), "riotIdGameName": name, "riotIdTagLine": tag, "summonerName": format!("{name}#{tag}"),
                "team": team, "championName": champ, "isBot": false, "level": 11,
                "items": [{"itemID": 1055, "price": 450, "count": 1}, {"itemID": 2003, "price": 50, "count": if team == "ORDER" { 3 } else { 1 }}], "scores": {"kills": k, "deaths": 1, "assists": 2, "wardScore": 14.6}})
        };
        serde_json::json!({
            "activePlayer": {"riotId": "Me Here#EUW", "riotIdGameName": "Me Here", "riotIdTagLine": "EUW", "summonerName": "Me Here#EUW"},
            "allPlayers": [p("Me Here", "EUW", "ORDER", "Jinx", kills), p("Thebausffs", "EUW", "ORDER", "Olaf", 3), p("Caedrel", "EUW", "CHAOS", "Ahri", 5), p("xX gank Xx", "EUW", "CHAOS", "Lee Sin", 4)],
            "events": {"Events": [
                {"EventID": 0, "EventName": "GameStart", "EventTime": 0.05},
                {"EventID": 9, "EventName": "ChampionKill", "EventTime": 600.5, "KillerName": "Me Here", "VictimName": "Caedrel", "Assisters": []},
                {"EventID": 10, "EventName": "ChampionKill", "EventTime": 700.0, "KillerName": "Turret_T2_C_05_A", "VictimName": "Thebausffs", "Assisters": []},
                {"EventID": 11, "EventName": "ChampionKill", "EventTime": 800.0, "KillerName": "Caedrel#EUW", "VictimName": "Me Here#EUW", "Assisters": []}
            ]},
            "gameData": {"gameMode": "CLASSIC", "gameTime": game_s, "mapName": "Map11", "mapNumber": 11}
        })
    }

    #[test]
    fn reads_a_game() {
        let now = 10_000_000_000;
        let g = parse(&sample(1000.0, 8), now).unwrap();
        assert_eq!(g.me, "me here#euw");
        assert_eq!(g.m.started_ms, now - 1_000_000);
        assert_eq!(g.m.map, "Summoner's Rift");
        assert_eq!(g.m.players.len(), 4);
        assert_eq!((g.m.players[2].name.as_str(), g.m.players[2].tag.as_str(), g.m.players[2].team.as_str(), g.m.players[2].agent.as_str()), ("Caedrel", "EUW", "CHAOS", "Ahri"));
        assert_eq!(g.m.players[0].kda, Some([8, 1, 2]));
        assert_eq!((g.m.players[0].level, g.m.players[0].vision, g.m.players[0].items.as_slice(), g.m.players[0].item_gold), (Some(11), Some(15), &[1055, 2003][..], Some(600)));
        assert_eq!(g.m.gold, [(1_000_000, 200)], "ORDER's two players hold 100 more each");
        // Kills by players only (a turret's isn't one), named either way.
        assert_eq!(
            g.m.kills,
            [
                Kill { at_ms: g.m.started_ms + 600_500, killer: "me here#euw".into(), victim: "caedrel#euw".into(), round: None },
                Kill { at_ms: g.m.started_ms + 800_000, killer: "caedrel#euw".into(), victim: "me here#euw".into(), round: None },
            ]
        );
        assert_eq!(crate::streamers::game_of(&g.m), "league");
        // Nothing usable: nothing, not a crash.
        assert!(parse(&Value::Null, now).is_none());
        assert!(parse(&serde_json::json!({"gameData": {"gameTime": 3.0}, "allPlayers": []}), now).is_none());
    }

    #[test]
    fn spectating_has_no_you() {
        let mut b = sample(100.0, 0);
        b["activePlayer"] = serde_json::json!({"error": "Spectator mode doesn't currently support this feature"});
        assert_eq!(parse(&b, 1_000_000).unwrap().me, "");
    }

    #[test]
    fn one_game_seen_many_times() {
        let t0 = 10_000_000_000;
        let mut games = Vec::new();
        assert!(merge(&mut games, parse(&sample(60.0, 0), t0).unwrap(), t0));
        // Ten seconds later, after a 3 s pause: the same game, updated, first start kept.
        let t1 = t0 + 10_000;
        assert!(merge(&mut games, parse(&sample(67.0, 1), t1).unwrap(), t1));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].m.started_ms, t0 - 60_000);
        assert_eq!(games[0].m.length_ms, 70_000, "the wall clock's length");
        assert_eq!(games[0].m.players[0].kda, Some([1, 1, 2]));
        assert_eq!(games[0].m.gold, [(60_000, 200)], "a point every half minute, not every look");
        // Nothing new: nothing to write.
        let again = games[0].clone();
        assert!(!merge(&mut games, again, t1));
        // The next game (later, other people): a second one.
        let mut next = sample(30.0, 0);
        next["allPlayers"][3]["riotIdGameName"] = "Someone Else".into();
        let t2 = t1 + 40 * 60_000;
        assert!(merge(&mut games, parse(&next, t2).unwrap(), t2));
        assert_eq!(games.len(), 2);
        // A clip in each finds its game; one between them finds neither.
        assert_eq!(game_for(&games, t0 - 30_000, t0), Some(&games[0]));
        assert_eq!(game_for(&games, t2 - 5_000, t2 + 20_000), Some(&games[1]));
        assert_eq!(game_for(&games, t1 + 15 * 60_000, t1 + 16 * 60_000), None);
    }

    #[test]
    fn kept_in_a_file() {
        let dir = std::env::temp_dir().join(format!("hindsight-league-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::remove_file(games_file(&dir));
        assert!(saved(&dir).is_empty());
        note(&dir, &sample(100.0, 2), 5_000_000).unwrap();
        note(&dir, &Value::Null, 5_010_000).unwrap();
        let got = saved(&dir);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].m.players[0].kda, Some([2, 1, 2]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
