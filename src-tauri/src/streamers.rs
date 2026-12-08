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
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Hindsight's Twitch application (a public client: there is no secret to keep).
pub const TWITCH_CLIENT_ID: &str = "4qou362aan7i3e6rl7s35s8shnd6ub";

const HENRIK: &str = "https://api.henrikdev.xyz";
/// A match's own clock against the clips': how far either side a clip may fall.
const SLACK_MS: i64 = 90_000;
/// How long a Twitch "no such channel" / channel answer is kept.
const USER_TTL_MS: i64 = 7 * 24 * 3600 * 1000;
/// A broadcast list is asked again after this long while a match is recent (a
/// broadcast still going gets longer; one just ended may not be saved yet).
const VOD_TTL_MS: i64 = 15 * 60 * 1000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Player {
    pub name: String,
    pub tag: String,
    pub team: String,
    pub agent: String,
}

/// One kill, at its time on the wall clock (ms), by "name#tag".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Kill {
    pub at_ms: i64,
    pub killer: String,
    pub victim: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Match {
    pub id: String,
    pub map: String,
    pub started_ms: i64,
    pub length_ms: i64,
    pub players: Vec<Player>,
    pub kills: Vec<Kill>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TwitchUser {
    pub id: String,
    pub login: String,
    pub display: String,
}

/// A saved broadcast: when it started (ms) and how long it is (s).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Vod {
    pub id: String,
    pub created_ms: i64,
    pub duration_s: i64,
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
                            team: s(p, &["team_id"]),
                            agent: [s(p, &["agent", "name"]), s(p, &["agent"])].into_iter().find(|x| !x.is_empty()).unwrap_or_default(),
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
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(Match { id, map: s(m, &["metadata", "map", "name"]), started_ms, length_ms, players, kills })
        })
        .collect()
}

/// A Valorant name as a Twitch login, if it could be one (Twitch: 4-25 letters,
/// digits and underscores; Valorant names may have spaces and accents, which can't).
pub fn twitch_login(name: &str) -> Option<String> {
    let l = name.trim().to_lowercase();
    (l.len() >= 4 && l.len() <= 25 && !l.starts_with('_') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(l)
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
                    Some(Vod { id: s(v, &["id"]), created_ms: ms_of(&s(v, &["created_at"]))?, duration_s: duration_s(&s(v, &["duration"]))? })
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
        .map(|m| (m, end_ms.min(m.started_ms + m.length_ms + SLACK_MS) - start_ms.max(m.started_ms - SLACK_MS)))
        .filter(|(_, o)| *o > 0)
        .max_by_key(|(_, o)| *o)
        .map(|(m, _)| m)
}

/// The streamers in a clip's match, from what's already known.
pub fn found(m: &Match, me: &str, start_ms: i64, end_ms: i64, users: &BTreeMap<String, (i64, Option<TwitchUser>)>, vods: &BTreeMap<String, (i64, Vec<Vod>)>) -> Found {
    let my_team = m.players.iter().find(|p| key_of(&p.name, &p.tag) == me).map(|p| p.team.clone()).unwrap_or_default();
    let mut out = Found { match_id: m.id.clone(), map: m.map.clone(), ..Default::default() };
    for p in &m.players {
        let k = key_of(&p.name, &p.tag);
        if k == me {
            continue;
        }
        let user = twitch_login(&p.name).and_then(|l| users.get(&l)).and_then(|(_, u)| u.clone());
        let Some(user) = user else {
            out.others += 1;
            continue;
        };
        let kill = m.kills.iter().find(|x| x.at_ms >= start_ms && x.at_ms <= end_ms && ((x.killer == me && x.victim == k) || (x.killer == k && x.victim == me)));
        let at = kill.map(|x| x.at_ms).unwrap_or(start_ms);
        let vod = vods.get(&user.id).and_then(|(_, v)| vod_at(v, at)).map(|(v, o)| vod_link(&v.id, o));
        // A channel with this name but nothing saved for this match: probably someone else.
        if vod.is_none() {
            out.others += 1;
            continue;
        }
        out.streamers.push(Streamer {
            name: p.name.clone(),
            agent: p.agent.clone(),
            ally: !my_team.is_empty() && p.team == my_team,
            login: user.login.clone(),
            display: user.display.clone(),
            vod,
            kill_at: kill.map(|x| (x.at_ms - start_ms) as f64 / 1000.0),
            you_killed: kill.is_some_and(|x| x.killer == me),
        });
    }
    out
}

// ---------- the network ----------

/// A form body ("a=1&b=2"), encoded.
fn form_body(pairs: &[(&str, &str)]) -> String {
    let mut u = reqwest::Url::parse("http://x/").expect("a fixed address");
    u.query_pairs_mut().extend_pairs(pairs);
    u.query().unwrap_or_default().to_string()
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
    let mut url = reqwest::Url::parse(HENRIK).map_err(|e| e.to_string())?;
    url.path_segments_mut().map_err(|_| "bad address")?.extend(["valorant", "v4", "matches", region, "pc", name, tag]);
    url.query_pairs_mut().append_pair("size", "10").append_pair("start", &start.to_string());
    let r = client()?.get(url).header("Authorization", key).send().map_err(|e| format!("Couldn't reach HenrikDev: {e}"))?;
    let status = r.status();
    let body: Value = r.json().unwrap_or(Value::Null);
    match status.as_u16() {
        200 => Ok(parse_matches(&body)),
        401 | 403 => Err("HenrikDev didn't accept the API key. Check it in Settings → Streamers.".into()),
        404 => Err("HenrikDev doesn't know that Riot ID. Check it (and the region) in Settings → Streamers.".into()),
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
            Err("Twitch sign-in expired. Sign in again in Settings → Streamers.".into())
        }
    }
}

/// GET a Twitch API address, refreshing the sign-in once if it has run out.
fn helix(secrets: &Path, path: &str) -> Result<Value, String> {
    let mut t = tokens(secrets).ok_or("Sign in to Twitch in Settings → Streamers.")?;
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
    Err("Twitch sign-in expired. Sign in again in Settings → Streamers.".into())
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
    *DEVICE.lock().unwrap() = Some((device, now_ms() + body["expires_in"].as_i64().unwrap_or(1800) * 1000));
    Ok(SignIn { code: s(&body, &["user_code"]), url: s(&body, &["verification_uri"]), interval: body["interval"].as_u64().unwrap_or(5) })
}

/// "pending" until the code is entered on twitch.tv, then "done".
pub fn sign_in_poll(secrets: &Path) -> Result<&'static str, String> {
    let Some((device, until)) = DEVICE.lock().unwrap().clone() else { return Err("Start the Twitch sign-in again.".into()) };
    if now_ms() > until {
        *DEVICE.lock().unwrap() = None;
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
        *DEVICE.lock().unwrap() = None;
        return Ok("done");
    }
    match s(&body, &["message"]).as_str() {
        "authorization_pending" | "slow_down" => Ok("pending"),
        m => {
            *DEVICE.lock().unwrap() = None;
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
    fn owner(&self) -> String {
        format!("{}@{}", self.me(), self.region)
    }
}

/// "Name#TAG" → (name, tag).
pub fn split_riot_id(id: &str) -> Option<(String, String)> {
    let (n, t) = id.trim().rsplit_once('#')?;
    (!n.trim().is_empty() && !t.trim().is_empty()).then(|| (n.trim().to_string(), t.trim().to_string()))
}

fn load(file: &Path, owner: &str) -> Cache {
    let c: Cache = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if c.owner == owner { c } else { Cache { owner: owner.to_string(), users: c.users, vods: c.vods, ..Default::default() } }
}

fn save(file: &Path, c: &Cache) {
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

/// Bring the matches up to date for a clip ending at `end_ms` (one page; older clips
/// up to three pages back), then check the match's players on Twitch.
fn fill(c: &mut Cache, who: &Who, secrets: &Path, start_ms: i64, end_ms: i64, henrik: bool) -> Result<(), String> {
    let newest = c.matches.iter().map(|m| m.started_ms + m.length_ms).max().unwrap_or(0);
    if henrik && match_of(&c.matches, start_ms, end_ms).is_none() && (end_ms > newest || c.fetched_ms < now_ms() - 60_000) {
        for page in 0..3 {
            let got = henrik_matches(&who.key, &who.region, &who.name, &who.tag, page * 10)?;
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
        c.matches.truncate(300);
    }
    let Some(m) = match_of(&c.matches, start_ms, end_ms).cloned() else { return Ok(()) };
    check_twitch(c, &m, &who.me(), secrets, start_ms)
}

/// Ask Twitch about a match's players: which names are channels, and those channels'
/// saved broadcasts (kept, so a match asks once).
fn check_twitch(c: &mut Cache, m: &Match, me: &str, secrets: &Path, start_ms: i64) -> Result<(), String> {
    if !signed_in(secrets) || TWITCH_CLIENT_ID.is_empty() {
        return Ok(());
    }
    let logins: Vec<String> = m.players.iter().filter(|p| key_of(&p.name, &p.tag) != *me).filter_map(|p| twitch_login(&p.name)).collect();
    let ask: Vec<&String> = logins.iter().filter(|l| c.users.get(*l).is_none_or(|(t, _)| *t < now_ms() - USER_TTL_MS)).collect();
    if !ask.is_empty() {
        let q = ask.iter().map(|l| format!("login={l}")).collect::<Vec<_>>().join("&");
        let body = helix(secrets, &format!("users?{q}"))?;
        let mut seen: BTreeMap<String, TwitchUser> = BTreeMap::new();
        for u in body["data"].as_array().into_iter().flatten() {
            let user = TwitchUser { id: s(u, &["id"]), login: s(u, &["login"]), display: s(u, &["display_name"]) };
            seen.insert(user.login.clone(), user);
        }
        for l in ask {
            c.users.insert(l.clone(), (now_ms(), seen.remove(l)));
        }
    }
    let recent = m.started_ms > now_ms() - 2 * 24 * 3600 * 1000;
    for l in &logins {
        let Some((_, Some(u))) = c.users.get(l).cloned() else { continue };
        let have = c.vods.get(&u.id);
        let covered = have.is_some_and(|(_, v)| vod_at(v, start_ms).is_some());
        let fresh = have.is_some_and(|(t, _)| !recent || *t > now_ms() - VOD_TTL_MS || *t > m.started_ms + m.length_ms + 6 * 3600 * 1000);
        if covered || fresh {
            continue;
        }
        let body = helix(secrets, &format!("videos?user_id={}&type=archive&first=20", u.id))?;
        c.vods.insert(u.id.clone(), (now_ms(), parse_vods(&body)));
    }
    Ok(())
}

/// The streamers in the match of the clip from `start_ms` to `end_ms`. With `network`
/// (and no game running) it asks HenrikDev and Twitch for what isn't known yet;
/// without, it answers from what is. None: no match found for the clip.
pub fn for_clip(dir: &Path, secrets: &Path, who: &Who, start_ms: i64, end_ms: i64, network: bool) -> Result<Option<Found>, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = cache_file(dir);
    let mut c = load(&file, &who.owner());
    let mut err = None;
    if network && !crate::games::game_running() {
        if let Err(e) = fill(&mut c, who, secrets, start_ms, end_ms, true) {
            err = Some(e);
        }
        save(&file, &c);
    }
    let Some(m) = match_of(&c.matches, start_ms, end_ms) else {
        return match err {
            Some(e) => Err(e),
            None => Ok(None),
        };
    };
    let mut f = found(m, &who.me(), start_ms, end_ms, &c.users, &c.vods);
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
    if crate::games::game_running() || clips.is_empty() {
        return Ok(());
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = cache_file(dir);
    let mut c = load(&file, &who.owner());
    // The newest clip asks HenrikDev (one page covers your last 10 matches).
    let newest = clips.iter().max_by_key(|(_, e)| *e).copied().unwrap_or_default();
    let mut r = fill(&mut c, who, secrets, newest.0, newest.1, true);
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
        r = fill(&mut c, who, secrets, *a, *b, false);
    }
    save(&file, &c);
    r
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
    let (m, me) = crate::siege_replay::as_match(saved, &round);
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_file(dir);
    let mut c = load_shared(&path);
    let mut err = None;
    if network && !crate::games::game_running() {
        err = check_twitch(&mut c, &m, &me, secrets, start_ms).err();
        save(&path, &c);
    }
    let mut f = found(&m, &me, start_ms, end_ms, &c.users, &c.vods);
    f.twitch_needed = !signed_in(secrets) || TWITCH_CLIENT_ID.is_empty();
    if let Some(e) = err
        && f.streamers.is_empty()
    {
        return Err(e);
    }
    Ok(Some(f))
}

/// Siege clips (start, end) checked on Twitch, a match once, for the clip lists' badges.
pub fn siege_refresh(dir: &Path, secrets: &Path, replays: &[crate::siege_replay::Saved], clips: &[(i64, i64)]) -> Result<(), String> {
    if crate::games::game_running() || clips.is_empty() {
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
    let mut r = Ok(());
    for ((m, me), start) in &todo {
        r = check_twitch(&mut c, m, me, secrets, *start);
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
    for (path, start, end) in clips {
        let Some((saved, file)) = crate::siege_replay::round_for(replays, *start, *end) else { continue };
        let got = rounds.entry(file.to_path_buf()).or_insert_with(|| crate::siege_replay::read_header(file).map(|r| crate::siege_replay::as_match(saved, &r)));
        let Some((m, me)) = got else { continue };
        let f = found(m, me, *start, *end, &c.users, &c.vods);
        if !f.streamers.is_empty() {
            out.insert(path.clone(), f.streamers.into_iter().map(|s| s.display).collect());
        }
    }
    out
}

/// For clip cards: the streamers' names per clip, from what's already known (no network).
pub fn badges(dir: &Path, who: &Who, clips: &[(String, i64, i64)]) -> BTreeMap<String, Vec<String>> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let c = load(&cache_file(dir), &who.owner());
    clips
        .iter()
        .filter_map(|(path, start, end)| {
            let m = match_of(&c.matches, *start, *end)?;
            let f = found(m, &who.me(), *start, *end, &c.users, &c.vods);
            (!f.streamers.is_empty()).then(|| (path.clone(), f.streamers.into_iter().map(|s| s.display).collect()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        serde_json::json!({"status": 200, "data": [{
            "metadata": {"match_id": "m1", "map": {"id": "x", "name": "Ascent"}, "started_at": "2026-12-04T10:00:00.000Z", "game_length_in_ms": 1800000},
            "players": [
                {"puuid": "a", "name": "Me Here", "tag": "NA1", "team_id": "Red", "agent": {"id": "1", "name": "Jett"}},
                {"puuid": "b", "name": "tarik", "tag": "1337", "team_id": "Blue", "agent": {"id": "2", "name": "Sova"}},
                {"puuid": "c", "name": "kyedae", "tag": "AAA", "team_id": "Red", "agent": {"id": "3", "name": "Sage"}},
                {"puuid": "d", "name": "Some One", "tag": "123", "team_id": "Blue", "agent": {"id": "4", "name": "Omen"}}
            ],
            "kills": [
                {"time_in_match_in_ms": 600000, "killer": {"name": "Me Here", "tag": "NA1"}, "victim": {"name": "tarik", "tag": "1337"}},
                {"time_in_match_in_ms": 900000, "killer": {"name": "tarik", "tag": "1337"}, "victim": {"name": "Me Here", "tag": "NA1"}}
            ]
        }]})
    }

    #[test]
    fn reads_a_match() {
        let m = parse_matches(&sample());
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].id.as_str(), m[0].map.as_str(), m[0].length_ms), ("m1", "Ascent", 1_800_000));
        assert_eq!(m[0].players.len(), 4);
        assert_eq!(m[0].players[1].agent, "Sova");
        assert_eq!(m[0].kills[0], Kill { at_ms: m[0].started_ms + 600_000, killer: "me here#na1".into(), victim: "tarik#1337".into() });
        // Nothing usable: nothing, not a crash.
        assert!(parse_matches(&serde_json::json!({"data": [{"metadata": {}}]})).is_empty());
        assert!(parse_matches(&Value::Null).is_empty());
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
        let m = parse_matches(&sample());
        let start = m[0].started_ms;
        // A 30 s clip around the first kill (10 min in).
        let (a, b) = (start + 590_000, start + 620_000);
        assert_eq!(match_of(&m, a, b).map(|x| x.id.as_str()), Some("m1"));
        assert!(match_of(&m, start - 3_600_000, start - 3_000_000).is_none(), "an hour before: no match");
        let mut users = BTreeMap::new();
        users.insert("tarik".to_string(), (0, Some(TwitchUser { id: "9".into(), login: "tarik".into(), display: "tarik".into() })));
        users.insert("kyedae".to_string(), (0, Some(TwitchUser { id: "8".into(), login: "kyedae".into(), display: "Kyedae".into() })));
        let mut vods = BTreeMap::new();
        // tarik's broadcast started an hour before the match; kyedae saved nothing that day.
        vods.insert("9".to_string(), (0, vec![Vod { id: "v9".into(), created_ms: start - 3_600_000, duration_s: 4 * 3600 }]));
        vods.insert("8".to_string(), (0, vec![Vod { id: "v8".into(), created_ms: start - 30 * 3_600_000, duration_s: 3600 }]));
        let f = found(&m[0], "me here#na1", a, b, &users, &vods);
        assert_eq!(f.streamers.len(), 1, "{f:?}");
        let t = &f.streamers[0];
        assert_eq!((t.display.as_str(), t.agent.as_str(), t.ally, t.you_killed), ("tarik", "Sova", false, true));
        assert_eq!(t.kill_at, Some(10.0));
        // Their broadcast at the kill: an hour and ten minutes in.
        assert_eq!(t.vod.as_deref(), Some("https://www.twitch.tv/videos/v9?t=1h10m0s"));
        // kyedae (no broadcast then) and "Some One" (can't be a channel) are the others.
        assert_eq!(f.others, 2);
        // A clip with no kill between you: their broadcast at the clip's start.
        let f = found(&m[0], "me here#na1", start + 100_000, start + 130_000, &users, &vods);
        assert_eq!((f.streamers[0].kill_at, f.streamers[0].vod.as_deref()), (None, Some("https://www.twitch.tv/videos/v9?t=1h1m40s")));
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
        let m = &got[0];
        let r = for_clip(&std::env::temp_dir(), &secrets, &who, m.started_ms + 60_000, m.started_ms + 90_000, true).unwrap();
        println!("{r:?}");
    }
}
