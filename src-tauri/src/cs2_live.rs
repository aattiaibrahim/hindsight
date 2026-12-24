//! The map, mode, round, score and your K/D in Counter-Strike 2, for your Discord status.
//! CS2's Game State Integration (Valve's own, documented on its developer wiki): a file of
//! ours in CS2's cfg folder makes CS2 send the match, as it changes, to 127.0.0.1:PORT.
//! CS2 reads the file when it starts. Turning the switch off removes the file.

use crate::discord_rpc::Playing;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PORT: u16 = 52372;
const FILE: &str = "gamestate_integration_hindsight.cfg";
/// Nothing from CS2 for this long (it sends at least every 30 s): no line.
const STALE: Duration = Duration::from_secs(90);

/// The token CS2 sends back (from our file), and what it last said.
static TOKEN: Mutex<Option<String>> = Mutex::new(None);
static LAST: Mutex<Option<(Instant, Option<Playing>)>> = Mutex::new(None);
/// Your own kills, deaths and team: kept while CS2 shows someone else's (you're dead and watching).
static YOU: Mutex<Option<(u64, u64, String)>> = Mutex::new(None);

/// CS2's cfg folders, in every Steam library it's installed in.
fn cfg_dirs() -> Vec<PathBuf> {
    crate::game_icons::steam_libraries()
        .into_iter()
        .map(|lib| lib.join(r"common\Counter-Strike Global Offensive\game\csgo\cfg"))
        .filter(|d| d.is_dir())
        .collect()
}

fn cfg(token: &str) -> String {
    // No BOM (CS2 skips a file that has one). Only what the line needs, at most once a second.
    format!(
        "\"Hindsight\"\n{{\n \"uri\" \"http://127.0.0.1:{PORT}/\"\n \"timeout\" \"1.1\"\n \"buffer\" \"0.1\"\n \"throttle\" \"1.0\"\n \"heartbeat\" \"30.0\"\n \"auth\"\n {{\n  \"token\" \"{token}\"\n }}\n \"data\"\n {{\n  \"provider\" \"1\"\n  \"map\" \"1\"\n  \"player_id\" \"1\"\n  \"player_match_stats\" \"1\"\n }}\n}}\n"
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
pub fn set(on: bool) {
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
    let text = cfg(&token);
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
    if !["competitive", "casual", "scrimcomp2v2", "premier"].contains(&mode) {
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
        let t = cfg("abc123");
        assert!(t.starts_with("\"Hindsight\""), "no BOM");
        assert_eq!(token_in(&t).as_deref(), Some("abc123"));
        assert!(t.contains("\"uri\" \"http://127.0.0.1:52372/\""));
        assert_eq!(new_token().len(), 16);
    }
}
