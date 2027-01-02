//! Streamers in your Valorant matches: who in the match was streaming on Twitch,
//! and a link to their broadcast at the moment of your clip.
//!
//! - The match (every player, when it started, every kill) comes from HenrikDev's
//!   free, unofficial Valorant API, with the person's own key (Settings → Streamers).
//! - Twitch: a player whose name is also a Twitch channel, with a saved broadcast
//!   (past broadcast / VOD) covering the clip's time. Signing in to Twitch once
//!   (a code entered on twitch.tv, no password here) is what lets Hindsight ask.
//! - Nothing goes over the network while a game is running, and everything found is
//!   kept in `streamers.json`, so a clip asks once.
//! - Names hidden with Valorant's streamer mode stay hidden: they can't match a channel.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Hindsight's Twitch application (a public client: there is no secret to keep).
pub const TWITCH_CLIENT_ID: &str = "4qou362aan7i3e6rl7s35s8shnd6ub";

const HENRIK: &str = "https://api.henrikdev.xyz";
/// A match's own clock against the clips': how far either side a clip may fall.
pub(crate) const SLACK_MS: i64 = 90_000;
/// How long a Twitch "no such channel" / channel answer is kept.
const USER_TTL_MS: i64 = 7 * 24 * 3600 * 1000;
/// A broadcast list is asked again after this long while a match is recent (a
/// broadcast still going gets longer; one just ended may not be saved yet).
const VOD_TTL_MS: i64 = 15 * 60 * 1000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Player {
    pub name: String,
    pub tag: String,
    pub team: String,
    pub agent: String,
    /// Kills, deaths, assists (Valorant; matches looked up before this have none)
    #[serde(default)]
    pub kda: Option<[u32; 3]>,
    /// Combat score for the whole match (Valorant; divided by rounds for ACS)
    #[serde(default)]
    pub score: Option<u32>,
    /// Share of hits that were headshots, in percent (Valorant)
    #[serde(default)]
    pub hs: Option<u32>,
    /// Minions and monsters killed (League)
    #[serde(default)]
    pub cs: Option<u32>,
    /// Champion level, vision score, item ids, and what the items cost in all (League)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_gold: Option<u32>,
    /// Riot's account id (Valorant), to find you when you played on another account
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub puuid: String,
}

/// A team's rounds won and lost.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TeamScore {
    pub team: String,
    pub won: u32,
    pub lost: u32,
}

/// One kill, at its time on the wall clock (ms), by "name#tag".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Kill {
    pub at_ms: i64,
    pub killer: String,
    pub victim: String,
    /// Which round, from 0 (Valorant; matches looked up before this have none)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Match {
    pub id: String,
    pub map: String,
    pub started_ms: i64,
    pub length_ms: i64,
    pub players: Vec<Player>,
    pub kills: Vec<Kill>,
    /// Each team's rounds (Valorant)
    #[serde(default)]
    pub teams: Vec<TeamScore>,
    /// You in this match ("name#tag"), when it was looked up for an account other than
    /// the Riot ID in Settings (an alt). Empty: the Riot ID in Settings.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub me: String,
    /// The server it was played on ("na", "eu"…), when known (Valorant)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub region: String,
    /// "Competitive", "Swiftplay"… (Valorant; matches looked up before this have none)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    /// The team that won each round (Valorant; matches looked up before this have none)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub round_wins: Vec<String>,
    /// What the ORDER team's items cost beyond the CHAOS team's, as (ms into the game, gold) (League)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gold: Vec<(i64, i64)>,
    /// Valorant: from `started_ms` (the queue popping) to the match itself, which its kills'
    /// times count from; agent select is between them. Only Valorant's logs know, so it's kept
    /// from then on. None: not looked for yet. Negative: the logs didn't say (`looked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_ms: Option<i64>,
}

impl Match {
    /// How much later than `kills` says they really were. None: unknown, so they can't be placed.
    fn late_ms(&self) -> Option<i64> {
        if game_of(self) == "valorant" { self.offset_ms.filter(|o| *o >= 0) } else { Some(0) }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TwitchUser {
    pub id: String,
    pub login: String,
    pub display: String,
    /// The language its streams are in (Twitch's channel search says), if known
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lang: String,
}

/// A saved broadcast: when it started (ms) and how long it is (s).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Vod {
    pub id: String,
    pub created_ms: i64,
    pub duration_s: i64,
    /// What it was streaming (Kick's past broadcasts say; for Twitch's, what the channel was
    /// playing or last played when Hindsight asked)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// Its title (Twitch's), which often names the game
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The language it was streamed in (Twitch says), if known
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lang: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    /// Who these matches were looked up for ("name#tag@region"); another Riot ID starts over.
    #[serde(default)]
    owner: String,
    #[serde(default)]
    matches: Vec<Match>,
    #[serde(default)]
    fetched_ms: i64,
    /// Twitch login → (when asked, the channel if there is one)
    #[serde(default)]
    users: BTreeMap<String, (i64, Option<TwitchUser>)>,
    /// Twitch user id → (when asked, its saved broadcasts)
    #[serde(default)]
    vods: BTreeMap<String, (i64, Vec<Vod>)>,
    /// "game:name" → (when searched, channels with a similar name that stream that game)
    #[serde(default)]
    searched: BTreeMap<String, (i64, Vec<String>)>,
}

/// What a clip's match had: the streamers, and how many others there were.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub match_id: String,
    pub map: String,
    pub streamers: Vec<Streamer>,
    /// Players who weren't found on Twitch (or hid their names)
    pub others: usize,
    /// Twitch isn't signed in, so nobody could be checked
    pub twitch_needed: bool,
    /// The players not found on Twitch (those with a name), to link by hand
    pub unfound: Vec<Unfound>,
    /// Everyone in the match: your team first, you at its top
    pub lobby: Vec<LobbyPlayer>,
    /// Your team's rounds won and lost, when known (Valorant, Siege)
    pub score: Option<[u32; 2]>,
    /// Every round, and whether your team won it (Siege)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<RoundResult>,
    /// The round the clip was in: an index into `rounds`
    pub round: Option<usize>,
    /// Your kills and deaths in the clip, in order
    pub moments: Vec<Moment>,
    /// Your team's item gold lead, as (seconds from the clip's start, gold) (League, an estimate);
    /// or its soul lead, as (seconds into the match, souls) (Deadlock)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gold: Vec<(f64, i64)>,
    /// When the game began, in `gold`'s seconds: its first point can be later (Hindsight opened mid-game)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub began: Option<f64>,
    /// Whether you won, and how long the match was (Deadlock, which has no rounds to say)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub won: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_s: Option<u32>,
}

/// One of your kills or deaths in a clip.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    /// Seconds into the clip
    pub at: f64,
    /// You got the kill (false: you died)
    pub kill: bool,
    /// The other player: their name, and who they played
    pub name: String,
    pub agent: String,
}

/// One round of a Siege match, for the lobby's round strip.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoundResult {
    /// Your team won it (None: the replay doesn't say)
    pub won: Option<bool>,
    pub overtime: bool,
}

/// One player in a clip's match, for the lobby list.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LobbyPlayer {
    /// Their key, as in Streamer and Unfound
    pub player: String,
    pub name: String,
    pub tag: String,
    pub agent: String,
    pub ally: bool,
    pub me: bool,
    pub kda: Option<[u32; 3]>,
    /// Average combat score per round (Valorant)
    pub acs: Option<u32>,
    /// Headshot percent (Valorant)
    pub hs: Option<u32>,
    /// Creep score (League)
    pub cs: Option<u32>,
    /// Their operator each round ("" for a round they weren't in), Siege
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<String>,
    /// Whether they died each round (Siege, once the kills are read)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub died: Vec<bool>,
    /// Kills and deaths over the whole match (Siege)
    pub kd: Option<[u32; 2]>,
    /// Rounds where they got the first kill (Valorant, Siege)
    pub firsts: Option<u32>,
    /// Champion level, vision score and items (League)
    pub level: Option<u32>,
    pub vision: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<u32>,
    /// Souls and denies (Deadlock)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub souls: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub denies: Option<u32>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Unfound {
    /// Their key for a link ("siege:name#", "valorant:name#tag")
    pub player: String,
    pub name: String,
    pub agent: String,
    pub ally: bool,
}

/// How a player was matched to a channel: linked by you, the same name, the name without
/// "TTV" and the like, a channel with a similar name streaming that game then, (weaker) one
/// whose name only starts or ends with theirs, or (least) their name on a channel with no
/// sign of the game: someone else's, or theirs with the wrong category set.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Linked,
    Same,
    Stripped,
    Likely,
    Possible,
    Unlikely,
}

/// Another channel that could be the same player (shown under "+N more" to pick from).
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Alt {
    pub login: String,
    pub display: String,
    pub how: How,
    /// Its broadcast at the clip's moment
    pub vod: String,
}

/// Players you linked to a channel yourself, and guesses you said weren't them.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Links {
    /// Player key ("siege:name#") → Twitch login
    #[serde(default)]
    pub links: BTreeMap<String, String>,
    /// "player key|login" pairs that aren't them
    #[serde(default)]
    pub dismissed: Vec<String>,
}

pub fn links_file(dir: &Path) -> PathBuf {
    dir.join("streamer_links.json")
}

pub fn load_links(dir: &Path) -> Links {
    std::fs::read_to_string(links_file(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_links(dir: &Path, l: &Links) -> Result<(), String> {
    let file = links_file(dir);
    let tmp = file.with_extension("json.part");
    std::fs::write(&tmp, serde_json::to_vec_pretty(l).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

/// Link a player to a channel ("" removes the link). The login may be pasted as a link.
pub fn link(dir: &Path, player: &str, login: &str) -> Result<(), String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut l = load_links(dir);
    let raw = login.trim().trim_end_matches('/');
    let raw = raw.rsplit('/').next().unwrap_or(raw).trim_start_matches('@');
    if raw.is_empty() {
        l.links.remove(player);
    } else {
        let login = twitch_login(raw).ok_or_else(|| format!("\"{raw}\" isn't a Twitch channel name."))?;
        l.dismissed.retain(|d| d != &format!("{player}|{login}"));
        l.links.insert(player.to_string(), login);
    }
    save_links(dir, &l)
}

/// "Not them": that guess isn't shown for that player again.
pub fn dismiss(dir: &Path, player: &str, login: &str) -> Result<(), String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut l = load_links(dir);
    let d = format!("{player}|{}", login.to_lowercase());
    if !l.dismissed.contains(&d) {
        l.dismissed.push(d);
    }
    save_links(dir, &l)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Streamer {
    pub name: String,
    pub agent: String,
    /// On your team
    pub ally: bool,
    pub login: String,
    pub display: String,
    /// Their broadcast at the clip's moment, if it was saved
    pub vod: Option<String>,
    /// A kill between you and them during the clip: seconds into the clip
    pub kill_at: Option<f64>,
    /// You killed them (else they killed you)
    pub you_killed: bool,
    /// How sure: see How
    pub how: How,
    /// Their key, for "not them"
    pub player: String,
    /// Where they stream: "twitch" | "kick"
    pub platform: &'static str,
    /// Other channels that could be them, for a guess (to pick the right one)
    pub others: Vec<Alt>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn s(v: &Value, path: &[&str]) -> String {
    let mut x = v;
    for p in path {
        x = &x[*p];
    }
    match x {
        Value::String(t) => t.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn ms_of(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.timestamp_millis())
}

pub fn key_of(name: &str, tag: &str) -> String {
    format!("{}#{}", name.trim().to_lowercase(), tag.trim().to_lowercase())
}

/// HenrikDev's v4 match list (or one match) as matches.
pub fn parse_matches(body: &Value) -> Vec<Match> {
    let list: Vec<&Value> = match &body["data"] {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![&body["data"]],
        _ => vec![],
    };
    list.into_iter()
        .filter_map(|m| {
            let id = s(m, &["metadata", "match_id"]);
            let started_ms = ms_of(&s(m, &["metadata", "started_at"]))?;
            let length_ms = m["metadata"]["game_length_in_ms"].as_i64()?;
            if id.is_empty() || length_ms <= 0 {
                return None;
            }
            let players = m["players"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|p| Player {
                            name: s(p, &["name"]),
                            tag: s(p, &["tag"]),
                            puuid: s(p, &["puuid"]),
                            team: s(p, &["team_id"]),
                            agent: [s(p, &["agent", "name"]), s(p, &["agent"])].into_iter().find(|x| !x.is_empty()).unwrap_or_default(),
                            kda: (|| {
                                let st = &p["stats"];
                                let n = |k: &str| st[k].as_u64().and_then(|v| u32::try_from(v).ok());
                                Some([n("kills")?, n("deaths")?, n("assists")?])
                            })(),
                            score: p["stats"]["score"].as_u64().and_then(|v| u32::try_from(v).ok()),
                            hs: (|| {
                                let st = &p["stats"];
                                let (h, b, l) = (st["headshots"].as_u64()?, st["bodyshots"].as_u64()?, st["legshots"].as_u64()?);
                                let all = h + b + l;
                                (all > 0).then(|| ((h * 100 + all / 2) / all) as u32)
                            })(),
                            ..Default::default()
                        })
                        .filter(|p| !p.name.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let kills = m["kills"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|k| {
                            let t = k["time_in_match_in_ms"].as_i64()?;
                            Some(Kill {
                                at_ms: started_ms + t,
                                killer: key_of(&s(k, &["killer", "name"]), &s(k, &["killer", "tag"])),
                                victim: key_of(&s(k, &["victim", "name"]), &s(k, &["victim", "tag"])),
                                round: k["round"].as_u64().and_then(|v| u32::try_from(v).ok()),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let teams = m["teams"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|t| {
                            let n = |k: &str| t["rounds"][k].as_u64().and_then(|v| u32::try_from(v).ok());
                            Some(TeamScore { team: s(t, &["team_id"]), won: n("won")?, lost: n("lost")? })
                        })
                        .filter(|t| !t.team.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let round_wins = m["rounds"].as_array().map(|a| a.iter().map(|r| s(r, &["winning_team"])).collect()).unwrap_or_default();
            Some(Match { id, map: s(m, &["metadata", "map", "name"]), started_ms, length_ms, players, kills, teams, round_wins, mode: s(m, &["metadata", "queue", "name"]), ..Default::default() })
        })
        .collect()
}

/// A Valorant name as a Twitch login, if it could be one (Twitch: 4-25 letters,
/// digits and underscores; Valorant names may have spaces and accents, which can't).
pub fn twitch_login(name: &str) -> Option<String> {
    let l = name.trim().to_lowercase();
    (l.len() >= 4 && l.len() <= 25 && !l.starts_with('_') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(l)
}

/// The game a match is from, for player keys: Siege's come from its replays, League's
/// from its live game data (league_live).
pub fn game_of(m: &Match) -> &'static str {
    if m.id.starts_with("siege:") {
        "siege"
    } else if m.id.starts_with("league:") {
        "league"
    } else {
        "valorant"
    }
}

pub fn player_key(game: &str, p: &Player) -> String {
    format!("{game}:{}", key_of(&p.name, &p.tag))
}

/// Letters and digits only, lowercase.
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

/// A name without the "TTV" / "twitch" streamers add to it ("TTV_Name", "name_ttv").
fn untagged(n: &str) -> String {
    let mut s = n.to_string();
    loop {
        let before = s.clone();
        for t in ["ttv", "twitch"] {
            for sep in ["_", ""] {
                if let Some(r) = s.strip_prefix(&format!("{t}{sep}")).filter(|r| r.len() >= 4) {
                    s = r.to_string();
                }
                if let Some(r) = s.strip_suffix(&format!("{sep}{t}")).filter(|r| r.len() >= 4) {
                    s = r.to_string();
                }
            }
        }
        s = s.trim_matches('_').to_string();
        if s == before {
            return s;
        }
    }
}

/// Channel names a game name could stand for, beyond the same name: dots, dashes and
/// spaces (which Twitch doesn't allow) as underscores or left out, and "TTV" removed.
pub fn variants(name: &str) -> Vec<String> {
    let l = name.trim().to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for base in [l.replace(['.', '-', ' '], "_"), l.replace(['.', '-', ' '], "")] {
        for v in [base.clone(), untagged(&base)] {
            if let Some(login) = twitch_login(&v)
                && Some(&login) != twitch_login(name).as_ref()
                && !out.contains(&login)
            {
                out.push(login);
            }
        }
    }
    out
}

/// Edit distance, for "one letter off".
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != b[j])).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// A weaker likeness: the channel starts or ends with the name, with a few more letters
/// ("xyra" / "xyraone0"). Shown as Possible, never as Likely.
pub fn loosely_similar(name: &str, login: &str) -> bool {
    let (a, b) = (untagged(&norm(name)), untagged(&norm(login)));
    if a.len() < 4 || b.len() < 4 {
        return false;
    }
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    (long.starts_with(short.as_str()) || long.ends_with(short.as_str())) && long.len() - short.len() <= 6
}

/// What streamers put before or after their name ("snowyr6plays", "itsname", "name_live").
const AFFIXES: [&str; 14] = ["tv", "ttv", "live", "plays", "yt", "gg", "gaming", "official", "irl", "tw", "its", "the", "real", "iam"];

/// A channel name close enough to a player's to be them: the same letters, one inside the
/// other with a few more ("snowyr6" / "snowyr6plays"), or one letter off. A short name only
/// counts with a usual streamer word added ("xyra" isn't "xyraone0": anyone could be that).
pub fn similar(name: &str, login: &str) -> bool {
    let (a, b) = (untagged(&norm(name)), untagged(&norm(login)));
    if a.len() < 4 || b.len() < 4 {
        return false;
    }
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    if a == b {
        return true;
    }
    let extra = if long.starts_with(short.as_str()) {
        Some(&long[short.len()..])
    } else if long.ends_with(short.as_str()) {
        Some(&long[..long.len() - short.len()])
    } else {
        None
    };
    if extra.is_some_and(|x| x.len() <= 6 && (AFFIXES.contains(&x) || (short.len() >= 6 && !x.is_empty()))) {
        return true;
    }
    short.len() >= 5 && distance(&a, &b) <= 1
}

/// Twitch's category is this game.
fn plays(category: &str, game: &str) -> bool {
    let c = norm(category);
    match game {
        "siege" => c.contains("rainbowsix"),
        "league" => c == "leagueoflegends",
        _ => c == "valorant",
    }
}

/// A broadcast's title names this game.
fn titled(title: &str, game: &str) -> bool {
    let t = norm(title);
    match game {
        "siege" => t.contains("rainbowsix") || t.contains("siege"),
        "league" => t.contains("leagueoflegends"),
        _ => t.contains("valorant"),
    }
}

/// A player's channels to check, most sure first: your link (alone: it's them), the same
/// name, its variants, then similar channels found by search. Minus the ones you said
/// weren't them.
fn candidates(game: &str, p: &Player, k: &Known) -> Vec<(String, How)> {
    let key = player_key(game, p);
    if let Some(l) = k.links.links.get(&key) {
        return vec![(l.clone(), How::Linked)];
    }
    let mut out: Vec<(String, How)> = Vec::new();
    let mut add = |l: String, h: How| {
        if !out.iter().any(|(x, _)| *x == l) && !k.links.dismissed.contains(&format!("{key}|{l}")) {
            out.push((l, h));
        }
    };
    if let Some(l) = twitch_login(&p.name) {
        add(l, How::Same);
    }
    for v in variants(&p.name) {
        add(v, How::Stripped);
    }
    // Saved search finds: close names are Likely, ones that only start or end with the
    // name are Possible (after every Likely).
    let found = k.searched.get(&search_key(game, &p.name)).map(|(_, v)| v.clone()).unwrap_or_default();
    for l in found.iter().filter(|l| similar(&p.name, l)) {
        add(l.clone(), How::Likely);
    }
    for l in found.iter().filter(|l| !similar(&p.name, l) && loosely_similar(&p.name, l)) {
        add(l.clone(), How::Possible);
    }
    out
}

fn search_key(game: &str, name: &str) -> String {
    format!("{game}:{}", norm(name))
}

/// Your Valorant region from the cache's owner ("name#tag@region").
fn region_of(owner: &str) -> &str {
    owner.rsplit_once('@').map(|(_, r)| r).unwrap_or("")
}

/// Whether players on this Valorant server region stream in this language (Twitch's
/// language codes). English counts everywhere; an unknown region or language counts too.
pub fn speaks(region: &str, lang: &str) -> bool {
    let l = lang.split('-').next().unwrap_or("").to_lowercase();
    if region.is_empty() || l.is_empty() || l == "other" || l == "en" {
        return true;
    }
    let ok: &[&str] = match region {
        "na" => &["es", "fr", "pt"],
        "latam" => &["es", "pt"],
        "br" => &["pt", "es"],
        "eu" => &["de", "fr", "es", "it", "pl", "tr", "ru", "nl", "sv", "da", "no", "fi", "cs", "sk", "pt", "uk", "el", "hu", "ro", "bg", "ar", "he", "lt", "lv", "et", "hr", "sr", "sl", "ca"],
        "ap" => &["ja", "zh", "th", "vi", "id", "ms", "tl", "hi", "ko"],
        "kr" => &["ko"],
        _ => return true,
    };
    ok.contains(&l.as_str())
}

/// What's known for matching players to channels.
pub struct Known<'a> {
    pub users: &'a BTreeMap<String, (i64, Option<TwitchUser>)>,
    pub vods: &'a BTreeMap<String, (i64, Vec<Vod>)>,
    pub searched: &'a BTreeMap<String, (i64, Vec<String>)>,
    pub links: &'a Links,
    /// Your Valorant server region ("na", "eu"…), from who the matches were looked up for
    pub region: &'a str,
}

fn known<'a>(c: &'a Cache, links: &'a Links) -> Known<'a> {
    Known { users: &c.users, vods: &c.vods, searched: &c.searched, links, region: region_of(&c.owner) }
}

/// Twitch's "3h2m1s" as seconds.
pub fn duration_s(t: &str) -> Option<i64> {
    let (mut total, mut n) = (0i64, String::new());
    for c in t.chars() {
        if c.is_ascii_digit() {
            n.push(c);
        } else {
            let v: i64 = n.parse().ok()?;
            n.clear();
            total += v * match c {
                'h' => 3600,
                'm' => 60,
                's' => 1,
                _ => return None,
            };
        }
    }
    n.is_empty().then_some(total)
}

pub fn parse_vods(body: &Value) -> Vec<Vod> {
    body["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| {
                    Some(Vod { id: s(v, &["id"]), created_ms: ms_of(&s(v, &["created_at"]))?, duration_s: duration_s(&s(v, &["duration"]))?, category: String::new(), title: s(v, &["title"]), lang: s(v, &["language"]) })
                })
                .filter(|v| !v.id.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The broadcast playing at `at_ms`, and how far into it (s).
pub fn vod_at(vods: &[Vod], at_ms: i64) -> Option<(&Vod, i64)> {
    vods.iter().find(|v| at_ms >= v.created_ms && at_ms <= v.created_ms + v.duration_s * 1000).map(|v| (v, (at_ms - v.created_ms) / 1000))
}

pub fn vod_link(id: &str, offset_s: i64) -> String {
    let o = offset_s.max(0);
    format!("https://www.twitch.tv/videos/{id}?t={}h{}m{}s", o / 3600, o / 60 % 60, o % 60)
}

/// The match a clip (from `start_ms` to `end_ms`) was in: the one it overlaps most.
pub fn match_of(matches: &[Match], start_ms: i64, end_ms: i64) -> Option<&Match> {
    matches
        .iter()
        .map(|m| (m, end_ms.min(m.started_ms + m.late_ms().unwrap_or(0) + m.length_ms + SLACK_MS) - start_ms.max(m.started_ms - SLACK_MS)))
        .filter(|(_, o)| *o > 0)
        .max_by_key(|(_, o)| *o)
        .map(|(m, _)| m)
}

/// Your kills and deaths between two times, in order.
fn moments(m: &Match, me: &str, start_ms: i64, end_ms: i64) -> Vec<Moment> {
    let mut out: Vec<Moment> = m
        .kills
        .iter()
        .filter(|k| !me.is_empty() && k.at_ms >= start_ms && k.at_ms <= end_ms && (k.killer == me || k.victim == me))
        .map(|k| {
            let kill = k.victim != me;
            let other = if kill { &k.victim } else { &k.killer };
            let p = m.players.iter().find(|p| key_of(&p.name, &p.tag) == *other && other != me);
            Moment { at: (k.at_ms - start_ms) as f64 / 1000.0, kill, name: p.map(|p| p.name.clone()).unwrap_or_default(), agent: p.map(|p| p.agent.clone()).unwrap_or_default() }
        })
        .collect();
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// How many rounds each player opened with the first kill. None: the kills don't say their round.
fn firsts(kills: &[Kill]) -> Option<BTreeMap<String, u32>> {
    let mut first: BTreeMap<u32, &Kill> = BTreeMap::new();
    for k in kills {
        let was = first.entry(k.round?).or_insert(k);
        if k.at_ms < was.at_ms {
            *was = k;
        }
    }
    let mut out = BTreeMap::new();
    for k in first.values().filter(|k| k.killer != k.victim) {
        *out.entry(k.killer.clone()).or_insert(0) += 1;
    }
    (!first.is_empty()).then_some(out)
}

/// The streamers in a clip's match, from what's already known.
pub fn found(m: &Match, me: &str, start_ms: i64, end_ms: i64, kn: &Known) -> Found {
    // Everyone for themselves (Deathmatch): no teams, rounds or score to show.
    let ffa = m.players.iter().map(|p| &p.team).collect::<HashSet<_>>().len() > 2;
    let my_team = m.players.iter().find(|p| !ffa && key_of(&p.name, &p.tag) == me).map(|p| p.team.clone()).unwrap_or_default();
    // The clip's time as the kills count it. Unknown: none can be placed in the clip.
    let late = m.late_ms();
    let (from, to) = late.map_or((i64::MAX, i64::MIN), |l| (start_ms - l, end_ms - l));
    let game = game_of(m);
    let mut out = Found { match_id: m.id.clone(), map: m.map.clone(), ..Default::default() };
    out.score = m.teams.iter().find(|t| !my_team.is_empty() && t.team == my_team).map(|t| [t.won, t.lost]);
    // Rounds played, for ACS (any team's won + lost; none for games without rounds).
    let rounds = m.teams.first().filter(|_| !ffa).map(|t| t.won + t.lost).unwrap_or(0);
    let firsts = firsts(&m.kills).filter(|_| !ffa);
    if !my_team.is_empty() {
        out.rounds = m.round_wins.iter().map(|t| RoundResult { won: (!t.is_empty()).then(|| *t == my_team), overtime: false }).collect();
        let side = if my_team == "ORDER" { 1 } else { -1 };
        out.gold = m.gold.iter().map(|(t, g)| ((m.started_ms + t - start_ms) as f64 / 1000.0, g * side)).collect();
        out.began = (!out.gold.is_empty()).then(|| (m.started_ms - start_ms) as f64 / 1000.0);
    }
    // The round of the last kill before the clip ended (a clip is saved after its moment).
    out.round = m.kills.iter().filter(|k| k.at_ms <= to).max_by_key(|k| k.at_ms).and_then(|k| k.round).map(|r| r as usize).filter(|r| *r < out.rounds.len());
    out.moments = moments(m, me, from, to);
    let mut lobby: Vec<LobbyPlayer> = m
        .players
        .iter()
        .map(|p| LobbyPlayer {
            player: player_key(game, p),
            name: p.name.clone(),
            tag: p.tag.clone(),
            agent: p.agent.clone(),
            ally: !my_team.is_empty() && p.team == my_team,
            me: key_of(&p.name, &p.tag) == me,
            kda: p.kda,
            acs: p.score.and_then(|s| (rounds > 0).then(|| (s + rounds / 2) / rounds)),
            hs: p.hs,
            cs: p.cs,
            ops: Vec::new(),
            died: Vec::new(),
            kd: None,
            firsts: firsts.as_ref().map(|f| f.get(&key_of(&p.name, &p.tag)).copied().unwrap_or(0)),
            level: p.level,
            vision: p.vision,
            items: p.items.clone(),
            ..Default::default()
        })
        .collect();
    // Your team, you first; then by kills where known (a stable sort keeps the game's order otherwise).
    lobby.sort_by_key(|l| (!l.ally, !l.me, std::cmp::Reverse(l.kda.map(|k| k[0]).unwrap_or(0))));
    out.lobby = lobby;
    for p in &m.players {
        let k = key_of(&p.name, &p.tag);
        if k == me {
            continue;
        }
        let kill = m.kills.iter().find(|x| x.at_ms >= from && x.at_ms <= to && ((x.killer == me && x.victim == k) || (x.killer == k && x.victim == me)));
        let at = kill.map(|x| x.at_ms + late.unwrap_or(0)).unwrap_or(start_ms);
        // The most sure channel that has a broadcast saved for this moment. One with the
        // name but nothing saved then is probably someone else.
        // Every channel that could be them and was streaming then, most sure first.
        let mut live: Vec<(TwitchUser, String, How)> = candidates(game, p, kn)
            .into_iter()
            .filter_map(|(l, mut how)| {
                let user = kn.users.get(&l).and_then(|(_, u)| u.clone())?;
                let (v, o) = kn.vods.get(&user.id).and_then(|(_, v)| vod_at(v, at))?;
                // The same name isn't enough: a channel with no sign of this game is probably
                // someone else's (Likely and Possible ones were found streaming it).
                if matches!(how, How::Same | How::Stripped) && !(plays(&v.category, game) || titled(&v.title, game)) {
                    how = How::Unlikely;
                }
                // A guess (not your link or their exact name) streaming in a language nobody on
                // your server speaks is someone else: an EU streamer isn't in an NA match.
                let region = if m.region.is_empty() { kn.region } else { m.region.as_str() };
                if matches!(how, How::Likely | How::Stripped | How::Possible | How::Unlikely) && game == "valorant" && !(speaks(region, &v.lang) && speaks(region, &user.lang)) {
                    return None;
                }
                Some((user, vod_link(&v.id, o), how))
            })
            .collect();
        live.sort_by_key(|(_, _, h)| *h == How::Unlikely);
        let guess = |h: How| matches!(h, How::Stripped | How::Likely | How::Possible | How::Unlikely);
        // When the best is a guess, the other guesses are offered to pick from.
        let others: Vec<Alt> = match live.first() {
            Some((_, _, h)) if guess(*h) => live.iter().skip(1).filter(|(_, _, h)| guess(*h)).map(|(u, v, h)| Alt { login: u.login.clone(), display: u.display.clone(), how: *h, vod: v.clone() }).collect(),
            _ => Vec::new(),
        };
        let hit = live.into_iter().next().map(|(u, v, h)| (u, v, h, "twitch"));
        let hit = match hit {
            Some(h) if h.2 != How::Unlikely => Some(h),
            weak => kick_hit(game, p, kn, at).or(weak),
        };
        let Some((user, vod, how, platform)) = hit else {
            out.others += 1;
            if !p.name.trim().is_empty() {
                out.unfound.push(Unfound { player: player_key(game, p), name: p.name.clone(), agent: p.agent.clone(), ally: !my_team.is_empty() && p.team == my_team });
            }
            continue;
        };
        let vod = Some(vod);
        out.streamers.push(Streamer {
            how,
            player: player_key(game, p),
            name: p.name.clone(),
            agent: p.agent.clone(),
            ally: !my_team.is_empty() && p.team == my_team,
            login: user.login.clone(),
            display: user.display.clone(),
            vod,
            kill_at: kill.map(|x| (x.at_ms - from) as f64 / 1000.0),
            you_killed: kill.is_some_and(|x| x.killer == me),
            platform,
            others: if platform == "twitch" { others } else { Vec::new() },
        });
    }
    out
}

impl Found {
    /// The streamers named on the clip's card: not the long shots.
    fn badge(&self) -> Vec<String> {
        self.streamers.iter().filter(|s| s.how != How::Unlikely).map(|s| s.display.clone()).collect()
    }
}

// ---------- the network ----------

/// A form body ("a=1&b=2"), encoded.
fn form_body(pairs: &[(&str, &str)]) -> String {
    let mut u = reqwest::Url::parse("http://x/").expect("a fixed address");
    u.query_pairs_mut().extend_pairs(pairs);
    u.query().unwrap_or_default().to_string()
}

/// The same client, for the lobby's agent icons.
pub(crate) fn http_client() -> Result<reqwest::blocking::Client, String> {
    client()
}

fn client() -> Result<reqwest::blocking::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("Hindsight/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

/// Your recent matches (10 a page, newest first).
fn henrik_matches(key: &str, region: &str, name: &str, tag: &str, start: usize) -> Result<Vec<Match>, String> {
    henrik_list(key, &["valorant", "v4", "matches", region, "pc", name, tag], start)
}

/// The matches of one account by its Riot id (an alt: whoever was signed in for the clip).
fn henrik_matches_of(key: &str, region: &str, puuid: &str, start: usize) -> Result<Vec<Match>, String> {
    henrik_list(key, &["valorant", "v4", "by-puuid", "matches", region, "pc", puuid], start)
}

fn henrik_list(key: &str, path: &[&str], start: usize) -> Result<Vec<Match>, String> {
    let mut url = reqwest::Url::parse(HENRIK).map_err(|e| e.to_string())?;
    url.path_segments_mut().map_err(|_| "bad address")?.extend(path);
    url.query_pairs_mut().append_pair("size", "10").append_pair("start", &start.to_string());
    let r = client()?.get(url).header("Authorization", key).send().map_err(|e| format!("Couldn't reach HenrikDev: {e}"))?;
    let status = r.status();
    let body: Value = r.json().unwrap_or(Value::Null);
    match status.as_u16() {
        200 => Ok(parse_matches(&body)),
        401 | 403 => Err("HenrikDev didn't accept the API key. Check it in Settings → Connections → Match stats.".into()),
        404 => Err("HenrikDev doesn't know that Riot ID. Check it (and the region) in Settings → Connections → Match stats.".into()),
        429 => Err("HenrikDev says too many lookups for now. Try again in a minute.".into()),
        c => Err(format!("HenrikDev answered {c}: {}", s(&body, &["errors", "0", "message"]))),
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct Tokens {
    access: String,
    refresh: String,
    expires_ms: i64,
}

fn tokens(secrets: &Path) -> Option<Tokens> {
    crate::secrets::get(secrets, "twitch_tokens").and_then(|t| serde_json::from_str(&t).ok())
}

fn save_tokens(secrets: &Path, t: &Tokens) -> Result<(), String> {
    crate::secrets::set(secrets, "twitch_tokens", &serde_json::to_string(t).map_err(|e| e.to_string())?)
}

fn token_from(body: &Value) -> Option<Tokens> {
    let access = s(body, &["access_token"]);
    (!access.is_empty()).then(|| Tokens {
        access,
        refresh: s(body, &["refresh_token"]),
        expires_ms: now_ms() + body["expires_in"].as_i64().unwrap_or(3600) * 1000 - 60_000,
    })
}

fn refresh_token(secrets: &Path, t: &Tokens) -> Result<Tokens, String> {
    let r = client()?
        .post("https://id.twitch.tv/oauth2/token")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_body(&[("client_id", TWITCH_CLIENT_ID), ("grant_type", "refresh_token"), ("refresh_token", t.refresh.as_str())]))
        .send()
        .map_err(|e| format!("Couldn't reach Twitch: {e}"))?;
    let ok = r.status().is_success();
    let body: Value = r.json().unwrap_or(Value::Null);
    match token_from(&body).filter(|_| ok) {
        Some(n) => {
            save_tokens(secrets, &n)?;
            Ok(n)
        }
        None => {
            // Signed out on Twitch's side (or the sign-in expired): ask again.
            let _ = crate::secrets::set(secrets, "twitch_tokens", "");
            Err("Twitch sign-in expired. Sign in again in Settings → Connections → Streamers in my matches.".into())
        }
    }
}

/// GET a Twitch API address, refreshing the sign-in once if it has run out.
fn helix(secrets: &Path, path: &str) -> Result<Value, String> {
    let mut t = tokens(secrets).ok_or("Sign in to Twitch in Settings → Connections → Streamers in my matches.")?;
    if t.expires_ms < now_ms() {
        t = refresh_token(secrets, &t)?;
    }
    for again in [true, false] {
        let r = client()?
            .get(format!("https://api.twitch.tv/helix/{path}"))
            .header("Client-Id", TWITCH_CLIENT_ID)
            .header("Authorization", format!("Bearer {}", t.access))
            .send()
            .map_err(|e| format!("Couldn't reach Twitch: {e}"))?;
        if r.status().as_u16() == 401 && again {
            t = refresh_token(secrets, &t)?;
            continue;
        }
        if !r.status().is_success() {
            return Err(format!("Twitch answered {}", r.status().as_u16()));
        }
        return r.json().map_err(|e| e.to_string());
    }
    Err("Twitch sign-in expired. Sign in again in Settings → Connections → Streamers in my matches.".into())
}

// ---------- Twitch sign-in (device code: a code you enter on twitch.tv) ----------

static DEVICE: Mutex<Option<(String, i64)>> = Mutex::new(None);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignIn {
    pub code: String,
    pub url: String,
    pub interval: u64,
}

pub fn sign_in_start() -> Result<SignIn, String> {
    if TWITCH_CLIENT_ID.is_empty() {
        return Err("Twitch sign-in isn't set up in this version yet.".into());
    }
    let r = client()?
        .post("https://id.twitch.tv/oauth2/device")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_body(&[("client_id", TWITCH_CLIENT_ID), ("scopes", "")]))
        .send()
        .map_err(|e| format!("Couldn't reach Twitch: {e}"))?;
    let body: Value = r.json().map_err(|e| e.to_string())?;
    let device = s(&body, &["device_code"]);
    if device.is_empty() {
        return Err(format!("Twitch didn't start the sign-in: {}", s(&body, &["message"])));
    }
    *DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = Some((device, now_ms() + body["expires_in"].as_i64().unwrap_or(1800) * 1000));
    Ok(SignIn { code: s(&body, &["user_code"]), url: s(&body, &["verification_uri"]), interval: body["interval"].as_u64().unwrap_or(5) })
}

/// "pending" until the code is entered on twitch.tv, then "done".
pub fn sign_in_poll(secrets: &Path) -> Result<&'static str, String> {
    let Some((device, until)) = DEVICE.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return Err("Start the Twitch sign-in again.".into()) };
    if now_ms() > until {
        *DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return Err("The code expired. Start the Twitch sign-in again.".into());
    }
    let r = client()?
        .post("https://id.twitch.tv/oauth2/token")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_body(&[("client_id", TWITCH_CLIENT_ID), ("scopes", ""), ("device_code", device.as_str()), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")]))
        .send()
        .map_err(|e| format!("Couldn't reach Twitch: {e}"))?;
    let body: Value = r.json().unwrap_or(Value::Null);
    if let Some(t) = token_from(&body) {
        save_tokens(secrets, &t)?;
        *DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return Ok("done");
    }
    match s(&body, &["message"]).as_str() {
        "authorization_pending" | "slow_down" => Ok("pending"),
        m => {
            *DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = None;
            Err(if m.contains("denied") { "The sign-in was turned down on Twitch.".into() } else { format!("Twitch didn't finish the sign-in: {m}") })
        }
    }
}

pub fn signed_in(secrets: &Path) -> bool {
    tokens(secrets).is_some()
}

// ---------- looking up ----------

/// Who's looked up: your Riot ID, its region, and the HenrikDev key.
pub struct Who {
    pub name: String,
    pub tag: String,
    pub region: String,
    pub key: String,
}

impl Who {
    fn me(&self) -> String {
        key_of(&self.name, &self.tag)
    }
    /// You in match `m`: the account it was looked up for, else the Riot ID in Settings.
    fn me_in(&self, m: &Match) -> String {
        if m.me.is_empty() { self.me() } else { m.me.clone() }
    }
    fn owner(&self) -> String {
        format!("{}@{}", self.me(), self.region)
    }
}

/// "Name#TAG" → (name, tag).
pub fn split_riot_id(id: &str) -> Option<(String, String)> {
    let (n, t) = id.trim().rsplit_once('#')?;
    (!n.trim().is_empty() && !t.trim().is_empty()).then(|| (n.trim().to_string(), t.trim().to_string()))
}

/// The Valorant account (its Riot id) signed in on this PC at `at_ms`, from Valorant's own
/// logs: they name it as "SubjectBase64=" on each map load, with UTC times. None when the
/// logs don't go back that far (Valorant keeps about ten games' worth).
pub fn valorant_account_at(at_ms: i64) -> Option<(String, String)> {
    let log = read_log(&valorant_log_at(at_ms)?)?;
    Some((account_in_log(&log, at_ms)?, region_in_log(&log).unwrap_or_default()))
}

/// A match's `offset_ms` once its log was read: the log can lag behind the match, so one that
/// isn't there yet (-1) is looked for again, until the match is a day old (-2).
fn looked(found: Option<i64>, over: i64, now: i64) -> i64 {
    found.filter(|o| (0..300_000).contains(o)).unwrap_or(if now - over < 86_400_000 { -1 } else { -2 })
}

/// Find where each Valorant match really began (`Match::offset_ms`).
fn place(matches: &mut [Match]) {
    // The logs can be tens of MB: each is read once, for all its matches.
    let mut read: Option<(PathBuf, String)> = None;
    let now = chrono::Utc::now().timestamp_millis();
    for m in matches.iter_mut().filter(|m| matches!(m.offset_ms, None | Some(-1)) && game_of(m) == "valorant") {
        // Later than this, the match was surely over: its log is the one still written then.
        let over = m.started_ms + m.length_ms;
        let file = valorant_log_at(over);
        if read.as_ref().map(|(f, _)| f) != file.as_ref() {
            read = file.and_then(|f| read_log(&f).map(|l| (f, l)));
        }
        let end = read.as_ref().and_then(|(_, log)| ended_in_log(log, &m.id));
        m.offset_ms = Some(looked(end.map(|e| e - over), over, now));
    }
}

/// When a match ended, by a Valorant log: the "Match Ended" after the match's id was named.
fn ended_in_log(log: &str, id: &str) -> Option<i64> {
    let rest = &log[log.rfind(&format!("[Match Load Times] MatchId: {id}"))?..];
    log_time(rest.lines().find(|l| l.contains("Match Ended: Completion State"))?)
}

/// A Valorant log line's time (they're UTC).
fn log_time(line: &str) -> Option<i64> {
    let t = chrono::NaiveDateTime::parse_from_str(line.get(1..24)?, "%Y.%m.%d-%H.%M.%S:%3f").ok()?;
    Some(t.and_utc().timestamp_millis())
}

/// The Valorant log that was being written at `at_ms`.
fn valorant_log_at(at_ms: i64) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("VALORANT").join("Saved").join("Logs");
    let mut logs: Vec<(i64, PathBuf)> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("ShooterGame") && e.file_name().to_string_lossy().ends_with(".log"))
        .filter_map(|e| {
            let t = e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
            Some((t, e.path()))
        })
        .collect();
    logs.sort();
    // The log that was being written then: the first one last changed after that moment.
    logs.into_iter().find(|(t, _)| *t >= at_ms).map(|(_, file)| file)
}

fn read_log(file: &Path) -> Option<String> {
    Some(String::from_utf8_lossy(&std::fs::read(file).ok()?).into_owned())
}

/// The server a Valorant log was playing on: its game servers' address names it
/// ("glz-na-1.na.a.pvp.net", "glz-latam-1.na.a.pvp.net", "glz-eu-1.eu.a.pvp.net").
pub fn region_in_log(log: &str) -> Option<String> {
    log.rmatch_indices("https://glz-").find_map(|(i, _)| {
        let r = log[i + 12..].split('-').next()?.to_lowercase();
        ["na", "eu", "ap", "kr", "br", "latam"].contains(&r.as_str()).then_some(r)
    })
}

/// The account in a Valorant log at `at_ms`: the last one named before then, else the first.
pub fn account_in_log(log: &str, at_ms: i64) -> Option<String> {
    let mut first = None;
    let mut last = None;
    for line in log.lines().filter(|l| l.contains("SubjectBase64=")) {
        let Some(id) = line.split("SubjectBase64=").nth(1).map(|r| r.split(|c: char| !(c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=')).next().unwrap_or("")).and_then(unbase64) else { continue };
        let t = log_time(line);
        first.get_or_insert_with(|| id.clone());
        if t.is_some_and(|t| t <= at_ms) {
            last = Some(id);
        }
    }
    last.or(first)
}

/// Base64 text → its bytes, or None if it isn't base64.
pub(crate) fn base64_bytes(b64: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for c in b64.bytes().take_while(|c| *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// Base64 text → a Riot id ("8-4-4-4-12" hex), or None if it isn't one.
fn unbase64(b64: &str) -> Option<String> {
    let id = String::from_utf8(base64_bytes(b64)?).ok()?.to_lowercase();
    let parts: Vec<&str> = id.split('-').collect();
    (parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12]) && id.chars().all(|c| c == '-' || c.is_ascii_hexdigit())).then_some(id)
}

fn load(file: &Path, owner: &str) -> Cache {
    let c: Cache = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if c.owner == owner { c } else { Cache { owner: owner.to_string(), users: c.users, vods: c.vods, ..Default::default() } }
}

/// A list kept for good. None: the file is there but can't be read, so it mustn't be written over.
pub(crate) fn kept<T: serde::de::DeserializeOwned>(file: &Path) -> Option<Vec<T>> {
    match std::fs::read(file) {
        Ok(b) => serde_json::from_slice(&b).ok(),
        Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then(Vec::new),
    }
}

pub(crate) fn save(file: &Path, c: &impl Serialize) {
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = file.with_extension("json.part");
    if serde_json::to_vec(c).ok().is_some_and(|b| std::fs::write(&tmp, b).is_ok()) {
        let _ = std::fs::rename(&tmp, file);
    }
}

pub fn cache_file(dir: &Path) -> PathBuf {
    dir.join("streamers.json")
}

/// Full Valorant matches kept (about 8 KB each): years of them, and still quick to read.
const MATCHES_KEPT: usize = 1000;

/// One of your Valorant matches, for the Stats page. Kept on their own: the matches
/// themselves are only kept for the last MATCHES_KEPT.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stat {
    pub id: String,
    /// The Riot ID in Settings then ("name#tag"); another one has its own stats
    pub owner: String,
    pub started_ms: i64,
    pub ended_ms: i64,
    pub map: String,
    /// "" when not known
    pub mode: String,
    pub agent: String,
    pub kda: [u32; 3],
    pub hs: Option<u32>,
    /// Combat score for the whole match
    pub score: u32,
    pub won: u32,
    pub lost: u32,
}

/// None for a match without two teams, rounds or your numbers.
fn stat_of(m: &Match, who: &Who) -> Option<Stat> {
    let me = who.me_in(m);
    let p = m.players.iter().find(|p| key_of(&p.name, &p.tag) == me)?;
    let t = m.teams.iter().find(|t| t.team == p.team)?;
    if m.teams.len() != 2 || t.won + t.lost == 0 || m.mode.contains("Deathmatch") || m.mode == "Escalation" {
        return None;
    }
    Some(Stat {
        id: m.id.clone(),
        owner: who.me(),
        started_ms: m.started_ms,
        ended_ms: m.started_ms + m.late_ms().unwrap_or(0) + m.length_ms,
        map: m.map.clone(),
        mode: m.mode.clone(),
        agent: p.agent.clone(),
        kda: p.kda?,
        hs: p.hs,
        score: p.score?,
        won: t.won,
        lost: t.lost,
    })
}

/// Add these matches to the kept stats, and give back all of yours, newest first.
fn keep_stats(dir: &Path, who: &Who, matches: &[Match]) -> Vec<Stat> {
    let file = dir.join("valorant_stats.json");
    let kept: Option<Vec<Stat>> = kept(&file);
    let writable = kept.is_some();
    let mut all = kept.unwrap_or_default();
    let mut changed = false;
    for s in matches.iter().filter_map(|m| stat_of(m, who)) {
        match all.iter_mut().find(|x| x.id == s.id && x.owner == s.owner) {
            Some(x) if *x == s => continue,
            Some(x) => *x = s,
            None => all.push(s),
        }
        changed = true;
    }
    if changed && writable {
        save(&file, &all);
    }
    all.retain(|s| s.owner == who.me());
    all.sort_by_key(|s| std::cmp::Reverse(s.started_ms));
    all
}

/// Your Valorant matches for the Stats page, from what's already known (no network).
pub fn stats(dir: &Path, who: &Who) -> Vec<Stat> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    keep_stats(dir, who, &load(&cache_file(dir), &who.owner()).matches)
}

/// Bring the matches up to date for a clip ending at `end_ms` (one page; older clips
/// up to six pages back), then check the match's players on Twitch.
fn fill(c: &mut Cache, who: &Who, secrets: &Path, start_ms: i64, end_ms: i64, henrik: bool, links: &Links) -> Result<(), String> {
    // Whoever was signed in to Valorant then (an alt too), if its logs still say.
    let account = if henrik { valorant_account_at(start_ms) } else { None };
    // Its server, else the region in Settings.
    let region = account.as_ref().map(|(_, r)| r.clone()).filter(|r| !r.is_empty()).unwrap_or_else(|| who.region.clone());
    if account.is_none() && who.name.is_empty() {
        return Err("Hindsight couldn't tell which Valorant account played this clip (Valorant's logs only go back about ten games). Add your Riot ID in Settings → Connections → Match stats for older clips.".into());
    }
    let newest = c.matches.iter().map(|m| m.started_ms + m.length_ms).max().unwrap_or(0);
    if henrik && match_of(&c.matches, start_ms, end_ms).is_none() && (end_ms > newest || c.fetched_ms < now_ms() - 60_000) {
        for page in 0..6 {
            let got = match &account {
                Some((id, _)) => henrik_matches_of(&who.key, &region, id, page * 10)?,
                None => henrik_matches(&who.key, &region, &who.name, &who.tag, page * 10)?,
            };
            // You in these matches, when it's another account than the Riot ID in Settings.
            let got = got.into_iter().map(|mut m| {
                m.region = region.clone();
                if let Some((id, _)) = &account {
                    let me = m.players.iter().find(|p| p.puuid == *id).map(|p| key_of(&p.name, &p.tag)).unwrap_or_default();
                    if me != who.me() {
                        m.me = me;
                    }
                }
                m
            }).collect::<Vec<_>>();
            let oldest = got.iter().map(|m| m.started_ms).min();
            for m in got {
                if !c.matches.iter().any(|x| x.id == m.id) {
                    c.matches.push(m);
                }
            }
            c.fetched_ms = now_ms();
            if match_of(&c.matches, start_ms, end_ms).is_some() || oldest.is_none_or(|o| o <= start_ms) {
                break;
            }
        }
        c.matches.sort_by_key(|m| std::cmp::Reverse(m.started_ms));
    }
    let Some(m) = match_of(&c.matches, start_ms, end_ms).cloned() else { return Ok(()) };
    check_twitch(c, &m, &who.me_in(&m), secrets, start_ms, links)
}

/// Ask Twitch about a match's players: which names are channels, and those channels'
/// saved broadcasts (kept, so a match asks once).
fn check_twitch(c: &mut Cache, m: &Match, me: &str, secrets: &Path, start_ms: i64, links: &Links) -> Result<(), String> {
    // Kick first, and on its own: it never stops Twitch, and Twitch never stops it.
    check_kick(c, m, me, start_ms, links);
    check_twitch_only(c, m, me, secrets, start_ms, links)
}

fn check_twitch_only(c: &mut Cache, m: &Match, me: &str, secrets: &Path, start_ms: i64, links: &Links) -> Result<(), String> {
    if !signed_in(secrets) || TWITCH_CLIENT_ID.is_empty() {
        return Ok(());
    }
    let game = game_of(m);
    let others: Vec<&Player> = m.players.iter().filter(|p| key_of(&p.name, &p.tag) != *me).collect();
    let names = |c: &Cache| -> Vec<String> {
        let mut v: Vec<String> = others.iter().flat_map(|p| candidates(game, p, &known(c, links))).map(|(l, _)| l).collect();
        v.sort();
        v.dedup();
        v
    };
    let ask: Vec<String> = names(c).into_iter().filter(|l| c.users.get(l).is_none_or(|(t, _)| *t < now_ms() - USER_TTL_MS)).collect();
    for chunk in ask.chunks(100) {
        let q = chunk.iter().map(|l| format!("login={l}")).collect::<Vec<_>>().join("&");
        let body = helix(secrets, &format!("users?{q}"))?;
        let mut seen: BTreeMap<String, TwitchUser> = BTreeMap::new();
        for u in body["data"].as_array().into_iter().flatten() {
            let user = TwitchUser { id: s(u, &["id"]), login: s(u, &["login"]), display: s(u, &["display_name"]), lang: String::new() };
            seen.insert(user.login.clone(), user);
        }
        for l in chunk {
            c.users.insert(l.clone(), (now_ms(), seen.remove(l)));
        }
    }
    // Players with no channel under their name (or its variants), and no link: Twitch's
    // channel search for similar names that stream this game. Once a week per name.
    for p in &others {
        let has_channel = candidates(game, p, &known(c, links)).iter().any(|(l, _)| c.users.get(l).is_some_and(|(_, u)| u.is_some()));
        let key = search_key(game, &p.name);
        if has_channel || links.links.contains_key(&player_key(game, p)) || norm(&p.name).len() < 4 || c.searched.get(&key).is_some_and(|(t, _)| *t > now_ms() - USER_TTL_MS) {
            continue;
        }
        let body = helix(secrets, &format!("search/channels?{}", form_body(&[("query", p.name.trim()), ("first", "20")])))?;
        let mut found_logins = Vec::new();
        for ch in body["data"].as_array().into_iter().flatten() {
            let login = s(ch, &["broadcaster_login"]);
            let lang = s(ch, &["broadcaster_language"]);
            // Someone streaming in a language your server's players don't speak isn't in your match.
            if found_logins.len() < 5 && (similar(&p.name, &login) || loosely_similar(&p.name, &login)) && plays(&s(ch, &["game_name"]), game) && (game != "valorant" || speaks(if m.region.is_empty() { region_of(&c.owner) } else { &m.region }, &lang)) {
                c.users.insert(login.clone(), (now_ms(), Some(TwitchUser { id: s(ch, &["id"]), login: login.clone(), display: s(ch, &["display_name"]), lang: lang.clone() })));
                found_logins.push(login);
            }
        }
        c.searched.insert(key, (now_ms(), found_logins));
    }
    let logins = names(c);
    let recent = m.started_ms > now_ms() - 2 * 24 * 3600 * 1000;
    let mut due: Vec<String> = Vec::new();
    for l in &logins {
        let Some((_, Some(u))) = c.users.get(l).cloned() else { continue };
        let have = c.vods.get(&u.id);
        let covered = have.is_some_and(|(_, v)| vod_at(v, start_ms).is_some());
        let fresh = have.is_some_and(|(t, _)| !recent || *t > now_ms() - VOD_TTL_MS || *t > m.started_ms + m.length_ms + 6 * 3600 * 1000);
        // Saved before broadcasts kept their language and title: ask once more, so they can be checked.
        let old = have.is_some_and(|(_, v)| !v.is_empty() && (v.iter().all(|x| x.lang.is_empty()) || v.iter().all(|x| x.title.is_empty())));
        if (covered || fresh) && !old {
            continue;
        }
        due.push(u.id);
    }
    // Twitch's past broadcasts don't say the game, so ask what each channel plays or last played.
    let mut playing: BTreeMap<String, String> = BTreeMap::new();
    for chunk in due.chunks(100) {
        let q = chunk.iter().map(|id| format!("broadcaster_id={id}")).collect::<Vec<_>>().join("&");
        let body = helix(secrets, &format!("channels?{q}"))?;
        playing.extend(body["data"].as_array().into_iter().flatten().map(|ch| (s(ch, &["broadcaster_id"]), s(ch, &["game_name"]))));
    }
    for id in due {
        let body = helix(secrets, &format!("videos?user_id={id}&type=archive&first=100"))?;
        let mut vods = parse_vods(&body);
        let before = c.vods.get(&id).map(|(_, v)| v.as_slice()).unwrap_or_default();
        for v in &mut vods {
            // Once seen playing this game, a broadcast stays so whatever the channel plays next.
            let was = before.iter().find(|b| b.id == v.id && plays(&b.category, game)).map(|b| b.category.clone());
            v.category = was.or_else(|| playing.get(&id).cloned()).unwrap_or_default();
        }
        c.vods.insert(id, (now_ms(), vods));
    }
    Ok(())
}

/// The streamers in the match of the clip from `start_ms` to `end_ms`. With `network`
/// (and no game running) it asks HenrikDev and Twitch for what isn't known yet;
/// without, it answers from what is. None: no match found for the clip.
/// How the "a game is open, so not looked up yet" message starts (the Studio watches for it).
const WAITING: &str = "Hindsight looks this match up ";

/// The open game lookups wait for, so they never cost FPS. Not Valorant while it's in its menus.
pub fn waiting_for() -> Option<String> {
    crate::games::running_game().filter(|g| !(g.eq_ignore_ascii_case("valorant") && crate::valorant_live::in_menus()))
}

pub fn waiting_text(game: &str) -> String {
    let when = if game.eq_ignore_ascii_case("valorant") { format!("when you're back in {game}'s menus") } else { format!("after you close {game}") };
    format!("{WAITING}{when}, so it never costs you FPS. It'll show up here then.")
}

/// A whole match, for opening it on the Stats page: everyone in it and its rounds, with
/// no clip and nobody looked up on Twitch.
fn whole(m: &Match, me: &str) -> Found {
    let c = Cache::default();
    let mut f = found(m, me, m.started_ms, m.started_ms, &known(&c, &Links::default()));
    f.round = None;
    f
}

const SIEGE_BOARDS: &str = "siege_boards.json";

/// A Siege match's scoreboard, kept for good: Siege clears its old replays away.
#[derive(Serialize, Deserialize)]
struct Board {
    id: String,
    /// A Found; null when the replay couldn't be read
    board: Value,
}

fn siege_board(dir: &Path, replays: &[crate::siege_replay::Saved], saved: &crate::siege_replay::Saved, read: bool) -> Option<Found> {
    let rounds = siege_rounds(dir, replays, saved, read);
    let (m, me) = crate::siege_replay::as_match(saved, &rounds.last()?.1);
    let mut f = whole(&m, &me);
    siege_lobby(&mut f, Path::new(""), &rounds);
    Some(f)
}

/// Keep the scoreboard of each Siege match that's over (`id` is in siege_matches.json), until `stop`.
pub fn keep_siege_boards(dir: &Path, replays: &[crate::siege_replay::Saved], stop: impl Fn() -> bool) {
    let file = dir.join(SIEGE_BOARDS);
    let Some(mut all) = kept::<Board>(&file) else { return };
    let over: HashSet<String> = crate::stats::siege(dir).into_iter().map(|r| r.id).collect();
    for m in replays.iter().rev() {
        if stop() {
            return;
        }
        if !over.contains(&m.name) || all.iter().any(|b| b.id == m.name) {
            continue;
        }
        let board = siege_board(dir, replays, m, true).and_then(|f| serde_json::to_value(f).ok()).unwrap_or_default();
        all.push(Board { id: m.name.clone(), board });
        save(&file, &all);
    }
}

/// One match of the Stats page opened: its Found, from what's kept on this PC (no network).
/// None: only your own numbers are known.
pub fn board(dir: &Path, who: &Who, game: &str, id: &str) -> Option<Value> {
    let f = match game {
        "valorant" => {
            let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let c = load(&cache_file(dir), &who.owner());
            let m = c.matches.iter().find(|m| m.id == id)?;
            whole(m, &who.me_in(m))
        }
        "league" => {
            let games = crate::league_live::saved(dir);
            let g = games.iter().find(|g| g.m.id == id)?;
            whole(&g.m, &g.me)
        }
        "siege" => {
            if let Some(b) = kept::<Board>(&dir.join(SIEGE_BOARDS)).unwrap_or_default().into_iter().find(|b| b.id == id) {
                return Some(b.board).filter(|b| !b.is_null());
            }
            let replays = crate::siege_replay::saved(&crate::siege_replay::replay_dirs());
            siege_board(dir, &replays, replays.iter().find(|r| r.name == id)?, false)?
        }
        _ => return None,
    };
    serde_json::to_value(f).ok()
}

pub fn for_clip(dir: &Path, secrets: &Path, who: &Who, start_ms: i64, end_ms: i64, network: bool) -> Result<Option<Found>, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = cache_file(dir);
    let mut c = load(&file, &who.owner());
    let links = load_links(dir);
    let mut err = None;
    if network && !waiting_for().is_some() {
        if let Err(e) = fill(&mut c, who, secrets, start_ms, end_ms, true, &links) {
            err = Some(e);
        }
        place(&mut c.matches);
        keep_stats(dir, who, &c.matches);
        c.matches.truncate(MATCHES_KEPT);
        save(&file, &c);
    }
    let Some(m) = match_of(&c.matches, start_ms, end_ms) else {
        return match err {
            Some(e) => Err(e),
            None => Ok(None),
        };
    };
    let mut f = found(m, &who.me_in(m), start_ms, end_ms, &known(&c, &links));
    f.twitch_needed = !signed_in(secrets) || TWITCH_CLIENT_ID.is_empty();
    if let Some(e) = err
        && f.streamers.is_empty()
    {
        return Err(e);
    }
    Ok(Some(f))
}

/// Check several clips at once (the clip lists): the match list once, then Twitch for
/// each match not checked yet. Stops at the first error (and says it). Nothing while a
/// game is running.
pub fn refresh(dir: &Path, secrets: &Path, who: &Who, clips: &[(i64, i64)]) -> Result<(), String> {
    if clips.is_empty() || waiting_for().is_some() {
        return Ok(());
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = cache_file(dir);
    let mut c = load(&file, &who.owner());
    let links = load_links(dir);
    // The newest clip asks HenrikDev (one page covers your last 10 matches).
    let newest = clips.iter().max_by_key(|(_, e)| *e).copied().unwrap_or_default();
    let mut r = fill(&mut c, who, secrets, newest.0, newest.1, true, &links);
    let mut done: Vec<String> = Vec::new();
    for (a, b) in clips {
        if r.is_err() {
            break;
        }
        let Some(id) = match_of(&c.matches, *a, *b).map(|m| m.id.clone()) else { continue };
        if done.contains(&id) {
            continue;
        }
        done.push(id);
        r = fill(&mut c, who, secrets, *a, *b, false, &links);
    }
    place(&mut c.matches);
    keep_stats(dir, who, &c.matches);
    c.matches.truncate(MATCHES_KEPT);
    save(&file, &c);
    r
}

// ---------- Kick ----------
//
// Kick's public API has no past broadcasts, so this asks kick.com's own channel pages
// (no sign-in), the way its site does. It's unofficial: if Kick stops answering or
// changes it, Kick is skipped quietly and Twitch carries on as before.

static KICK: AtomicBool = AtomicBool::new(true);

/// Settings → Streamers → "Check Kick too".
pub fn set_kick(on: bool) {
    KICK.store(on, Ordering::Relaxed);
}

fn kick_on() -> bool {
    KICK.load(Ordering::Relaxed)
}

/// Kick entries share the cache with Twitch's, under keys starting with this.
const KICK_KEY: &str = "kick:";

/// The Kick addresses a channel name could be: Kick has channels with underscores and
/// others with dashes for them (ice_poseidon and ice-poseidon are different people).
pub fn kick_slugs(login: &str) -> Vec<String> {
    let mut v = vec![login.to_string()];
    if login.contains('_') {
        v.push(login.replace('_', "-"));
    }
    v
}

/// A player's possible Kick channels: their game name and its variants (not Twitch's
/// search guesses, and not your links, which are to Twitch channels).
fn kick_candidates(game: &str, p: &Player, k: &Known) -> Vec<(String, How)> {
    let mut out: Vec<(String, How)> = Vec::new();
    for (l, how) in candidates(game, p, k) {
        if matches!(how, How::Same | How::Stripped) {
            for slug in kick_slugs(&l) {
                if !out.iter().any(|(x, _)| *x == slug) {
                    out.push((slug, how));
                }
            }
        }
    }
    out
}

/// Kick's time ("2026-12-13 19:07:57", UTC) in ms.
fn kick_ms(t: &str) -> Option<i64> {
    chrono::NaiveDateTime::parse_from_str(t.trim(), "%Y-%m-%d %H:%M:%S").ok().map(|d| d.and_utc().timestamp_millis())
}

/// A channel's past broadcasts from kick.com/api/v2/channels/{slug}/videos.
pub fn parse_kick_vods(body: &Value) -> Vec<Vod> {
    body.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| {
                    let id = s(v, &["video", "uuid"]);
                    let duration_s = v["duration"].as_i64()? / 1000;
                    let category = v["categories"].as_array().and_then(|c| c.first()).map(|c| s(c, &["name"])).unwrap_or_default();
                    (!id.is_empty() && duration_s > 0).then_some(Vod { id, created_ms: kick_ms(&s(v, &["start_time"]))?, duration_s, category, title: String::new(), lang: String::new() })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn kick_link(slug: &str, uuid: &str, offset_s: i64) -> String {
    format!("https://kick.com/{slug}/videos/{uuid}?t={}", offset_s.max(0))
}

/// A player's Kick broadcast at `at`, if one of their possible channels was streaming
/// this game then. The game has to match: a Kick channel with the same name as a
/// player is often someone else.
fn kick_hit(game: &str, p: &Player, kn: &Known, at: i64) -> Option<(TwitchUser, String, How, &'static str)> {
    if !kick_on() {
        return None;
    }
    kick_candidates(game, p, kn).into_iter().find_map(|(slug, how)| {
        let key = format!("{KICK_KEY}{slug}");
        let user = kn.users.get(&key).and_then(|(_, u)| u.clone())?;
        let (v, o) = kn.vods.get(&key).and_then(|(_, v)| vod_at(v, at))?;
        plays(&v.category, game).then(|| (user, kick_link(&slug, &v.id, o), how, "kick"))
    })
}

/// Ask Kick about a match's players: which names are channels, and their past
/// broadcasts (kept, like Twitch's). Errors are skipped: Kick is a bonus.
fn check_kick(c: &mut Cache, m: &Match, me: &str, start_ms: i64, links: &Links) {
    if !kick_on() {
        return;
    }
    let game = game_of(m);
    let mut slugs: Vec<String> =
        m.players.iter().filter(|p| key_of(&p.name, &p.tag) != *me).flat_map(|p| kick_candidates(game, p, &known(c, links))).map(|(l, _)| l).collect();
    slugs.sort();
    slugs.dedup();
    let recent = m.started_ms > now_ms() - 2 * 24 * 3600 * 1000;
    let Ok(http) = client() else { return };
    let mut asked = 0;
    for slug in slugs {
        let key = format!("{KICK_KEY}{slug}");
        let known_user = c.users.get(&key).cloned();
        if known_user.as_ref().is_some_and(|(t, u)| u.is_none() && *t > now_ms() - USER_TTL_MS) {
            continue; // no such channel, asked this week
        }
        if known_user.as_ref().is_some_and(|(_, u)| u.is_some()) {
            let have = c.vods.get(&key);
            let covered = have.is_some_and(|(_, v)| vod_at(v, start_ms).is_some());
            let fresh = have.is_some_and(|(t, _)| !recent || *t > now_ms() - VOD_TTL_MS || *t > m.started_ms + m.length_ms + 6 * 3600 * 1000);
            if covered || fresh {
                continue;
            }
        }
        if asked > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        asked += 1;
        let get = |path: String| http.get(format!("https://kick.com/api/v2/channels/{path}")).header("Accept", "application/json").send();
        let Ok(r) = get(format!("{slug}/videos")) else { return };
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            c.users.insert(key, (now_ms(), None));
            continue;
        }
        if !r.status().is_success() {
            return; // busy, blocked or changed: try again another time
        }
        let Ok(body) = r.json::<Value>() else { return };
        let vods = parse_kick_vods(&body);
        // Their name as they write it, asked once.
        let display = match known_user.and_then(|(_, u)| u) {
            Some(u) => u.display,
            None => get(slug.clone()).ok().and_then(|r| r.json::<Value>().ok()).map(|b| s(&b, &["user", "username"])).filter(|n| !n.is_empty()).unwrap_or_else(|| slug.clone()),
        };
        c.users.insert(key.clone(), (now_ms(), Some(TwitchUser { id: key.clone(), login: slug.clone(), display, lang: String::new() })));
        c.vods.insert(key, (now_ms(), vods));
    }
}

// ---------- Rainbow Six Siege: the match from its replays on this PC ----------

/// The streamer finder's file as it is (Siege uses its Twitch answers, not its Valorant matches).
fn load_shared(file: &Path) -> Cache {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The streamers in a Siege clip's match, from Siege's replays (see siege_replay). With
/// `network` (and no game running) it asks Twitch about players not checked yet.
/// None: no saved replay covers the clip.
pub fn siege_for_clip(dir: &Path, secrets: &Path, replays: &[crate::siege_replay::Saved], start_ms: i64, end_ms: i64, network: bool) -> Result<Option<Found>, String> {
    let Some((saved, file)) = crate::siege_replay::round_for(replays, start_ms, end_ms) else { return Ok(None) };
    let Some(round) = crate::siege_replay::read_header(file) else { return Ok(None) };
    let (mut m, me) = crate::siege_replay::as_match(saved, &round);
    let online = network && !waiting_for().is_some();
    // Every round (and its kills, read once and kept) before the lock: reading kills takes seconds.
    let rounds = siege_rounds(dir, replays, saved, online);
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_file(dir);
    let mut c = load_shared(&path);
    let links = load_links(dir);
    let mut err = None;
    if online {
        err = check_twitch(&mut c, &m, &me, secrets, start_ms, &links).err();
        save(&path, &c);
    }
    // The kills whose time is known, so the clip's own can be marked.
    m.kills = rounds
        .iter()
        .flat_map(|(_, h, k)| {
            let start = h.start_ms;
            k.iter().flatten().filter_map(move |k| Some(Kill { at_ms: start? + k.at_ms?, killer: key_of(&k.killer, ""), victim: key_of(&k.victim, ""), round: None }))
        })
        .collect();
    let mut f = found(&m, &me, start_ms, end_ms, &known(&c, &links));
    siege_lobby(&mut f, file, &rounds);
    f.twitch_needed = !signed_in(secrets) || TWITCH_CLIENT_ID.is_empty();
    if let Some(e) = err
        && f.streamers.is_empty()
    {
        return Err(e);
    }
    Ok(Some(f))
}

/// A Siege match's rounds, in order: the file, its header, and its kills if known. Kills are
/// read from the replay only when `read` (seconds of work, so never while a game runs),
/// then kept in siege_kills.json (for the replays still on this PC).
fn siege_rounds(dir: &Path, replays: &[crate::siege_replay::Saved], saved: &crate::siege_replay::Saved, read: bool) -> Vec<(PathBuf, crate::siege_replay::Round, Option<Vec<crate::siege_replay::Kill>>)> {
    use crate::siege_replay::{Kill, kills_in, read_header, round_data};
    // "2": kept again since kills have a time and headshots are shown.
    let file = dir.join("siege_kills2.json");
    let _ = std::fs::remove_file(dir.join("siege_kills.json"));
    let mut kept: BTreeMap<String, Vec<Kill>> = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let key = |p: &Path| format!("{}/{}", saved.name, p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let mut changed = false;
    let mut out = Vec::new();
    for (p, _) in &saved.rounds {
        let Some(h) = read_header(p) else { continue };
        let k = key(p);
        if read
            && !kept.contains_key(&k)
            && let Some(d) = round_data(p)
        {
            kept.insert(k.clone(), kills_in(&d));
            changed = true;
        }
        out.push((p.clone(), h, kept.get(&k).cloned()));
    }
    if changed {
        kept.retain(|k, _| replays.iter().any(|s| k.starts_with(&format!("{}/", s.name))));
        let tmp = file.with_extension("json.part");
        if serde_json::to_vec(&kept).ok().is_some_and(|b| std::fs::write(&tmp, b).is_ok()) {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
    out
}

/// A Siege lobby's rounds, score, each player's operator per round and, once every round's
/// kills are known, who died when and everyone's kills and deaths.
fn siege_lobby(f: &mut Found, clip_round: &Path, rounds: &[(PathBuf, crate::siege_replay::Round, Option<Vec<crate::siege_replay::Kill>>)]) {
    // Your team in a round: the team of whoever recorded it.
    let mine = |h: &crate::siege_replay::Round| -> Option<usize> { h.players.iter().find(|p| p.id == h.recorder)?.team.parse().ok().filter(|t: &usize| *t < 2) };
    f.round = rounds.iter().position(|(p, _, _)| p == clip_round);
    f.rounds = rounds
        .iter()
        .map(|(_, h, _)| RoundResult { won: mine(h).and_then(|t| Some(h.after[t]? > h.before[t].unwrap_or(0))), overtime: h.overtime > 0 })
        .collect();
    if let Some((_, h, _)) = rounds.iter().rev().find(|(_, h, _)| h.after.iter().all(Option::is_some))
        && let Some(t) = mine(h)
    {
        f.score = Some([h.after[t].unwrap_or(0), h.after[1 - t].unwrap_or(0)]);
    }
    // Kills count only when every round's are known and the replays had some (a format
    // Siege changed reads as none: no numbers then, rather than wrong ones).
    let kills: Option<Vec<&Vec<crate::siege_replay::Kill>>> = rounds.iter().map(|(_, _, k)| k.as_ref()).collect();
    let kills = kills.filter(|k| k.iter().any(|r| !r.is_empty()));
    for l in &mut f.lobby {
        l.ops = rounds.iter().map(|(_, h, _)| h.players.iter().find(|p| p.name == l.name).map(|p| p.operator.clone()).unwrap_or_default()).collect();
        if let Some(k) = &kills {
            l.died = k.iter().map(|r| r.iter().any(|x| x.victim == l.name)).collect();
            let got = k.iter().flat_map(|r| r.iter()).filter(|x| x.killer == l.name).count() as u32;
            l.kd = Some([got, l.died.iter().filter(|d| **d).count() as u32]);
            let heads = k.iter().flat_map(|r| r.iter()).filter(|x| x.killer == l.name && x.headshot).count() as u32;
            l.hs = (got > 0).then(|| (heads * 100 + got / 2) / got);
            l.firsts = Some(k.iter().filter(|r| r.first().is_some_and(|x| x.killer == l.name)).count() as u32);
        }
    }
    f.lobby.sort_by_key(|l| (!l.ally, !l.me, std::cmp::Reverse(l.kd.map(|k| k[0]).unwrap_or(0))));
}

/// Siege clips (start, end) checked on Twitch, a match once, for the clip lists' badges.
pub fn siege_refresh(dir: &Path, secrets: &Path, replays: &[crate::siege_replay::Saved], clips: &[(i64, i64)]) -> Result<(), String> {
    if clips.is_empty() || waiting_for().is_some() {
        return Ok(());
    }
    let mut done: Vec<String> = Vec::new();
    let mut todo = Vec::new();
    for (a, b) in clips {
        let Some((saved, file)) = crate::siege_replay::round_for(replays, *a, *b) else { continue };
        if done.contains(&saved.name) {
            continue;
        }
        done.push(saved.name.clone());
        if let Some(round) = crate::siege_replay::read_header(file) {
            todo.push((crate::siege_replay::as_match(saved, &round), *a));
        }
    }
    if todo.is_empty() {
        return Ok(());
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_file(dir);
    let mut c = load_shared(&path);
    let links = load_links(dir);
    let mut r = Ok(());
    for ((m, me), start) in &todo {
        r = check_twitch(&mut c, m, me, secrets, *start, &links);
        if r.is_err() {
            break;
        }
    }
    save(&path, &c);
    r
}

/// For clip cards: the streamers' names per Siege clip, from what's already known (no network).
pub fn siege_badges(dir: &Path, replays: &[crate::siege_replay::Saved], clips: &[(String, i64, i64)]) -> BTreeMap<String, Vec<String>> {
    let mut rounds: BTreeMap<PathBuf, Option<(Match, String)>> = BTreeMap::new();
    let mut out = BTreeMap::new();
    let c = {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        load_shared(&cache_file(dir))
    };
    let links = load_links(dir);
    for (path, start, end) in clips {
        let Some((saved, file)) = crate::siege_replay::round_for(replays, *start, *end) else { continue };
        let got = rounds.entry(file.to_path_buf()).or_insert_with(|| crate::siege_replay::read_header(file).map(|r| crate::siege_replay::as_match(saved, &r)));
        let Some((m, me)) = got else { continue };
        let f = found(m, me, *start, *end, &known(&c, &links));
        let names = f.badge();
        if !names.is_empty() {
            out.insert(path.clone(), names);
        }
    }
    out
}

/// The streamers in a League clip's game, from the games noted while League ran (see
/// league_live). With `network` (and no game running) it asks Twitch about players not
/// checked yet. None: no noted game covers the clip.
pub fn league_for_clip(dir: &Path, secrets: &Path, start_ms: i64, end_ms: i64, network: bool) -> Result<Option<Found>, String> {
    let games = crate::league_live::saved(dir);
    let Some(g) = crate::league_live::game_for(&games, start_ms, end_ms) else { return Ok(None) };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_file(dir);
    let mut c = load_shared(&path);
    let links = load_links(dir);
    let mut err = None;
    if network && !waiting_for().is_some() {
        err = check_twitch(&mut c, &g.m, &g.me, secrets, start_ms, &links).err();
        save(&path, &c);
    }
    let mut f = found(&g.m, &g.me, start_ms, end_ms, &known(&c, &links));
    f.twitch_needed = !signed_in(secrets) || TWITCH_CLIENT_ID.is_empty();
    if let Some(e) = err
        && f.streamers.is_empty()
    {
        return Err(e);
    }
    Ok(Some(f))
}

/// League clips (start, end) checked on Twitch, a game once, for the clip lists' badges.
pub fn league_refresh(dir: &Path, secrets: &Path, clips: &[(i64, i64)]) -> Result<(), String> {
    if clips.is_empty() || waiting_for().is_some() {
        return Ok(());
    }
    let games = crate::league_live::saved(dir);
    let mut todo: Vec<(&crate::league_live::Saved, i64)> = Vec::new();
    for (a, b) in clips {
        let Some(g) = crate::league_live::game_for(&games, *a, *b) else { continue };
        if !todo.iter().any(|(t, _)| t.m.id == g.m.id) {
            todo.push((g, *a));
        }
    }
    if todo.is_empty() {
        return Ok(());
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_file(dir);
    let mut c = load_shared(&path);
    let links = load_links(dir);
    let mut r = Ok(());
    for (g, start) in &todo {
        r = check_twitch(&mut c, &g.m, &g.me, secrets, *start, &links);
        if r.is_err() {
            break;
        }
    }
    save(&path, &c);
    r
}

/// For clip cards: the streamers' names per League clip, from what's already known (no network).
pub fn league_badges(dir: &Path, clips: &[(String, i64, i64)]) -> BTreeMap<String, Vec<String>> {
    let games = crate::league_live::saved(dir);
    let mut out = BTreeMap::new();
    if games.is_empty() {
        return out;
    }
    let c = {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        load_shared(&cache_file(dir))
    };
    let links = load_links(dir);
    for (path, start, end) in clips {
        let Some(g) = crate::league_live::game_for(&games, *start, *end) else { continue };
        let f = found(&g.m, &g.me, *start, *end, &known(&c, &links));
        let names = f.badge();
        if !names.is_empty() {
            out.insert(path.clone(), names);
        }
    }
    out
}

/// For clip cards: the streamers' names per clip, from what's already known (no network).
pub fn badges(dir: &Path, who: &Who, clips: &[(String, i64, i64)]) -> BTreeMap<String, Vec<String>> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let c = load(&cache_file(dir), &who.owner());
    let links = load_links(dir);
    clips
        .iter()
        .filter_map(|(path, start, end)| {
            let m = match_of(&c.matches, *start, *end)?;
            let f = found(m, &who.me_in(m), *start, *end, &known(&c, &links));
            let names = f.badge();
            (!names.is_empty()).then(|| (path.clone(), names))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample's match, its start already found.
    fn sample_matches() -> Vec<Match> {
        let mut m = parse_matches(&sample());
        m[0].offset_ms = Some(0);
        m
    }

    #[test]
    fn valorant_kills_are_placed_by_its_log() {
        let mut m = parse_matches(&sample()).remove(0);
        let t = m.started_ms;
        let line = |ms: i64, s: &str| format!("[{}][  1]{s}\n", chrono::DateTime::from_timestamp_millis(ms).unwrap().format("%Y.%m.%d-%H.%M.%S:%3f"));
        let log = [
            line(t - 60_000, "LogShooterGameState: Match Ended: Completion State: 'Completed'."),
            line(t + 80_000, "LogLoadTimeMetrics: Display: [Match Load Times] MatchId: m1, LoadingScreenTime: 16.10"),
            line(t + m.length_ms + 70_000, "LogShooterGameState: Match Ended: Completion State: 'Completed'."),
        ]
        .concat();
        assert_eq!(ended_in_log(&log, "m1"), Some(t + m.length_ms + 70_000));
        assert_eq!(ended_in_log(&log, "m2"), None);
        // Found; not in the log yet: again later; still not a day after: never.
        assert_eq!([looked(Some(70_000), t, t), looked(None, t, t + 60_000), looked(None, t, t + 90_000_000)], [70_000, -1, -2]);
        let none = BTreeMap::new();
        let k = &Known { users: &none, vods: &BTreeMap::new(), searched: &BTreeMap::new(), links: &Links::default(), region: "" };
        // Your kill at 600 s of the match was 670 s after the queue popped.
        let (a, b) = (t + 660_000, t + 690_000);
        assert!(found(&m, "me here#na1", a, b, k).moments.is_empty(), "not known: not shown");
        m.offset_ms = Some(-1);
        assert!(found(&m, "me here#na1", a, b, k).moments.is_empty());
        m.offset_ms = Some(70_000);
        let f = found(&m, "me here#na1", a, b, k);
        assert_eq!(f.moments.iter().map(|x| (x.at, x.kill)).collect::<Vec<_>>(), [(10.0, true)]);
        assert!(f.lobby.iter().any(|l| l.ally) && f.score.is_some());
        // Deathmatch: everyone has a team of their own, so nobody's on yours.
        for (i, p) in m.players.iter_mut().enumerate() {
            p.team = i.to_string();
        }
        let mut third = m.players[0].clone();
        (third.name, third.team) = ("Third".into(), "x".into());
        m.players.push(third);
        let f = found(&m, "me here#na1", a, b, k);
        assert!(f.score.is_none() && f.rounds.is_empty() && f.lobby.iter().all(|l| !l.ally && l.acs.is_none() && l.firsts.is_none()));
        assert_eq!(f.moments.len(), 1);
    }

    /// Where this PC's logs put your saved Valorant matches (ignored: needs them). No names.
    #[test]
    #[ignore]
    fn live_places() {
        let file = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("com.rewind.app").join("streamers.json");
        let mut c: Cache = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let t = std::time::Instant::now();
        place(&mut c.matches);
        let known: Vec<i64> = c.matches.iter().filter_map(|m| m.offset_ms.filter(|o| *o >= 0)).collect();
        println!("{} of {} placed in {} ms: {known:?}", known.len(), c.matches.len(), t.elapsed().as_millis());
        assert!(!known.is_empty());
    }

    /// Your kills and deaths in one saved Valorant clip, to hold against its video (ignored:
    /// needs its match here). MATCH: the match's id, CLIP: the clip's start,end in ms. No names.
    #[test]
    #[ignore]
    fn live_valorant_moments() {
        let file = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("com.rewind.app").join("streamers.json");
        let mut c: Cache = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let id = std::env::var("MATCH").expect("MATCH");
        let span: Vec<i64> = std::env::var("CLIP").expect("CLIP").split(',').map(|x| x.parse().unwrap()).collect();
        c.matches.retain(|m| m.id == id);
        place(&mut c.matches);
        let m = &c.matches[0];
        let late = m.late_ms().expect("placed by Valorant's log");
        println!("late {late} ms");
        let me = c.owner.rsplit_once('@').expect("your Riot ID").0.to_lowercase();
        for x in moments(m, &me, span[0] - late, span[1] - late) {
            println!("{} {:.1}", if x.kill { "kill" } else { "death" }, x.at);
        }
    }

    fn sample() -> Value {
        serde_json::json!({"status": 200, "data": [{
            "metadata": {"match_id": "m1", "map": {"id": "x", "name": "Ascent"}, "started_at": "2026-12-04T10:00:00.000Z", "game_length_in_ms": 1800000},
            "players": [
                {"puuid": "a", "name": "Me Here", "tag": "NA1", "team_id": "Red", "agent": {"id": "1", "name": "Jett"}, "stats": {"score": 5000, "kills": 21, "deaths": 12, "assists": 4, "headshots": 10, "bodyshots": 28, "legshots": 2}},
                {"puuid": "b", "name": "tarik", "tag": "1337", "team_id": "Blue", "agent": {"id": "2", "name": "Sova"}, "stats": {"kills": 18, "deaths": 13, "assists": 2}},
                {"puuid": "c", "name": "kyedae", "tag": "AAA", "team_id": "Red", "agent": {"id": "3", "name": "Sage"}, "stats": {"kills": 9, "deaths": 14}},
                {"puuid": "d", "name": "Some One", "tag": "123", "team_id": "Blue", "agent": {"id": "4", "name": "Omen"}}
            ],
            "teams": [{"team_id": "Red", "rounds": {"won": 13, "lost": 9}, "won": true}, {"team_id": "Blue", "rounds": {"won": 9, "lost": 13}, "won": false}],
            "kills": [
                {"time_in_match_in_ms": 600000, "killer": {"name": "Me Here", "tag": "NA1"}, "victim": {"name": "tarik", "tag": "1337"}, "round": 0},
                {"time_in_match_in_ms": 900000, "killer": {"name": "tarik", "tag": "1337"}, "victim": {"name": "Me Here", "tag": "NA1"}, "round": 1}
            ],
            "rounds": [{"id": 0, "winning_team": "Red"}, {"id": 1, "winning_team": "Blue"}]
        }]})
    }

    #[test]
    fn reads_a_match() {
        let m = sample_matches();
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].id.as_str(), m[0].map.as_str(), m[0].length_ms), ("m1", "Ascent", 1_800_000));
        assert_eq!(m[0].players.len(), 4);
        assert_eq!(m[0].players[1].agent, "Sova");
        assert_eq!(m[0].players[0].kda, Some([21, 12, 4]));
        assert_eq!(m[0].players[2].kda, None, "no assists given: none rather than a wrong number");
        assert_eq!((m[0].players[0].score, m[0].players[0].hs), (Some(5000), Some(25)));
        assert_eq!(m[0].players[1].hs, None, "no shot counts: no headshot percent");
        assert_eq!(m[0].teams, [TeamScore { team: "Red".into(), won: 13, lost: 9 }, TeamScore { team: "Blue".into(), won: 9, lost: 13 }]);
        assert_eq!(m[0].kills[0], Kill { at_ms: m[0].started_ms + 600_000, killer: "me here#na1".into(), victim: "tarik#1337".into(), round: Some(0) });
        assert_eq!(m[0].round_wins, ["Red", "Blue"]);
        // Nothing usable: nothing, not a crash.
        assert!(parse_matches(&serde_json::json!({"data": [{"metadata": {}}]})).is_empty());
        assert!(parse_matches(&Value::Null).is_empty());
    }

    #[test]
    fn stats_outlive_the_match_list() {
        let dir = std::env::temp_dir().join(format!("hindsight-stats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let who = |name: &str| Who { name: name.into(), tag: "NA1".into(), region: "na".into(), key: String::new() };
        let mut m = sample_matches();
        let got = keep_stats(&dir, &who("Me Here"), &m);
        assert_eq!((got.len(), got[0].won, got[0].lost, got[0].kda, got[0].score), (1, 13, 9, [21, 12, 4], 5000));
        // Gone from the match list, still in the stats; the same match isn't added twice.
        assert_eq!(keep_stats(&dir, &who("Me Here"), &[]), got);
        assert_eq!(keep_stats(&dir, &who("Me Here"), &m).len(), 1);
        assert!(keep_stats(&dir, &who("Someone"), &[]).is_empty(), "another Riot ID has its own");
        m[0].mode = "Team Deathmatch".into();
        assert_eq!(stat_of(&m[0], &who("Me Here")), None);
        // A damaged file isn't written over.
        std::fs::write(dir.join("valorant_stats.json"), "half").unwrap();
        m[0].mode = "Swiftplay".into();
        assert_eq!(keep_stats(&dir, &who("Me Here"), &m)[0].mode, "Swiftplay");
        assert_eq!(std::fs::read_to_string(dir.join("valorant_stats.json")).unwrap(), "half");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_match_opens_with_both_teams() {
        let dir = std::env::temp_dir().join(format!("hindsight-board-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let who = Who { name: "Me Here".into(), tag: "NA1".into(), region: "na".into(), key: String::new() };
        let m = sample_matches();
        save(&cache_file(&dir), &Cache { owner: who.owner(), matches: m.clone(), ..Default::default() });
        let b = board(&dir, &who, "valorant", &m[0].id).unwrap();
        assert_eq!((&b["score"], &b["round"]), (&serde_json::json!([13, 9]), &Value::Null));
        assert_eq!((b["lobby"].as_array().unwrap().len(), &b["lobby"][0]["me"]), (m[0].players.len(), &Value::Bool(true)));
        assert!(b["moments"].as_array().unwrap().is_empty() && b["streamers"].as_array().unwrap().is_empty());
        assert!(board(&dir, &who, "valorant", "gone").is_none() && board(&dir, &who, "tft", "x").is_none());
        // A kept Siege scoreboard outlives its replay; one that couldn't be read says so.
        save(&dir.join(SIEGE_BOARDS), &[Board { id: "a".into(), board: b.clone() }, Board { id: "b".into(), board: Value::Null }]);
        assert_eq!(board(&dir, &who, "siege", "a"), Some(b));
        assert_eq!(board(&dir, &who, "siege", "b"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Open every real match on the Stats page (names aren't printed; Siege's go in a copy).
    /// cargo test --lib streamers::tests::live_boards -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_boards() {
        let real = PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.rewind.app");
        let dir = std::env::temp_dir().join(format!("hindsight-boards-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["streamers.json", "league_games.json", "siege_matches.json", "siege_kills2.json"] {
            let _ = std::fs::copy(real.join(f), dir.join(f));
        }
        let owner = load_shared(&cache_file(&dir)).owner;
        let (riot, region) = owner.rsplit_once('@').unwrap();
        let (name, tag) = split_riot_id(riot).unwrap_or_default();
        let who = Who { name, tag, region: region.into(), key: String::new() };
        let from = std::time::Instant::now();
        let replays = crate::siege_replay::saved(&crate::siege_replay::replay_dirs());
        keep_siege_boards(&dir, &replays, || from.elapsed().as_secs() > 60);
        println!("siege boards kept in {:?}, {} bytes", from.elapsed(), std::fs::metadata(dir.join(SIEGE_BOARDS)).map_or(0, |m| m.len()));
        let ids: [(&str, Vec<String>); 3] = [
            ("valorant", stats(&dir, &who).into_iter().map(|s| s.id).collect()),
            ("league", crate::stats::league(&dir).into_iter().map(|r| r.id).collect()),
            ("siege", crate::stats::siege(&dir).into_iter().map(|r| r.id).collect()),
        ];
        for (game, ids) in ids {
            let from = std::time::Instant::now();
            let got: Vec<Value> = ids.iter().filter_map(|id| board(&dir, &who, game, id)).collect();
            let full = got.iter().filter(|b| b["lobby"].as_array().is_some_and(|l| l.len() >= 6 && l[0]["me"] == true)).count();
            let rounds = got.iter().filter(|b| b["rounds"].is_array()).count();
            println!("{game}: {} matches, {} open, {full} with everyone and you first, {rounds} with rounds, {:?} each", ids.len(), got.len(), from.elapsed() / ids.len().max(1) as u32);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Your moments in a real Siege clip, from this PC's replays (times in ms).
    /// CLIP=start,end cargo test --lib streamers::tests::live_siege_moments -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_siege_moments() {
        let span: Vec<i64> = std::env::var("CLIP").expect("CLIP").split(',').map(|x| x.parse().unwrap()).collect();
        let dir = std::env::temp_dir().join(format!("hindsight-siege-moments-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let replays = crate::siege_replay::saved(&crate::siege_replay::replay_dirs());
        let f = siege_for_clip(&dir, &dir.join("secrets.json"), &replays, span[0], span[1], true).unwrap().expect("its match");
        for m in &f.moments {
            println!("{:.1} s {} {} ({})", m.at, if m.kill { "killed" } else { "killed by" }, m.name, m.agent);
        }
        let me = f.lobby.iter().find(|l| l.me).unwrap();
        println!("round {:?} of {}, score {:?}, k/d {:?}, headshots {:?}, first kills {:?}, died {:?}", f.round, f.rounds.len(), f.score, me.kd, me.hs, me.firsts, me.died);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!f.moments.is_empty());
    }

    #[test]
    fn the_lobby_your_team_first() {
        let m = sample_matches();
        let none = BTreeMap::new();
        let f = found(&m[0], "me here#na1", m[0].started_ms, m[0].started_ms + 30_000, &Known { users: &none, vods: &BTreeMap::new(), searched: &BTreeMap::new(), links: &Links::default(), region: "" });
        let got: Vec<(&str, bool, bool)> = f.lobby.iter().map(|l| (l.name.as_str(), l.ally, l.me)).collect();
        assert_eq!(got, [("Me Here", true, true), ("kyedae", true, false), ("tarik", false, false), ("Some One", false, false)]);
        assert_eq!(f.lobby[2].player, "valorant:tarik#1337");
        assert_eq!(f.score, Some([13, 9]));
        // Without Twitch the lobby is still there.
        assert!(f.streamers.is_empty() && f.lobby.len() == 4);
        assert!(f.moments.is_empty(), "no kill of yours in the first 30 s");
        assert_eq!((f.lobby[0].firsts, f.lobby[2].firsts, f.lobby[3].firsts), (Some(1), Some(1), Some(0)));
        // A clip with your kill, then your death, in the second round.
        let k = &Known { users: &none, vods: &BTreeMap::new(), searched: &BTreeMap::new(), links: &Links::default(), region: "" };
        let t = m[0].started_ms;
        let f = found(&m[0], "me here#na1", t + 590_000, t + 910_000, k);
        assert_eq!(
            f.moments,
            [Moment { at: 10.0, kill: true, name: "tarik".into(), agent: "Sova".into() }, Moment { at: 310.0, kill: false, name: "tarik".into(), agent: "Sova".into() }]
        );
        assert_eq!(f.rounds.iter().map(|r| r.won).collect::<Vec<_>>(), [Some(true), Some(false)]);
        assert_eq!(f.round, Some(1));
        // Matches saved before kills had a round: no strip and no first kills, rather than wrong ones.
        let mut old = m[0].clone();
        old.round_wins.clear();
        old.kills.iter_mut().for_each(|k| k.round = None);
        let f = found(&old, "me here#na1", t + 590_000, t + 910_000, k);
        assert_eq!((f.moments.len(), f.rounds.len(), f.round, f.lobby[0].firsts), (2, 0, None, None));
    }

    #[test]
    fn names_twitch_could_have() {
        assert_eq!(twitch_login("Tarik"), Some("tarik".into()));
        assert_eq!(twitch_login("kyedae_"), Some("kyedae_".into()));
        assert_eq!(twitch_login("Some One"), None);
        assert_eq!(twitch_login("abc"), None);
        assert_eq!(twitch_login("_under"), None);
        assert_eq!(twitch_login("ñandú99"), None);
    }

    #[test]
    fn twitch_durations_and_links() {
        assert_eq!(duration_s("3h2m1s"), Some(10921));
        assert_eq!(duration_s("45m"), Some(2700));
        assert_eq!(duration_s("12s"), Some(12));
        assert_eq!(duration_s("1x"), None);
        assert_eq!(vod_link("123", 3725), "https://www.twitch.tv/videos/123?t=1h2m5s");
        assert_eq!(vod_link("123", -4), "https://www.twitch.tv/videos/123?t=0h0m0s");
    }

    #[test]
    fn a_clip_finds_its_match_and_the_streamers_in_it() {
        let m = sample_matches();
        let start = m[0].started_ms;
        // A 30 s clip around the first kill (10 min in).
        let (a, b) = (start + 590_000, start + 620_000);
        assert_eq!(match_of(&m, a, b).map(|x| x.id.as_str()), Some("m1"));
        assert!(match_of(&m, start - 3_600_000, start - 3_000_000).is_none(), "an hour before: no match");
        let mut users = BTreeMap::new();
        users.insert("tarik".to_string(), (0, Some(TwitchUser { id: "9".into(), login: "tarik".into(), display: "tarik".into(), lang: String::new() })));
        users.insert("kyedae".to_string(), (0, Some(TwitchUser { id: "8".into(), login: "kyedae".into(), display: "Kyedae".into(), lang: String::new() })));
        let mut vods = BTreeMap::new();
        // tarik's broadcast started an hour before the match; kyedae saved nothing that day.
        vods.insert("9".to_string(), (0, vec![Vod { id: "v9".into(), created_ms: start - 3_600_000, duration_s: 4 * 3600, category: "VALORANT".into(), title: String::new(), lang: String::new() }]));
        vods.insert("8".to_string(), (0, vec![Vod { id: "v8".into(), created_ms: start - 30 * 3_600_000, duration_s: 3600, category: "VALORANT".into(), title: String::new(), lang: String::new() }]));
        let f = found(&m[0], "me here#na1", a, b, &Known { users: &users, vods: &vods, searched: &BTreeMap::new(), links: &Links::default(), region: "" });
        assert_eq!(f.streamers.len(), 1, "{f:?}");
        let t = &f.streamers[0];
        assert_eq!((t.display.as_str(), t.agent.as_str(), t.ally, t.you_killed), ("tarik", "Sova", false, true));
        assert_eq!(t.kill_at, Some(10.0));
        // Their broadcast at the kill: an hour and ten minutes in.
        assert_eq!(t.vod.as_deref(), Some("https://www.twitch.tv/videos/v9?t=1h10m0s"));
        // kyedae (no broadcast then) and "Some One" (can't be a channel) are the others.
        assert_eq!(f.others, 2);
        // A clip with no kill between you: their broadcast at the clip's start.
        let f = found(&m[0], "me here#na1", start + 100_000, start + 130_000, &Known { users: &users, vods: &vods, searched: &BTreeMap::new(), links: &Links::default(), region: "" });
        assert_eq!((f.streamers[0].kill_at, f.streamers[0].vod.as_deref()), (None, Some("https://www.twitch.tv/videos/v9?t=1h1m40s")));
    }

    #[test]
    fn the_same_name_on_twitch_counts_only_with_a_sign_of_the_game() {
        let m = sample_matches();
        let start = m[0].started_ms;
        let hits = |category: &str, title: &str, linked: bool| {
            let users = BTreeMap::from([("tarik".to_string(), (0, Some(TwitchUser { id: "9".into(), login: "tarik".into(), display: "tarik".into(), lang: String::new() })))]);
            let vods = BTreeMap::from([("9".to_string(), (0, vec![Vod { id: "v9".into(), created_ms: start - 600_000, duration_s: 7200, category: category.into(), title: title.into(), lang: "en".into() }]))]);
            let mut links = Links::default();
            if linked {
                let p = m[0].players.iter().find(|p| p.name.eq_ignore_ascii_case("tarik")).unwrap();
                links.links.insert(player_key("valorant", p), "tarik".into());
            }
            let f = found(&m[0], "me here#na1", start + 590_000, start + 620_000, &Known { users: &users, vods: &vods, searched: &BTreeMap::new(), links: &links, region: "na" });
            (f.streamers[0].how, f.badge().len())
        };
        assert_eq!(hits("ASMR", "sleepy ear to ear whispers", false), (How::Unlikely, 0), "shown as a long shot, with no badge on the clip");
        assert_eq!(hits("", "", false), (How::Unlikely, 0), "nothing known");
        assert_eq!(hits("VALORANT", "chill", false), (How::Same, 1));
        assert_eq!(hits("Just Chatting", "VALORANT ranked, then chatting", false), (How::Same, 1), "the title says it");
        assert_eq!(hits("ASMR", "", true), (How::Linked, 1), "you linked them yourself");
    }

    #[test]
    fn kick_past_broadcasts_and_spellings() {
        // Shaped like kick.com/api/v2/channels/{slug}/videos (trimmed).
        let body = serde_json::json!([
            { "start_time": "2026-12-13 19:07:57", "duration": 41929000, "categories": [{ "name": "VALORANT" }], "video": { "uuid": "01a2-aa" } },
            { "start_time": "2026-12-14 02:00:00", "duration": 0, "categories": [], "video": { "uuid": "01a2-live" } },
            { "start_time": "not a time", "duration": 5000, "video": { "uuid": "x" } }
        ]);
        let v = parse_kick_vods(&body);
        assert_eq!(v.len(), 1, "a live one (no length yet) and a broken one are skipped: {v:?}");
        assert_eq!((v[0].id.as_str(), v[0].duration_s, v[0].category.as_str()), ("01a2-aa", 41929, "VALORANT"));
        assert_eq!(v[0].created_ms, chrono::DateTime::parse_from_rfc3339("2026-12-13T19:07:57Z").unwrap().timestamp_millis(), "Kick's times are UTC");
        assert!(parse_kick_vods(&serde_json::json!({ "message": "Channel not found." })).is_empty());
        assert_eq!(kick_slugs("ice_poseidon"), ["ice_poseidon", "ice-poseidon"]);
        assert_eq!(kick_slugs("tarik"), ["tarik"]);
        assert_eq!(kick_link("tarik", "01a2-aa", 600), "https://kick.com/tarik/videos/01a2-aa?t=600");
    }

    #[test]
    fn a_kick_streamer_counts_only_streaming_the_same_game() {
        let m = sample_matches();
        let start = m[0].started_ms;
        let (a, b) = (start + 590_000, start + 620_000);
        let kick = |category: &str| {
            let mut users = BTreeMap::new();
            users.insert("kick:tarik".to_string(), (0, Some(TwitchUser { id: "kick:tarik".into(), login: "tarik".into(), display: "Tarik".into(), lang: String::new() })));
            let mut vods = BTreeMap::new();
            vods.insert("kick:tarik".to_string(), (0, vec![Vod { id: "u1".into(), created_ms: start - 600_000, duration_s: 7200, category: category.into(), title: String::new(), lang: String::new() }]));
            (users, vods)
        };
        let (users, vods) = kick("VALORANT");
        let f = found(&m[0], "me here#na1", a, b, &Known { users: &users, vods: &vods, searched: &BTreeMap::new(), links: &Links::default(), region: "" });
        assert_eq!(f.streamers.len(), 1, "{f:?}");
        let t = &f.streamers[0];
        assert_eq!((t.platform, t.display.as_str(), t.how), ("kick", "Tarik", How::Same));
        // At the kill (10 min in) their broadcast is 20 min in.
        assert_eq!(t.vod.as_deref(), Some("https://kick.com/tarik/videos/u1?t=1200"));
        // Same name on Kick, but streaming something else: probably someone else.
        let (users, vods) = kick("Just Chatting");
        let f = found(&m[0], "me here#na1", a, b, &Known { users: &users, vods: &vods, searched: &BTreeMap::new(), links: &Links::default(), region: "" });
        assert!(f.streamers.is_empty(), "{f:?}");
        // With Check Kick too off, Kick isn't used.
        let (users, vods) = kick("VALORANT");
        set_kick(false);
        let f = found(&m[0], "me here#na1", a, b, &Known { users: &users, vods: &vods, searched: &BTreeMap::new(), links: &Links::default(), region: "" });
        set_kick(true);
        assert!(f.streamers.is_empty());
    }

    #[test]
    fn names_streamers_play_under() {
        assert_eq!(variants("pixel_ttv"), ["pixel"]);
        assert_eq!(variants("TTV_Snowy"), ["snowy"]);
        assert_eq!(variants("snowy.R6"), ["snowy_r6", "snowyr6"]);
        assert_eq!(variants("Name-TTV"), ["name_ttv", "name", "namettv"]);
        assert!(variants("plainname").is_empty(), "the same name isn't a variant");
        assert!(variants("ttv").is_empty() && variants("abc.d").iter().all(|v| v.len() >= 4));
        assert!(similar("snowy.R6", "snowyr6plays"));
        assert!(similar("Beaulo", "beaulo_ttv"));
        assert!(similar("KingGeorge", "kinggeorg"));
        assert!(!similar("Beaulo", "beautiful_streams"));
        assert!(!similar("abc", "abcd"), "too short to tell");
        assert!(!similar("Snowy", "snowyandthebigfamilychannel"), "too much more");
        assert!(!similar("xyra", "xyraone0"), "a short name with a random ending is anyone");
        assert!(similar("xyra", "xyralive") && similar("xyra", "itsxyra"), "a short name with a streamer word is them");
        assert!(!similar("Nova", "novaking"));
    }

    #[test]
    fn the_account_signed_in_comes_from_valorants_log() {
        let log = "[2026.12.17-03.06.15:206][1]LogInit: start\n[2026.12.17-03.06.24:948][459]LogMapLoadModel: [URL: /Game/Maps/Menu/MainMenuV2?Name=me ?SubjectBase64=MTExMTExMTEtMjIyMi00MzMzLTg0NDQtNTU1NTU1NTU1NTU1\n[2026.12.17-04.00.00:000][9]LogMapLoadModel: [URL: /Game/Maps/Menu/MainMenuV2?Name=alt ?SubjectBase64=YWFhYWFhYWEtYmJiYi00Y2NjLThkZGQtZWVlZWVlZWVlZWVl\n";
        let at = |t: &str| chrono::NaiveDateTime::parse_from_str(t, "%Y.%m.%d-%H.%M.%S").unwrap().and_utc().timestamp_millis();
        assert_eq!(account_in_log(log, at("2026.12.17-03.30.00")).as_deref(), Some("11111111-2222-4333-8444-555555555555"));
        assert_eq!(account_in_log(log, at("2026.12.17-04.10.00")).as_deref(), Some("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"), "switched to the alt");
        assert_eq!(account_in_log(log, at("2026.12.17-01.00.00")).as_deref(), Some("11111111-2222-4333-8444-555555555555"), "before any: the first");
        assert_eq!(unbase64("bm90IGEgcmlvdCBpZA=="), None, "not a Riot id");
        assert_eq!(region_in_log("x https://glz-latam-1.na.a.pvp.net/y https://pd.na.a.pvp.net").as_deref(), Some("latam"));
        assert_eq!(region_in_log("https://glz-eu-1.eu.a.pvp.net/").as_deref(), Some("eu"));
        assert_eq!(region_in_log("https://pd.na.a.pvp.net"), None);
        assert!(loosely_similar("xyra", "xyraone0") && loosely_similar("Nova", "novaking"), "weak, but worth offering as Possible");
        assert!(!loosely_similar("abc", "abcdef") && !loosely_similar("Snowy", "snowyandthebigfamilychannel"));
        assert!(speaks("na", "en") && speaks("na", "es") && !speaks("na", "de") && !speaks("na", "pl"), "NA: English, Spanish, French, Portuguese");
        assert!(speaks("eu", "de") && speaks("eu", "tr") && !speaks("eu", "ja"));
        assert!(speaks("", "de") && speaks("na", "") && speaks("na", "other"), "unknown counts");
        assert!(speaks("ap", "zh-hk") && !speaks("kr", "es"));
        assert!(plays("Tom Clancy's Rainbow Six Siege", "siege") && plays("Rainbow Six Siege X", "siege") && plays("VALORANT", "valorant"));
        assert!(!plays("Just Chatting", "siege"));
    }

    #[test]
    fn the_surest_channel_with_a_broadcast_then_and_your_links() {
        let t = 1_800_000_000_000i64;
        let p = |name: &str, team: &str| Player { name: name.into(), team: team.into(), agent: "Ash".into(), ..Default::default() };
        let m = Match { id: "siege:M".into(), map: String::new(), started_ms: t, length_ms: 1_800_000, players: vec![p("Me", "1"), p("pixel_ttv", "0"), p("snowy.R6", "0"), p("BravoSix", "1"), p("Hidden.Guy", "0")], kills: vec![], teams: vec![], ..Default::default() };
        let user = |id: &str, login: &str| (0i64, Some(TwitchUser { id: id.into(), login: login.into(), display: login.into(), lang: String::new() }));
        let mut users = BTreeMap::new();
        users.insert("pixel".to_string(), user("1", "pixel"));
        users.insert("pixel_ttv".to_string(), (0, None));
        users.insert("snowyr6plays".to_string(), user("2", "snowyr6plays"));
        users.insert("bravo_live".to_string(), user("3", "bravo_live"));
        users.insert("hiddenguy".to_string(), user("4", "hiddenguy"));
        let mut vods = BTreeMap::new();
        for id in ["1", "2", "3"] {
            vods.insert(id.to_string(), (0, vec![Vod { id: format!("v{id}"), created_ms: t - 600_000, duration_s: 7200, category: "Tom Clancy's Rainbow Six Siege X".into(), title: String::new(), lang: String::new() }]));
        }
        // hiddenguy's channel exists but saved nothing then: not them.
        vods.insert("4".to_string(), (0, vec![]));
        let mut searched = BTreeMap::new();
        searched.insert(search_key("siege", "snowy.R6"), (0, vec!["snowyr6plays".to_string()]));
        let mut links = Links::default();
        links.links.insert("siege:bravosix#".into(), "bravo_live".into());
        let me = key_of("Me", "");
        let f = found(&m, &me, t + 60_000, t + 90_000, &Known { users: &users, vods: &vods, searched: &searched, links: &links, region: "" });
        let got: Vec<(&str, How, bool)> = f.streamers.iter().map(|s| (s.login.as_str(), s.how, s.ally)).collect();
        assert_eq!(got, [("pixel", How::Stripped, false), ("snowyr6plays", How::Likely, false), ("bravo_live", How::Linked, true)]);
        assert_eq!(f.others, 1);
        assert_eq!(f.unfound.iter().map(|u| u.player.as_str()).collect::<Vec<_>>(), ["siege:hidden.guy#"]);
        // "Not them" takes the guess away.
        links.dismissed.push("siege:snowy.r6#|snowyr6plays".into());
        let f = found(&m, &me, t + 60_000, t + 90_000, &Known { users: &users, vods: &vods, searched: &searched, links: &links, region: "" });
        assert!(f.streamers.iter().all(|s| s.login != "snowyr6plays"));
    }

    #[test]
    fn links_are_kept_and_checked() {
        let dir = std::env::temp_dir().join(format!("hindsight-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        link(&dir, "siege:bravosix#", "https://www.twitch.tv/Bravo_Live/").unwrap();
        assert_eq!(load_links(&dir).links.get("siege:bravosix#").map(String::as_str), Some("bravo_live"));
        assert!(link(&dir, "siege:x#", "not a channel!").is_err());
        dismiss(&dir, "siege:snowy#", "SnowyPlays").unwrap();
        assert_eq!(load_links(&dir).dismissed, ["siege:snowy#|snowyplays"]);
        // Linking a dismissed guess brings it back.
        link(&dir, "siege:snowy#", "snowyplays").unwrap();
        assert!(load_links(&dir).dismissed.is_empty());
        link(&dir, "siege:bravosix#", "").unwrap();
        assert!(!load_links(&dir).links.contains_key("siege:bravosix#"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn riot_ids() {
        assert_eq!(split_riot_id(" Me Here#NA1 "), Some(("Me Here".into(), "NA1".into())));
        assert_eq!(split_riot_id("a#b#c"), Some(("a#b".into(), "c".into())));
        assert_eq!(split_riot_id("nohash"), None);
        assert_eq!(split_riot_id("#tag"), None);
    }

    /// Real lookups (HINDSIGHT_LIVE_STREAMERS=1): your saved Riot ID and key, your
    /// newest match, and who in it streamed.
    #[test]
    #[ignore]
    fn live_streamers() {
        if std::env::var("HINDSIGHT_LIVE_STREAMERS").is_err() {
            return;
        }
        let dir = PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.rewind.app");
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
        let (name, tag) = split_riot_id(&s(&settings, &["riotId"])).expect("Riot ID in settings");
        let secrets = dir.join("secrets.json");
        let who = Who { name, tag, region: s(&settings, &["riotRegion"]), key: crate::secrets::get(&secrets, "henrik_key").expect("key") };
        let got = henrik_matches(&who.key, &who.region, &who.name, &who.tag, 0).unwrap();
        println!("{} matches; newest {:?}", got.len(), got.first().map(|m| (&m.map, m.started_ms, m.length_ms, m.players.len(), m.kills.len())));
        for m in got.iter().take(3) {
            let r = for_clip(&std::env::temp_dir(), &secrets, &who, m.started_ms + 60_000, m.started_ms + 90_000, true).unwrap().unwrap();
            println!("{} {:?}", r.map, r.streamers);
        }
    }
}
