//! The round and score of the Valorant match being played, for your Discord status.
//! The Riot app on this PC shares them with your friends list; this asks it for your own
//! entry (127.0.0.1 only, with the password it leaves in its lockfile). Not an official
//! API: if Riot changes it, there's no line. It has no kills or deaths.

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
    line: Option<String>,
}

impl Live {
    /// "Swiftplay | Round 6 | Up 3-2" (your score first). None: not in a match with rounds.
    pub fn line(&mut self) -> Option<String> {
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

fn standing(d: &Value) -> Option<String> {
    let (game, party) = (&d["matchPresenceData"], &d["partyPresenceData"]);
    // Only modes played in rounds: a Deathmatch score isn't one.
    let mode = match game["queueId"].as_str()? {
        "unrated" => "Unrated",
        "competitive" => "Competitive",
        "swiftplay" => "Swiftplay",
        "spikerush" => "Spike Rush",
        "newmap" => "New Map",
        q if q.starts_with("premier") => "Premier",
        _ => return None,
    };
    // The score is the party leader's: yours only while you're in the same match.
    if game["sessionLoopState"] != "INGAME" || party["partyOwnerSessionLoopState"] != "INGAME" || game["matchMap"] != party["partyOwnerMatchMap"] {
        return None;
    }
    let (you, them) = (party["partyOwnerMatchScoreAllyTeam"].as_u64()?, party["partyOwnerMatchScoreEnemyTeam"].as_u64()?);
    Some(format!("{mode} | {}", crate::discord_rpc::score(you, them)))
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
        assert_eq!(standing(&d("INGAME", "competitive", here)).as_deref(), Some("Competitive | Round 14 | Up 8-5"));
        assert_eq!(standing(&d("INGAME", "swiftplay", here)).as_deref(), Some("Swiftplay | Round 14 | Up 8-5"));
        assert_eq!(standing(&d("INGAME", "premier-seasonmatch", here)).as_deref(), Some("Premier | Round 14 | Up 8-5"));
        assert_eq!(standing(&d("MENUS", "competitive", here)), None);
        assert_eq!(standing(&d("INGAME", "deathmatch", here)), None);
        assert_eq!(standing(&d("INGAME", "competitive", "/Game/Maps/Ascent/Ascent")), None, "the leader is in another match");
        assert_eq!(standing(&json!({})), None);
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
        println!("{} -> {:?} in {} ms", d["matchPresenceData"]["sessionLoopState"], standing(&d), t.elapsed().as_millis());
    }
}
