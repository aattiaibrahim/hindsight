//! The mode, score and map of the Valorant match being played, for your Discord status.
//! The Riot app on this PC shares them with your friends list; this asks it for your own
//! entry (127.0.0.1 only, with the password it leaves in its lockfile). Not an official
//! API: if Riot changes it, there's no line. It has no kills or deaths.
//! It also says when you're in the menus, where looking a lobby up costs no FPS in a match.

use crate::discord_rpc::Playing;
use serde_json::Value;
use std::time::{Duration, Instant};

/// Asked at most this often (about 15 ms each).
const EVERY: Duration = Duration::from_secs(10);

/// The Riot app as it runs now: a client, its address, its password and your id.
struct Riot {
    client: reqwest::blocking::Client,
    url: String,
    password: String,
    me: String,
}

#[derive(Default)]
pub struct Live {
    riot: Option<Riot>,
    asked: Option<Instant>,
    line: Option<Playing>,
}

impl Live {
    /// Swiftplay, "Winning 3–2" (your score first) or "Agent select", Ascent.
    /// None: not in a match with rounds.
    pub fn line(&mut self) -> Option<Playing> {
        if self.asked.is_none_or(|t| t.elapsed() >= EVERY) {
            self.asked = Some(Instant::now());
            if self.riot.is_none() {
                self.riot = riot();
            }
            let all = self.riot.as_ref().and_then(|r| get(r, "chat/v4/presences"));
            if all.is_none() {
                // It restarted, with another port and password: found again next time.
                self.riot = None;
            }
            self.line = all.zip(self.riot.as_ref()).and_then(|(all, r)| standing(&yours(&all, &r.me)?));
        }
        self.line.clone()
    }
}

/// Is Valorant in its menus (not in agent select, a match or a replay)? No if it can't tell.
pub fn in_menus() -> bool {
    static LAST: std::sync::Mutex<Option<(Instant, bool)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, was)) = last.filter(|(t, _)| t.elapsed() < Duration::from_secs(3)) {
        return was;
    }
    let now = riot().and_then(|r| yours(&get(&r, "chat/v4/presences")?, &r.me)).is_some_and(|d| menus(&d));
    *last = Some((Instant::now(), now));
    now
}

fn menus(d: &Value) -> bool {
    d["matchPresenceData"]["sessionLoopState"] == "MENUS"
}

fn riot() -> Option<Riot> {
    let file = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Riot Games\Riot Client\Config\lockfile");
    // name:pid:port:password:protocol
    let text = std::fs::read_to_string(file).ok()?;
    let mut parts = text.split(':').skip(2);
    let port: u16 = parts.next()?.parse().ok()?;
    let mut r = Riot { client: crate::league_live::client().ok()?, url: format!("https://127.0.0.1:{port}/"), password: parts.next()?.into(), me: String::new() };
    r.me = get(&r, "chat/v1/session")?["puuid"].as_str().filter(|s| !s.is_empty())?.into();
    Some(r)
}

fn get(r: &Riot, what: &str) -> Option<Value> {
    r.client.get(format!("{}{what}", r.url)).basic_auth("riot", Some(&r.password)).send().ok()?.error_for_status().ok()?.json().ok()
}

/// What your own Valorant entry says.
fn yours(all: &Value, me: &str) -> Option<Value> {
    let mine = all["presences"].as_array()?.iter().find(|p| p["puuid"] == me && p["product"] == "valorant")?;
    serde_json::from_slice(&crate::streamers::base64_bytes(mine["private"].as_str()?)?).ok()
}

/// "/Game/Maps/Canyon/Canyon" → "Fracture". A map newer than this list: None.
fn map_name(path: &str) -> Option<&'static str> {
    Some(match path.rsplit('/').next()? {
        "Ascent" => "Ascent",
        "Bonsai" => "Split",
        "Canyon" => "Fracture",
        "Duality" => "Bind",
        "Foxtrot" => "Breeze",
        "Infinity" => "Abyss",
        "Jam" => "Lotus",
        "Juliett" => "Sunset",
        "Pitt" => "Pearl",
        "Plummet" => "Summit",
        "Port" => "Icebox",
        "Rook" => "Corrode",
        "Triad" => "Haven",
        _ => return None,
    })
}

fn standing(d: &Value) -> Option<Playing> {
    let (game, party) = (&d["matchPresenceData"], &d["partyPresenceData"]);
    // A custom can still carry the name of the last queue ("unrated").
    let custom = game["provisioningFlow"] == "CustomGame";
    // Only modes played in rounds: a Deathmatch score isn't one.
    let mode = match game["queueId"].as_str()? {
        _ if custom => "Custom",
        "unrated" => "Unrated",
        "competitive" => "Competitive",
        "swiftplay" => "Swiftplay",
        "spikerush" => "Spike Rush",
        "newmap" => "New Map",
        q if q.starts_with("premier") => "Premier",
        _ => return None,
    };
    let show = |result: String| Some(Playing { mode: Some(mode.into()), result, map: game["matchMap"].as_str().and_then(map_name).map(Into::into) });
    if game["sessionLoopState"] == "PREGAME" {
        return show("Agent select".into());
    }
    // The score is the party leader's, who can be on the other team in a custom.
    if custom && game["sessionLoopState"] == "INGAME" {
        return show("In a match".into());
    }
    // Yours only while you're in the same match.
    if game["sessionLoopState"] != "INGAME" || party["partyOwnerSessionLoopState"] != "INGAME" || game["matchMap"] != party["partyOwnerMatchMap"] {
        return None;
    }
    let (you, them) = (party["partyOwnerMatchScoreAllyTeam"].as_u64()?, party["partyOwnerMatchScoreEnemyTeam"].as_u64()?);
    show(crate::discord_rpc::score(you, them))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_round_only_in_a_match_with_rounds() {
        let d = |state: &str, queue: &str, leader_map: &str| {
            json!({
                "matchPresenceData": { "sessionLoopState": state, "queueId": queue, "matchMap": "/Game/Maps/Canyon/Canyon" },
                "partyPresenceData": { "partyOwnerSessionLoopState": "INGAME", "partyOwnerMatchMap": leader_map, "partyOwnerMatchScoreAllyTeam": 8, "partyOwnerMatchScoreEnemyTeam": 5 }
            })
        };
        let here = "/Game/Maps/Canyon/Canyon";
        let on = |mode: &str, result: &str| Some(Playing { mode: Some(mode.into()), result: result.into(), map: Some("Fracture".into()) });
        assert_eq!(standing(&d("INGAME", "competitive", here)), on("Competitive", "Winning 8–5"));
        assert_eq!(standing(&d("INGAME", "swiftplay", here)), on("Swiftplay", "Winning 8–5"));
        assert_eq!(standing(&d("INGAME", "premier-seasonmatch", here)), on("Premier", "Winning 8–5"));
        assert_eq!(standing(&d("PREGAME", "swiftplay", here)), on("Swiftplay", "Agent select"));
        assert_eq!(map_name("/Game/Maps/New/New"), None, "not on the list: no guess");
        assert_eq!(standing(&d("PREGAME", "deathmatch", here)), None);
        assert_eq!(standing(&d("MENUS", "competitive", here)), None);
        assert_eq!(standing(&d("INGAME", "deathmatch", here)), None);
        assert_eq!(standing(&d("INGAME", "competitive", "/Game/Maps/Ascent/Ascent")), None, "the leader is in another match");
        assert_eq!(standing(&json!({})), None);
        let custom = |state: &str, queue: &str| {
            let mut d = d(state, queue, here);
            d["matchPresenceData"]["provisioningFlow"] = "CustomGame".into();
            standing(&d)
        };
        assert_eq!(custom("PREGAME", "unrated"), on("Custom", "Agent select"), "not the last queue's name");
        assert_eq!(custom("INGAME", ""), on("Custom", "In a match"));
        assert_eq!(custom("MENUS", "unrated"), None);
    }

    #[test]
    fn lookups_only_in_the_menus() {
        let d = |state: &str| json!({ "matchPresenceData": { "sessionLoopState": state } });
        assert!(menus(&d("MENUS")));
        assert!(!menus(&d("PREGAME")) && !menus(&d("INGAME")) && !menus(&json!({})));
    }

    #[test]
    fn finds_your_own_entry() {
        // {"a":1}
        let all = json!({ "presences": [
            { "puuid": "friend", "product": "valorant", "private": "e30=" },
            { "puuid": "me", "product": "riot_client", "private": "" },
            { "puuid": "me", "product": "valorant", "private": "eyJhIjoxfQ==" },
        ] });
        assert_eq!(yours(&all, "me"), Some(json!({ "a": 1 })));
        assert_eq!(yours(&all, "someone"), None);
        assert_eq!(yours(&json!({ "presences": [{ "puuid": "me", "product": "valorant", "private": "%%" }] }), "me"), None);
    }

    /// Asks the Riot app on this PC (ignored: it has to be running, with Valorant open).
    #[test]
    #[ignore]
    fn live() {
        let r = riot().expect("the Riot app");
        let t = Instant::now();
        let d = yours(&get(&r, "chat/v4/presences").expect("its list"), &r.me).expect("your entry");
        println!("{} -> {:?} in {} ms, in the menus: {}", d["matchPresenceData"]["sessionLoopState"], standing(&d), t.elapsed().as_millis(), in_menus());
    }
}
