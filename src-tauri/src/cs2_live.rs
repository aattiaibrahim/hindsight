//! The map, mode, round, score and your K/D in Counter-Strike 2, for your Discord status,
//! your kills in each round, for auto clips, every kill and death, for the timeline of any clip with it,
//! and each finished match, for Stats.
//! CS2's Game State Integration (Valve's own, documented on its developer wiki): a file of
//! ours in CS2's cfg folder makes CS2 send the match, as it changes, to 127.0.0.1:PORT.
//! CS2 reads the file when it starts. Turning the switch off removes the file.

use crate::autoclip::Moment;
use crate::discord_rpc::Playing;
use crate::stats::Row;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const GAME: &str = "Counter-Strike 2";
/// Modes played in rounds.
const ROUNDS: [&str; 4] = ["competitive", "casual", "scrimcomp2v2", "premier"];
/// A moment is over this long after its last kill, or sooner once the round is over for you.
const WAIT_MS: i64 = 20_000;
const DONE_WAIT_MS: i64 = 5_000;

const PORT: u16 = 52372;
const FILE: &str = "gamestate_integration_hindsight.cfg";
/// Nothing from CS2 for this long (it sends at least every 30 s): no line.
const STALE: Duration = Duration::from_secs(90);

/// The token CS2 sends back (from our file), and what it last said.
static TOKEN: Mutex<Option<String>> = Mutex::new(None);
static LAST: Mutex<Option<(Instant, Option<Playing>)>> = Mutex::new(None);
/// Your own kills, deaths and team: kept while CS2 shows someone else's (you're dead and watching).
static YOU: Mutex<Option<(u64, u64, String)>> = Mutex::new(None);

static KILLS: Mutex<Kills> = Mutex::new(Kills { seen: None, round: Vec::new(), run: None, done: false, in_match: false });

static SCORED: Mutex<Scored> = Mutex::new(Scored { count: None, at: VecDeque::new(), deaths: None, alive: false, died: false, died_at: VecDeque::new() });

/// When each of your kills and deaths happened, in any mode, for the clips they're in.
#[derive(Default)]
struct Scored {
    /// Your kills this match when last heard; None: the next count is the past.
    count: Option<u64>,
    at: VecDeque<i64>,
    deaths: Option<u64>,
    /// You had health left when last heard.
    alive: bool,
    /// This death is noted: its zero health and the higher count can come one after the other.
    died: bool,
    died_at: VecDeque<i64>,
}

impl Scored {
    fn feed(&mut self, d: &Value, now: i64) {
        let p = &d["player"];
        // Dead: one that comes now (a grenade) is only heard of once you're back, too late to place.
        if d["provider"]["steamid"].as_str().is_none_or(|me| p["steamid"].as_str() != Some(me)) {
            // Someone else on screen right after you were alive: you died in between.
            if self.alive && p["steamid"].is_string() && d["map"]["phase"].as_str() == Some("live") {
                self.died_at.push_back(now);
            }
            (self.count, self.deaths, self.alive, self.died) = (None, None, false, false);
            return;
        }
        self.feed_death(p, now);
        let Some(n) = p["match_stats"]["kills"].as_u64() else {
            self.count = None;
            return;
        };
        let before = self.count.replace(n).unwrap_or(n);
        // Several at once happen (one bullet, a grenade); more than that is a gap in what was heard.
        if n > before && n - before <= 5 {
            self.at.extend((before..n).map(|_| now));
            while self.at.len() > 2000 {
                self.at.pop_front();
            }
        }
    }

    fn feed_death(&mut self, p: &Value, now: i64) {
        let health = p["state"]["health"].as_u64();
        let n = p["match_stats"]["deaths"].as_u64();
        let more = matches!((self.deaths, n), (Some(was), Some(n)) if n == was + 1);
        if !self.died && (more || (self.alive && health == Some(0))) {
            self.died_at.push_back(now);
            self.died = true;
            if self.died_at.len() > 2000 {
                self.died_at.pop_front();
            }
        }
        self.deaths = n;
        self.alive = health.is_some_and(|h| h > 0);
        self.died &= health == Some(0);
    }

    /// Your kills, then your deaths, in the `seconds` from `start`, as KILLS_TAG has them. "": none.
    fn tags(&self, start: i64, seconds: f64) -> [String; 2] {
        [Self::tag(&self.at, start, seconds), Self::tag(&self.died_at, start, seconds)]
    }

    fn tag(at: &VecDeque<i64>, start: i64, seconds: f64) -> String {
        let own: Vec<f64> = at.iter().map(|k| (k - start) as f64 / 1000.0).filter(|t| (0.0..=seconds).contains(t)).collect();
        if own.is_empty() { String::new() } else { crate::autoclip::kills_tag(seconds, &own) }
    }
}

/// Your kills and your deaths in a clip that began at `start`, for the file's own notes of them.
pub fn tags_for(start: Instant, seconds: f64) -> [String; 2] {
    let began = chrono::Utc::now().timestamp_millis() - start.elapsed().as_millis() as i64;
    SCORED.lock().unwrap_or_else(|e| e.into_inner()).tags(began, seconds)
}

static MATCH: Mutex<Match> = Mutex::new(Match { started: 0, ended: 0, map: String::new(), you: None });
static ENDED: Mutex<Option<Row>> = Mutex::new(None);

/// The match being played, for Stats. One you leave early isn't counted: CS2 never says how it ended.
#[derive(Default)]
struct Match {
    /// The warmup's end, or when Hindsight first heard of it
    started: i64,
    ended: i64,
    map: String,
    /// Your kills, deaths and assists, and your team
    you: Option<(Vec<u32>, String)>,
}

impl Match {
    /// Your match, once it's over. CS2 says so more than once: the last has the final score.
    fn feed(&mut self, d: &Value, now: i64) -> Option<Row> {
        let map = &d["map"];
        let (mode, phase, name) = (map["mode"].as_str()?, map["phase"].as_str()?, map["name"].as_str()?);
        if !ROUNDS.contains(&mode) {
            return None;
        }
        let over = phase == "gameover";
        if phase == "warmup" || self.map != name || (self.ended > 0 && !over) {
            *self = Match { started: now, map: name.into(), ..Default::default() };
        }
        if phase == "warmup" {
            return None;
        }
        // CS2 describes whoever you're watching: only your own numbers count.
        let p = &d["player"];
        let n = |k: &str| p["match_stats"][k].as_u64().map(|n| n as u32);
        if d["provider"]["steamid"].as_str().is_some_and(|me| p["steamid"].as_str() == Some(me))
            && let (Some(k), Some(dd), Some(a), Some(team)) = (n("kills"), n("deaths"), n("assists"), p["team"].as_str())
        {
            self.you = Some((vec![k, dd, a], team.into()));
        }
        if !over {
            return None;
        }
        if self.ended == 0 {
            self.ended = now;
        }
        let (kda, team) = self.you.clone()?;
        let (ct, t) = (map["team_ct"]["score"].as_u64()? as u32, map["team_t"]["score"].as_u64()? as u32);
        let (won, lost) = if team == "T" { (t, ct) } else { (ct, t) };
        Some(Row {
            id: self.started.to_string(),
            started_ms: self.started,
            ended_ms: self.ended,
            map: map_name(name),
            mode: mode_name(mode),
            kda,
            won: Some(won),
            lost: Some(lost),
            ..Default::default()
        })
    }
}

/// The match that just ended, handed out once.
pub fn ended() -> Option<Row> {
    ENDED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Your kills this round. CS2 counts them itself (round_kills) and starts again each round.
#[derive(Default)]
struct Kills {
    /// Its count when last heard; None until the first look, whose kills are history
    seen: Option<u64>,
    round: Vec<i64>,
    run: Option<Moment>,
    /// You died, or the next round began: no more kills are coming.
    done: bool,
    in_match: bool,
}

impl Kills {
    fn feed(&mut self, d: &Value, now: i64) {
        let map = &d["map"];
        let (mode, phase) = (map["mode"].as_str().unwrap_or(""), map["phase"].as_str().unwrap_or(""));
        self.in_match = !phase.is_empty() && phase != "gameover";
        if phase.is_empty() || !ROUNDS.contains(&mode) {
            (self.seen, self.done) = (None, true);
            return;
        }
        let p = &d["player"];
        // Dead: CS2 describes whoever you're watching.
        if p["steamid"].as_str().is_none_or(|id| d["provider"]["steamid"].as_str() != Some(id)) {
            self.done = true;
            return;
        }
        let Some(n) = p["state"]["round_kills"].as_u64() else { return };
        let before = self.seen.replace(n);
        if before.is_none_or(|b| n < b) {
            self.round.clear();
            self.done = true;
        }
        // The count went down and up between two looks: they're this round's kills.
        let from = before.map_or(n, |b| if n < b { 0 } else { b });
        if n > from && phase != "warmup" {
            self.round.extend((from..n).map(|_| now));
            let ace = match mode {
                "competitive" | "premier" => n >= 5,
                "scrimcomp2v2" => n >= 2,
                _ => false,
            };
            self.run = Some(Moment { kills: self.round.clone(), last: now, streak: n as u32, ace, champion: map_name(map["name"].as_str().unwrap_or("")) });
            self.done = false;
        }
        if p["state"]["health"].as_u64() == Some(0) {
            self.done = true;
        }
    }

    fn due(&mut self, now: i64) -> Option<Moment> {
        let wait = if self.done { DONE_WAIT_MS } else { WAIT_MS };
        self.run.take_if(|r| now - r.last >= wait)
    }
}

/// Your kills that are ready to save, handed out once.
pub fn due(now: i64) -> Option<Moment> {
    KILLS.lock().unwrap_or_else(|e| e.into_inner()).due(now)
}

/// Kills still waiting for another to follow, and whether a match is on.
pub fn busy() -> (bool, bool) {
    let k = KILLS.lock().unwrap_or_else(|e| e.into_inner());
    (k.run.is_some(), k.in_match)
}

/// "Ace · Mirage", "3 kills · Mirage"
pub fn title(m: &Moment) -> String {
    let what = match m.streak {
        _ if m.ace => "Ace".into(),
        1 => "Kill".into(),
        n => format!("{n} kills"),
    };
    if m.champion.is_empty() { what } else { format!("{what} · {}", m.champion) }
}

/// CS2's cfg folders, in every Steam library it's installed in.
fn cfg_dirs() -> Vec<PathBuf> {
    crate::game_icons::steam_libraries()
        .into_iter()
        .map(|lib| lib.join(r"common\Counter-Strike Global Offensive\game\csgo\cfg"))
        .filter(|d| d.is_dir())
        .collect()
}

fn cfg(token: &str, kills: bool) -> String {
    // No BOM (CS2 skips a file that has one). Only what's needed, and only when it changes: at most
    // four times a second, so a kill is placed where it happened.
    let state = if kills { "  \"player_state\" \"1\"\n" } else { "" };
    format!(
        "\"Hindsight\"\n{{\n \"uri\" \"http://127.0.0.1:{PORT}/\"\n \"timeout\" \"1.1\"\n \"buffer\" \"0.1\"\n \"throttle\" \"0.25\"\n \"heartbeat\" \"30.0\"\n \"auth\"\n {{\n  \"token\" \"{token}\"\n }}\n \"data\"\n {{\n  \"provider\" \"1\"\n  \"map\" \"1\"\n  \"player_id\" \"1\"\n  \"player_match_stats\" \"1\"\n{state} }}\n}}\n"
    )
}

fn token_in(text: &str) -> Option<String> {
    let after = text.split("\"token\"").nth(1)?;
    after.split('"').nth(1).filter(|t| !t.is_empty()).map(str::to_string)
}

fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    format!("{:016x}", h.finish())
}

/// Puts our file in CS2's cfg folder (on) or takes it out (off), and listens while on.
/// `kills`: with your kills each round, for auto clips.
pub fn set(on: bool, kills: bool) {
    let dirs = cfg_dirs();
    if !on {
        for d in &dirs {
            let _ = std::fs::remove_file(d.join(FILE));
        }
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return;
    }
    // The same token in every copy, and kept from before (CS2 may already be running with it).
    let token = dirs.iter().find_map(|d| std::fs::read_to_string(d.join(FILE)).ok().and_then(|t| token_in(&t))).unwrap_or_else(new_token);
    let text = cfg(&token, kills);
    for d in &dirs {
        let path = d.join(FILE);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str())
            && let Err(e) = std::fs::write(&path, &text)
        {
            crate::log!("[cs2] couldn't add {}: {e}", path.display());
        }
    }
    let first = TOKEN.lock().unwrap_or_else(|e| e.into_inner()).replace(token).is_none();
    if first {
        std::thread::spawn(listen);
    }
}

fn listen() {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            crate::log!("[cs2] can't listen on port {PORT}: {e}");
            return;
        }
    };
    for s in listener.incoming().flatten() {
        let _ = take(s);
    }
}

/// One update from CS2: answered at once (CS2 waits for it before sending the next).
fn take(mut s: TcpStream) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    // A match update is a few KB.
    let mut body = vec![0; len.min(256 * 1024)];
    r.read_exact(&mut body)?;
    s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
    if !line.starts_with("POST ") {
        return Ok(());
    }
    let Ok(d) = serde_json::from_slice::<Value>(&body) else { return Ok(()) };
    let token = TOKEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if token.is_none() || d["auth"]["token"].as_str() != token.as_deref() {
        return Ok(());
    }
    let now = chrono::Utc::now().timestamp_millis();
    KILLS.lock().unwrap_or_else(|e| e.into_inner()).feed(&d, now);
    SCORED.lock().unwrap_or_else(|e| e.into_inner()).feed(&d, now);
    if let Some(r) = MATCH.lock().unwrap_or_else(|e| e.into_inner()).feed(&d, now) {
        *ENDED.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
    }
    let mut you = YOU.lock().unwrap_or_else(|e| e.into_inner());
    let shown = standing(&d, &mut you);
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), shown));
    Ok(())
}

/// The line CS2 last gave, while it's still sending.
pub fn line() -> Option<Playing> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(at, _)| at.elapsed() < STALE).and_then(|(_, l)| l.clone())
}

/// Competitive, "Winning 8–5 · K/D 1.4" (your score first), Mirage. None: no match.
fn standing(d: &Value, you: &mut Option<(u64, u64, String)>) -> Option<Playing> {
    let map = &d["map"];
    let phase = map["phase"].as_str()?;
    if phase == "gameover" {
        *you = None;
        return None;
    }
    let mode = map["mode"].as_str().unwrap_or("");
    let place = map_name(map["name"].as_str()?);
    let named = (!mode.is_empty()).then(|| mode_name(mode));
    if phase == "warmup" {
        *you = None;
        return Some(Playing { mode: named, result: "Warmup".into(), map: Some(place) });
    }
    // CS2 describes whoever you're watching: only your own numbers count.
    let me = d["provider"]["steamid"].as_str();
    let p = &d["player"];
    if me.is_some() && p["steamid"].as_str() == me {
        let st = &p["match_stats"];
        if let (Some(k), Some(dd), Some(team)) = (st["kills"].as_u64(), st["deaths"].as_u64(), p["team"].as_str()) {
            *you = Some((k, dd, team.to_string()));
        }
    }
    // Deathmatch and the like have no rounds to count: the map is all there is to say.
    if !ROUNDS.contains(&mode) {
        return Some(Playing { mode: named, result: place, map: None });
    }
    let (ct, t) = (map["team_ct"]["score"].as_u64()?, map["team_t"]["score"].as_u64()?);
    let (us, them) = match you.as_ref().map(|y| y.2.as_str()) {
        Some("T") => (t, ct),
        _ => (ct, t),
    };
    let mut result = crate::discord_rpc::score(us, them);
    if let Some((k, dd, _)) = you {
        result = format!("{result} · {}", crate::discord_rpc::kd(*k, *dd));
    }
    Some(Playing { mode: named, result, map: Some(place) })
}

/// "de_mirage" → "Mirage", "de_dust2" → "Dust II", "workshop/123/aim_map" → "Aim Map".
fn map_name(raw: &str) -> String {
    let base = raw.rsplit('/').next().unwrap_or(raw);
    let bare = match base.split_once('_') {
        Some((pre, rest)) if ["de", "cs", "ar", "dz", "gd", "fy"].contains(&pre) => rest,
        _ => base,
    };
    if bare == "dust2" {
        return "Dust II".into();
    }
    bare.split('_').filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

fn mode_name(mode: &str) -> String {
    match mode {
        "competitive" => "Competitive".into(),
        "premier" => "Premier".into(),
        "casual" => "Casual".into(),
        "scrimcomp2v2" => "Wingman".into(),
        "deathmatch" => "Deathmatch".into(),
        "gungameprogressive" => "Arms Race".into(),
        other => map_name(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn update(phase: &str, mode: &str, who: &str, team: &str, k: u64, d: u64) -> Value {
        json!({
            "provider": { "steamid": "7656" },
            "map": { "name": "de_mirage", "mode": mode, "phase": phase, "round": 13, "team_ct": { "score": 8 }, "team_t": { "score": 5 } },
            "player": { "steamid": who, "team": team, "match_stats": { "kills": k, "deaths": d } }
        })
    }

    fn on(mode: &str, result: &str) -> Option<Playing> {
        Some(Playing { mode: Some(mode.into()), result: result.into(), map: Some("Mirage".into()) })
    }

    #[test]
    fn your_match_and_only_your_numbers() {
        let mut you = None;
        assert_eq!(standing(&update("live", "competitive", "7656", "T", 14, 10), &mut you), on("Competitive", "Losing 5–8 · K/D 1.4"));
        // Dead and watching a teammate: still your K/D and your side.
        assert_eq!(standing(&update("live", "competitive", "1111", "CT", 30, 2), &mut you), on("Competitive", "Losing 5–8 · K/D 1.4"));
        assert_eq!(standing(&update("intermission", "scrimcomp2v2", "7656", "CT", 4, 0), &mut you), on("Wingman", "Winning 8–5 · K/D 4.0"));
        assert_eq!(standing(&update("warmup", "competitive", "7656", "CT", 0, 0), &mut you), on("Competitive", "Warmup"));
        assert_eq!(standing(&update("live", "deathmatch", "7656", "CT", 20, 9), &mut you), Some(Playing { mode: Some("Deathmatch".into()), result: "Mirage".into(), map: None }));
        assert_eq!(standing(&update("gameover", "competitive", "7656", "CT", 20, 9), &mut you), None);
        // Watching someone from the start: the score, no K/D.
        let mut you = None;
        assert_eq!(standing(&update("live", "casual", "1111", "T", 3, 3), &mut you), on("Casual", "Winning 8–5"));
        // In the menu: no map.
        assert_eq!(standing(&json!({ "provider": { "steamid": "7656" } }), &mut None), None);
    }

    #[test]
    fn a_finished_match_is_yours_even_while_dead() {
        let mut m = Match::default();
        let u = |phase: &str, who: &str, team: &str, k: u64, t: u64| {
            let mut u = update(phase, "competitive", who, team, k, 9);
            u["player"]["match_stats"]["assists"] = json!(4);
            u["map"]["team_t"]["score"] = json!(t);
            u
        };
        assert_eq!(m.feed(&u("warmup", "7656", "CT", 3, 0), 1_000), None);
        assert_eq!(m.feed(&u("warmup", "7656", "CT", 5, 0), 60_000), None);
        assert_eq!(m.feed(&u("live", "7656", "T", 21, 12), 1_800_000), None);
        // Dead for the last round, watching the other side's best player.
        let r = m.feed(&u("gameover", "1111", "CT", 40, 12), 1_900_000).unwrap();
        assert_eq!((r.started_ms, r.ended_ms, r.won, r.lost, r.kda.clone()), (60_000, 1_900_000, Some(12), Some(8), vec![21, 9, 4]));
        let last = m.feed(&u("gameover", "1111", "CT", 40, 13), 1_905_000).unwrap();
        assert_eq!((last.id == r.id, last.ended_ms, last.won), (true, 1_900_000, Some(13)), "the same match, with its last round");
        // The same map again: another match. One you only watched isn't yours.
        assert_eq!(m.feed(&u("live", "1111", "CT", 1, 0), 2_000_000), None);
        assert_eq!(m.feed(&u("gameover", "1111", "CT", 30, 13), 3_000_000), None);
        assert_eq!(m.feed(&update("gameover", "deathmatch", "7656", "CT", 20, 9), 4_000_000), None);
    }

    /// Your count of kills this round, health, and whether it's you on screen.
    fn state(mode: &str, phase: &str, kills: u64, health: u64, me: bool) -> Value {
        json!({
            "provider": { "steamid": "7656" },
            "map": { "name": "de_mirage", "mode": mode, "phase": phase },
            "player": { "steamid": if me { "7656" } else { "1111" }, "state": { "health": health, "round_kills": kills } }
        })
    }

    #[test]
    fn a_rounds_kills_are_one_moment() {
        let mut k = Kills::default();
        // Two kills from before Hindsight looked, then the next round.
        k.feed(&state("competitive", "live", 2, 100, true), 0);
        assert_eq!(k.run, None);
        k.feed(&state("competitive", "live", 0, 100, true), 1_000);
        k.feed(&state("competitive", "live", 1, 100, true), 10_000);
        k.feed(&state("competitive", "live", 1, 60, true), 11_000);
        k.feed(&state("competitive", "live", 3, 60, true), 25_000);
        assert_eq!(k.due(44_000), None);
        let m = k.due(45_000).unwrap();
        assert_eq!((title(&m).as_str(), m.kills.clone(), m.passes("triple"), m.passes("ace")), ("3 kills · Mirage", vec![10_000, 25_000, 25_000], true, false));
        // The last two, and the round is over: saved soon, with all five.
        k.feed(&state("competitive", "live", 5, 60, true), 50_000);
        k.feed(&state("competitive", "live", 0, 100, true), 54_000);
        let m = k.due(55_000).unwrap();
        assert_eq!((title(&m).as_str(), m.kills.len(), m.passes("ace")), ("Ace · Mirage", 5, true));
        assert_eq!(k.due(99_000), None);
    }

    #[test]
    fn only_your_kills_that_count() {
        let mut k = Kills::default();
        k.feed(&state("scrimcomp2v2", "warmup", 0, 100, true), 0);
        k.feed(&state("scrimcomp2v2", "warmup", 4, 100, true), 1_000);
        assert_eq!(k.run, None, "warmup");
        k.feed(&state("scrimcomp2v2", "live", 0, 100, true), 2_000);
        k.feed(&state("scrimcomp2v2", "live", 1, 0, true), 3_000);
        // Dead, watching someone with four kills.
        k.feed(&state("scrimcomp2v2", "live", 4, 100, false), 4_000);
        assert_eq!(k.due(7_999), None);
        assert_eq!(title(&k.due(8_000).unwrap()), "Kill · Mirage");
        // One kill in this round and the next aren't two together.
        k.feed(&state("scrimcomp2v2", "live", 0, 100, true), 20_000);
        k.feed(&state("scrimcomp2v2", "gameover", 2, 100, true), 30_000);
        assert!(!k.in_match);
        assert_eq!(title(&k.due(50_000).unwrap()), "Ace · Mirage", "the match's last kills, both of theirs");
        k.feed(&state("deathmatch", "live", 0, 100, true), 60_000);
        k.feed(&state("deathmatch", "live", 1, 100, true), 61_000);
        assert_eq!(k.run, None, "no rounds");
        // In the menu, then another match.
        k.feed(&json!({ "provider": { "steamid": "7656" }, "player": { "steamid": "7656" } }), 70_000);
        k.feed(&state("casual", "live", 5, 100, true), 80_000);
        assert_eq!(k.run, None);
        k.feed(&state("casual", "live", 6, 100, true), 81_000);
        assert_eq!(title(&k.due(101_000).unwrap()), "6 kills · Mirage");
    }

    #[test]
    fn every_kill_goes_into_the_clip_it_is_in() {
        let mut s = Scored::default();
        let mut look = |who: &str, mode: &str, kills: u64, at: i64| s.feed(&update("live", mode, who, "CT", kills, 0), at);
        look("7656", "competitive", 7, 1_000); // from before Hindsight looked
        look("7656", "competitive", 8, 10_000);
        look("7656", "competitive", 10, 15_500);
        // Dead, watching someone; a late grenade kill is heard of a round later: not placed.
        look("1111", "competitive", 20, 20_000);
        look("7656", "competitive", 11, 60_000);
        // Another match, without rounds.
        look("7656", "deathmatch", 0, 90_000);
        look("7656", "deathmatch", 1, 95_000);
        assert_eq!(s.at, [10_000, 15_500, 15_500, 95_000]);
        assert_eq!(s.tags(5_000, 30.0), ["30.00:5.00,10.50,10.50", ""]);
        assert_eq!(s.tags(20_000, 60.0), ["", ""]);
        // In the menu, then back.
        s.feed(&json!({ "provider": { "steamid": "7656" }, "player": { "steamid": "7656" } }), 96_000);
        s.feed(&update("live", "competitive", "7656", "CT", 4, 0), 97_000);
        assert_eq!(s.at.len(), 4);
    }

    #[test]
    fn each_death_is_noted_once() {
        let mut s = Scored::default();
        let mut look = |who: &str, phase: &str, health: Option<u64>, deaths: u64, at: i64| {
            let mut u = update(phase, "competitive", who, "CT", 0, deaths);
            if let Some(h) = health {
                u["player"]["state"] = json!({ "health": h });
            }
            s.feed(&u, at);
        };
        look("7656", "live", Some(0), 3, 1_000); // dead when Hindsight first looked
        look("7656", "live", Some(100), 3, 2_000);
        // No health first, its count a moment later, then watching a teammate.
        look("7656", "live", Some(0), 3, 10_000);
        look("7656", "live", Some(0), 4, 10_300);
        look("1111", "live", Some(80), 9, 14_000);
        look("2222", "live", Some(0), 2, 20_000);
        // The next round, then straight to a teammate.
        look("7656", "live", Some(100), 4, 40_000);
        look("1111", "live", Some(80), 9, 55_000);
        // Back again with the count it missed: not another one.
        look("7656", "live", Some(100), 5, 70_000);
        // Killed and back up between two looks (deathmatch).
        look("7656", "live", Some(100), 6, 75_000);
        // The match ends while you're alive, and someone else is shown.
        look("1111", "gameover", Some(100), 9, 90_000);
        // Without health (auto clips off), only the count says it.
        look("7656", "live", None, 0, 100_000);
        look("7656", "live", None, 1, 110_000);
        look("7656", "live", None, 1, 111_000);
        look("1111", "live", None, 9, 113_000);
        assert_eq!(s.died_at, [10_000, 55_000, 75_000, 110_000]);
        assert_eq!(s.tags(5_000, 60.0), ["", "60.00:5.00,50.00"]);
    }

    #[test]
    fn map_names() {
        assert_eq!(map_name("de_dust2"), "Dust II");
        assert_eq!(map_name("de_ancient"), "Ancient");
        assert_eq!(map_name("cs_office"), "Office");
        assert_eq!(map_name("workshop/123/aim_botz"), "Aim Botz");
        assert_eq!(mode_name("gungameprogressive"), "Arms Race");
    }

    #[test]
    fn an_update_over_http() {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let at = l.local_addr().unwrap();
        *TOKEN.lock().unwrap() = Some("tok".into());
        let send = |body: String| {
            let mut c = TcpStream::connect(at).unwrap();
            write!(c, "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            take(l.accept().unwrap().0).unwrap();
            let mut reply = String::new();
            c.read_to_string(&mut reply).unwrap();
            assert!(reply.starts_with("HTTP/1.1 200"));
        };
        let mut u = update("live", "competitive", "7656", "CT", 3, 1);
        u["auth"] = json!({ "token": "wrong" });
        send(u.to_string());
        assert_eq!(line(), None, "not from our file: ignored");
        u["auth"] = json!({ "token": "tok" });
        send(u.to_string());
        assert_eq!(line(), on("Competitive", "Winning 8–5 · K/D 3.0"));
    }

    #[test]
    fn the_file_cs2_reads() {
        let t = cfg("abc123", false);
        assert!(!t.contains("player_state"));
        assert!(cfg("abc123", true).contains("\"player_match_stats\" \"1\"\n  \"player_state\" \"1\"\n }"));
        assert!(t.starts_with("\"Hindsight\""), "no BOM");
        assert_eq!(token_in(&t).as_deref(), Some("abc123"));
        assert!(t.contains("\"uri\" \"http://127.0.0.1:52372/\""));
        assert_eq!(new_token().len(), 16);
    }
}
