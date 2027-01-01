//! Your Discord status (Settings → Sharing): "Valorant with Hindsight", with the game's
//! logo, "Clipping Valorant · 3 clips saved this session" and, if you chose one, a clip button
//! while you play; "Editing clips" in the Studio, "Browsing clips" with Hindsight open; and
//! a "Get Hindsight" button; "After Effects", "Editing Summer montage" in an Adobe program. With its own switch on, the song playing in a music app: its
//! own card when you're not in a game (see `listening`), a line on the game's when you are.
//!
//! It talks to the Discord app on this PC over its local pipe (\\.\pipe\discord-ipc-N),
//! no network and no sign-in. Every few seconds it works out what to show and writes only
//! when that changed; with Discord closed it tries again now and then. Off, it holds no
//! connection, and Discord clears the status when the connection closes.
use crate::covers::Cover;
use crate::listening::Song;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Hindsight's application in the Discord Developer Portal: its name is what Discord shows
/// ("Playing Hindsight") outside a game; in a game the status names itself "<game> with Hindsight".
pub const DISCORD_APP_ID: &str = "1579794674435227811";

const SITE: &str = "https://aattiaibrahim.github.io/hindsight/";
/// Hindsight's logo, from the website (Discord shows pictures by address the same way as
/// the games' logos, without needing art uploaded to the app).
const LOGO: &str = "https://aattiaibrahim.github.io/hindsight/apple-touch-icon.png";
/// The logo as a round badge, for the corner of a game's picture: Discord shows that one
/// in a circle, where the square tile looked boxy.
const BADGE: &str = "https://aattiaibrahim.github.io/hindsight/discord-badge.png";

/// Clips saved since Hindsight started (each "clip-saved").
static CLIPS: AtomicU32 = AtomicU32::new(0);
/// Hindsight's window while it's showing: in the Studio or not, and since when.
static WINDOW: Mutex<Option<(bool, i64)>> = Mutex::new(None);

pub fn clip_saved() {
    CLIPS.fetch_add(1, Ordering::Relaxed);
}

/// The window showed a page (`studio`: the Studio or another), or hid (None).
pub fn window(studio: Option<bool>) {
    let mut w = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    *w = match (studio, *w) {
        (None, _) => None,
        // Same place: the timer keeps going.
        (Some(s), Some((was, since))) if s == was => Some((s, since)),
        (Some(s), _) => Some((s, now_ms())),
    };
}

/// The match being played, a short piece for each place on the card.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Playing {
    /// In the title: "VALORANT · Swiftplay".
    pub mode: Option<String>,
    /// The first line: "Winning 3–2 · K/D 1.5".
    pub result: String,
    /// The second, unless a song has it (then it's on the game's picture, when pointed at).
    pub map: Option<String>,
}

/// "Winning 3–2" (your score first).
pub fn score(you: u64, them: u64) -> String {
    let how = match you.cmp(&them) {
        std::cmp::Ordering::Greater => "Winning",
        std::cmp::Ordering::Less => "Losing",
        std::cmp::Ordering::Equal => "Tied",
    };
    format!("{how} {you}–{them}")
}

/// "K/D 1.5".
pub fn kd(kills: u64, deaths: u64) -> String {
    format!("K/D {:.1}", kills as f64 / deaths.max(1) as f64)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Where a song's picture may come from (neither: the app's icon).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pictures {
    /// Looked up by the song's name (see `covers`).
    pub online: bool,
    /// The app's own, uploaded when it isn't online (see `own_cover`).
    pub own: bool,
}

/// The song's cover. A new song waits a moment for it; a slower one gets it at a later look.
/// The artist's picture only stands in until (or unless) the app's own cover is up.
fn cover_of(song: &Song, from: Pictures, wait: Duration) -> Option<Cover> {
    if !from.online {
        return None;
    }
    let deezer = song.app == "Deezer";
    let found = crate::covers::get(&song.title, &song.artist, &song.album, deezer, wait);
    if !from.own || found.as_ref().is_some_and(|c| !c.artist) || !crate::covers::looked_up(&song.title, &song.artist, &song.album, deezer) {
        return found;
    }
    crate::own_cover::get(song).map(|url| Cover { url, album: String::new(), length: None, link: None, artist: false }).or(found)
}

/// The clip linked on your status in a game.
#[derive(Clone, PartialEq, Debug)]
pub struct Clip {
    pub url: String,
    /// One you picked, rather than the last one you shared.
    pub favorite: bool,
}

/// What the status says.
#[derive(Clone, PartialEq, Debug)]
pub enum Shown {
    /// Playing `game` since `since` (ms), with `clips` saved since then; `icon`: its logo's
    /// web address, shown as the big picture (Hindsight's logo in the corner); `clip`: the
    /// the clip to link with a button; `song`: the song playing too, with its cover if found
    /// (only with the songs switch on); `live`: the match being played.
    Game { game: String, since: i64, clips: u32, icon: Option<String>, clip: Option<Clip>, song: Option<(Song, Option<Cover>)>, live: Option<Playing> },
    /// In an Adobe program since `since` (ms), on `project` (only with its switch on), with the song playing too.
    Editing { program: &'static str, project: Option<String>, since: i64, song: Option<(Song, Option<Cover>)> },
    /// A song in a music app.
    Listening { song: Song, cover: Option<Cover> },
    /// In the Studio since `since` (ms).
    Studio { since: i64 },
    /// Hindsight open on another page since `since` (ms).
    Browsing { since: i64 },
    /// No status.
    Nothing,
}

/// Discord's limit for details and state is 128 characters (and at least 2).
fn fit(s: &str) -> String {
    let mut s: String = s.chars().take(128).collect();
    while s.chars().count() < 2 {
        s.push(' ');
    }
    s
}

/// The same song (its place wobbling isn't news) and cover, or none in both.
fn same_song(a: &Option<(Song, Option<Cover>)>, b: &Option<(Song, Option<Cover>)>) -> bool {
    match (a, b) {
        (Some((x, p)), Some((y, q))) => p == q && x.same(y),
        (a, b) => a.is_none() && b.is_none(),
    }
}

impl Shown {
    /// Nothing worth telling Discord again.
    fn same(&self, other: &Shown) -> bool {
        match (self, other) {
            (Shown::Listening { song: a, cover: p }, Shown::Listening { song: b, cover: q }) => p == q && a.same(b),
            (Shown::Game { game, since, clips, icon, clip, song: a, live }, Shown::Game { game: g2, since: s2, clips: c2, icon: i2, clip: k2, song: b, live: l2 }) => {
                (game, since, clips, icon, clip, live) == (g2, s2, c2, i2, k2, l2) && same_song(a, b)
            }
            (Shown::Editing { program, project, since, song: a }, Shown::Editing { program: p2, project: j2, since: s2, song: b }) => {
                (program, project, since) == (p2, j2, s2) && same_song(a, b)
            }
            _ => self == other,
        }
    }
}

/// "Listening to Apple Music", with the song, who it's by, the album and Discord's own
/// progress bar (type 2 is Listening). The picture is the album's cover if it was found,
/// else the app's icon.
fn song_activity(song: &Song, cover: Option<&Cover>) -> Value {
    // An app whose icon isn't known shows Hindsight's logo.
    let picture = cover.map(|c| c.url.as_str()).or(crate::listening::icon(song.app)).unwrap_or(LOGO);
    let mut assets = json!({ "large_image": picture, "small_image": BADGE, "small_text": "Hindsight", "small_url": SITE });
    // The app's own album name first; Feishin's title has none.
    let album = Some(&song.album).filter(|a| !a.is_empty()).or(cover.map(|c| &c.album)).filter(|a| !a.is_empty());
    if let Some(album) = album {
        assets["large_text"] = json!(fit(album));
    }
    let link = crate::listening::link(song, cover.and_then(|c| c.link.as_deref()));
    if let Some(link) = &link {
        assets["large_url"] = json!(link);
    }
    let mut a = json!({
        "type": 2,
        "name": song.app,
        "details": fit(&song.title),
        "assets": assets,
        "buttons": [{ "label": "Get Hindsight", "url": SITE }],
    });
    // Clicking the song's name (or its cover) opens it.
    if let Some(link) = link {
        a["details_url"] = json!(link);
    }
    if !song.artist.is_empty() {
        a["state"] = json!(fit(&song.artist));
    }
    if let Some((start, end)) = song.times {
        a["timestamps"] = json!({ "start": start });
        if let Some(end) = end {
            a["timestamps"]["end"] = json!(end);
        }
    }
    a
}

/// "Title · Artist", or the title alone.
fn song_line(song: &Song) -> String {
    if song.artist.trim().is_empty() { song.title.clone() } else { format!("{} · {}", song.title, song.artist) }
}

/// "After Effects", "Editing Summer montage", with its logo big and Hindsight's in the corner.
/// A song takes the second line, the corner (its cover) and the timer, as in a game.
fn editing_activity(program: &str, project: Option<&str>, since: i64, song: Option<&(Song, Option<Cover>)>) -> Value {
    let logo = format!("{SITE}discord-{}.png", program.to_lowercase().replace(' ', ""));
    let mut assets = json!({ "large_image": logo, "large_text": program, "small_image": BADGE, "small_text": "Hindsight" });
    if let Some((song, Some(cover))) = song {
        assets["small_image"] = json!(cover.url);
        assets["small_text"] = json!(fit(&song_line(song)));
    }
    json!({
        "name": program,
        "details": fit(&format!("Editing {}", project.unwrap_or("a project"))),
        "details_url": SITE,
        "state": fit(&song.map_or("With Hindsight".into(), |(s, _)| format!("♪ {}", song_line(s)))),
        "timestamps": { "start": song.and_then(|(s, _)| s.times).map_or(since, |(start, _)| start) },
        "assets": assets,
        "buttons": [{ "label": "Get Hindsight", "url": SITE }],
    })
}

/// The activity for SET_ACTIVITY (None clears it).
pub fn activity(shown: &Shown) -> Option<Value> {
    if let Shown::Listening { song, cover } = shown {
        return Some(song_activity(song, cover.as_ref()));
    }
    if let Shown::Editing { program, project, since, song } = shown {
        return Some(editing_activity(program, project.as_deref(), *since, song.as_ref()));
    }
    let logo = match shown {
        Shown::Game { game, icon: Some(url), live, .. } => Some((url.clone(), fit(&match live.as_ref().and_then(|l| l.map.as_ref()) {
            Some(map) => format!("{game} · {map}"),
            None => game.clone(),
        }))),
        _ => None,
    };
    let (details, state, since) = match shown {
        // With a song, the clips share the first line and the song takes the second.
        Shown::Game { game, since, clips, song: Some((song, _)), .. } => (
            match clips {
                0 => format!("Clipping {game}"),
                1 => format!("Clipping {game} · 1 clip"),
                n => format!("Clipping {game} · {n} clips"),
            },
            format!("♪ {}", song_line(song)),
            // The timer follows the song: Discord counts up from its start on a game's card
            // (no bar, and it ignores the end). A song with no known place keeps the game's.
            song.times.map_or(*since, |(start, _)| start),
        ),
        Shown::Game { game, since, clips, .. } => (
            format!("Clipping {game}"),
            match clips {
                0 => "Replay buffer on".to_string(),
                1 => "1 clip saved this session".to_string(),
                n => format!("{n} clips saved this session"),
            },
            *since,
        ),
        Shown::Studio { since } => ("Editing clips".to_string(), "In the Studio".to_string(), *since),
        Shown::Browsing { since } => ("Browsing clips".to_string(), "In the library".to_string(), *since),
        Shown::Nothing | Shown::Listening { .. } | Shown::Editing { .. } => return None,
    };
    // The match takes the first line: the game is in the card's title. Its map takes the
    // second, unless a song has it.
    let (details, state) = match shown {
        Shown::Game { live: Some(live), song, .. } => (live.result.clone(), live.map.clone().filter(|_| song.is_none()).unwrap_or(state)),
        _ => (details, state),
    };
    // The game's logo big with Hindsight's in the corner; without the game's, Hindsight's alone.
    let mut assets = match logo {
        Some((url, name)) => json!({ "large_image": url, "large_text": name, "small_image": BADGE, "small_text": "Hindsight", "small_url": SITE }),
        None => json!({ "large_image": LOGO, "large_text": "Hindsight", "large_url": SITE }),
    };
    // In a match, the map takes the corner, with the score when pointed at.
    if let Shown::Game { game, live: Some(live), .. } = shown
        // CS2's modes without a score have the map as the result.
        && let Some(url) = crate::map_pictures::of(game, live.map.as_ref().unwrap_or(&live.result))
    {
        let score = live.map.as_ref().map_or(live.result.clone(), |map| format!("{map} · {}", live.result));
        assets["small_image"] = json!(url);
        assets["small_text"] = json!(fit(&score));
        if let Some(o) = assets.as_object_mut() {
            o.remove("small_url");
        }
    }
    // The song's cover takes the corner, when there is one.
    if let Shown::Game { song: Some((song, Some(cover))), .. } = shown {
        assets["small_image"] = json!(cover.url);
        assets["small_text"] = json!(fit(&song_line(song)));
        if let Some(o) = assets.as_object_mut() {
            o.remove("small_url");
        }
    }
    let mut buttons = Vec::new();
    if let Shown::Game { clip: Some(clip), .. } = shown {
        let label = if clip.favorite { "Watch my favorite clip" } else { "Watch my last clip" };
        buttons.push(json!({ "label": label, "url": clip.url }));
    }
    buttons.push(json!({ "label": "Get Hindsight", "url": SITE }));
    let mut a = json!({
        "details": fit(&details),
        // Clicking the text or the logo opens the website too.
        "details_url": SITE,
        "state": fit(&state),
        "timestamps": { "start": since },
        "assets": assets,
        "buttons": buttons,
    });
    // The card's title and "Playing …" in the member list: "Valorant with Hindsight", or in
    // a match "Valorant · Swiftplay" (otherwise the app's name, Hindsight).
    if let Shown::Game { game, live, .. } = shown {
        a["name"] = json!(fit(&match live {
            None => format!("{game} with Hindsight"),
            Some(Playing { mode: Some(mode), .. }) => format!("{game} · {mode}"),
            Some(_) => game.clone(),
        }));
    }
    Some(a)
}

/// One message on the pipe: opcode and length (little-endian u32s), then the JSON.
pub fn frame(op: u32, body: &Value) -> Vec<u8> {
    let data = body.to_string().into_bytes();
    let mut out = Vec::with_capacity(8 + data.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

/// Reads one message: (opcode, JSON).
pub fn read_frame(r: &mut impl Read) -> Result<(u32, Value), String> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head).map_err(|e| e.to_string())?;
    let op = u32::from_le_bytes(head[..4].try_into().unwrap());
    let len = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
    if len > 1 << 20 {
        return Err("Discord sent too much".into());
    }
    let mut data = vec![0u8; len];
    r.read_exact(&mut data).map_err(|e| e.to_string())?;
    Ok((op, serde_json::from_slice(&data).unwrap_or(Value::Null)))
}

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// Waits for Discord's answer to what was just sent, answering pings on the way.
fn answer<P: Read + Write>(p: &mut P) -> Result<Value, String> {
    for _ in 0..8 {
        let (op, v) = read_frame(p)?;
        match op {
            OP_FRAME => return Ok(v),
            OP_PING => p.write_all(&frame(OP_PONG, &v)).map_err(|e| e.to_string())?,
            OP_CLOSE => return Err(format!("Discord closed the connection: {}", v.get("message").and_then(Value::as_str).unwrap_or("no reason given"))),
            _ => {}
        }
    }
    Err("Discord didn't answer".into())
}

/// Connects and says hello: Discord answers READY, or closes (an unknown app ID).
fn handshake<P: Read + Write>(p: &mut P, app_id: &str) -> Result<(), String> {
    p.write_all(&frame(OP_HANDSHAKE, &json!({ "v": 1, "client_id": app_id }))).map_err(|e| e.to_string())?;
    let v = answer(p)?;
    if v.get("evt").and_then(Value::as_str) == Some("READY") {
        Ok(())
    } else {
        Err(format!("Discord didn't accept Hindsight: {v}"))
    }
}

fn set_activity<P: Read + Write>(p: &mut P, shown: &Shown, nonce: u64) -> Result<(), String> {
    let mut args = json!({ "pid": std::process::id() });
    if let Some(a) = activity(shown) {
        args["activity"] = a;
    }
    p.write_all(&frame(OP_FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce.to_string() }))).map_err(|e| e.to_string())?;
    let v = answer(p)?;
    if v.get("evt").and_then(Value::as_str) == Some("ERROR") {
        return Err(format!("Discord turned the status down: {}", v.get("data").map(|d| d.to_string()).unwrap_or_default()));
    }
    Ok(())
}

/// The Discord app's pipe (it takes the first free one of ten).
#[cfg(windows)]
fn connect() -> Option<std::fs::File> {
    (0..10).find_map(|i| std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok())
}
#[cfg(not(windows))]
fn connect() -> Option<std::fs::File> {
    None
}

/// The same status is sent again this often: Discord can lose it (a restart, a dropped
/// connection of its own) without telling Hindsight.
const AGAIN: Duration = Duration::from_secs(60);

/// Discord takes 5 status changes in 20 seconds and may drop the rest, which could leave
/// an old song up: past that, the next one waits, and by then it's the latest.
#[derive(Default)]
struct Pace(std::collections::VecDeque<Instant>);

impl Pace {
    fn full(&mut self, now: Instant) -> bool {
        while self.0.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(20)) {
            self.0.pop_front();
        }
        self.0.len() >= 5
    }
}

/// Runs for as long as Hindsight does; `enabled` reads the setting.
/// `listening`: the setting to show the song playing in a music app, with how much of
/// Hindsight to put on it and where its picture may come from (None: off); works on its own too.
/// `online_logos`: Settings' Online game logos, which lets a game's logo be looked up for the badge.
/// `linked_clip`: the clip to link in a game, if there's one to show.
/// `matches`: the setting to show the match being played (the score, the mode and map where the game says, your K/D in Siege and CS2).
/// `projects`: the setting to name the project open in an Adobe program.
pub fn start(enabled: impl Fn() -> bool + Send + 'static, listening: impl Fn() -> Option<Pictures> + Send + 'static, online_logos: impl Fn() -> bool + Send + 'static, linked_clip: impl Fn() -> Option<Clip> + Send + 'static, matches: impl Fn() -> bool + Send + 'static, projects: impl Fn() -> bool + Send + 'static) {
    if DISCORD_APP_ID.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let mut pipe: Option<std::fs::File> = None;
        let mut sent: Option<Shown> = None;
        let mut sent_at = Instant::now();
        // The game being played: its name, when it started, the clip count then, its logo's address.
        let mut session: Option<(String, i64, u32, Option<String>)> = None;
        let mut tried: Option<Instant> = None;
        let mut editing: Option<crate::games::Editing> = None;
        let mut siege = crate::siege_replay::Live::default();
        let mut valorant = crate::valorant_live::Live::default();
        // A game with no logo yet (never clipped, so never shown in the library): its logo
        // is looked up, at most once a minute. game_icons::icon never goes online while the
        // game is in front, so that happens when you switch away from it.
        let mut logo_tried: Option<Instant> = None;
        let mut nonce = 0u64;
        let mut said: Option<String> = None;
        let mut pace = Pace::default();
        loop {
            // A song that's playing is looked at every second, so the next one comes up
            // quickly. Never in a game: songs aren't shown (or looked for) then.
            let quick = matches!(sent, Some(Shown::Listening { .. }));
            std::thread::sleep(Duration::from_secs(if quick { 1 } else { 4 }));
            let (clipping, look) = (enabled(), listening());
            let songs = look.is_some();
            if !clipping && !songs {
                // Closing the connection clears the status.
                pipe = None;
                sent = None;
                continue;
            }
            let clips = CLIPS.load(Ordering::Relaxed);
            // Apple Music full screen looks like a game: with songs on, it's the song that counts.
            let game = crate::games::running_or_opening().filter(|g| !(songs && crate::listening::is_music_app(g)));
            let want = match game {
                // Games come first, and only the song's switch is on: nothing about the game.
                Some(_) if !clipping => Shown::Nothing,
                Some(g) => {
                    if session.as_ref().map(|s| &s.0) != Some(&g) {
                        session = Some((g.clone(), now_ms(), clips, crate::game_icons::icon_url(&g)));
                        logo_tried = None;
                        siege = Default::default();
                        valorant = Default::default();
                    }
                    if let Some(s) = session.as_mut()
                        && (logo_tried.is_none() || s.3.is_none())
                        && logo_tried.is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
                        && online_logos()
                    {
                        logo_tried = Some(Instant::now());
                        if s.3.is_none() {
                            crate::game_icons::discord_games_refresh(true);
                            let _ = crate::game_icons::icon(&g, true);
                        }
                        crate::game_icons::find_art(&g);
                        s.3 = crate::game_icons::icon_url(&g);
                    }
                    let (_, since, base, icon) = session.as_ref().unwrap();
                    // The song playing too, on a line of the game's card.
                    let song = look.and_then(|pictures| {
                        let song = crate::listening::now_playing()?;
                        let cover = cover_of(&song, pictures, Duration::from_millis(2500));
                        Some((song, cover))
                    });
                    let live = match g.to_lowercase() {
                        _ if !matches() => None,
                        n if n.contains("rainbow six") => siege.line(now_ms()).map(|result| Playing { result, map: siege.map.clone(), ..Default::default() }),
                        n if n.contains("valorant") => valorant.line(),
                        n if n.contains("counter-strike 2") || n == "cs2" => crate::cs2_live::line(),
                        _ => None,
                    };
                    Shown::Game { game: g, since: *since, clips: clips.saturating_sub(*base), icon: icon.clone(), clip: linked_clip(), song, live }
                }
                None => {
                    session = None;
                    // Discord's game icons, for games with no logo on the web (once a month).
                    crate::game_icons::discord_games_refresh(online_logos());
                    let song = look.and_then(|pictures| {
                        let song = crate::listening::now_playing()?;
                        let cover = cover_of(&song, pictures, Duration::from_millis(2500));
                        Some((song, cover))
                    });
                    editing = if clipping { crate::games::editing(editing.take(), now_ms()) } else { None };
                    let window = *WINDOW.lock().unwrap_or_else(|e| e.into_inner());
                    match window {
                        _ if editing.is_some() => {
                            let e = editing.as_ref().unwrap();
                            Shown::Editing { program: e.program, project: e.project.clone().filter(|_| projects()), since: e.since, song }
                        }
                        _ if song.is_some() => {
                            let (song, cover) = song.unwrap();
                            Shown::Listening { song: song.ending(cover.as_ref().and_then(|c| c.length), now_ms()), cover }
                        }
                        _ if !clipping => Shown::Nothing,
                        Some((true, since)) => Shown::Studio { since },
                        Some((false, since)) => Shown::Browsing { since },
                        None => Shown::Nothing,
                    }
                }
            };
            if sent.as_ref().is_some_and(|s| s.same(&want)) && (want == Shown::Nothing || sent_at.elapsed() < AGAIN) {
                continue;
            }
            if pipe.is_none() {
                // Nothing to show and nothing shown: no need for Discord.
                if want == Shown::Nothing {
                    continue;
                }
                // Discord closed: look for it again every 20 seconds.
                if tried.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
                    continue;
                }
                tried = Some(Instant::now());
                let Some(mut p) = connect() else { continue };
                if let Err(e) = handshake(&mut p, DISCORD_APP_ID) {
                    if said.as_ref() != Some(&e) {
                        crate::log!("[discord] {e}");
                        said = Some(e);
                    }
                    continue;
                }
                pipe = Some(p);
            }
            if pace.full(Instant::now()) {
                continue;
            }
            pace.0.push_back(Instant::now());
            nonce += 1;
            match set_activity(pipe.as_mut().unwrap(), &want, nonce) {
                Ok(()) => {
                    sent = Some(want);
                    sent_at = Instant::now();
                }
                Err(e) => {
                    if said.as_ref() != Some(&e) {
                        crate::log!("[discord] {e}");
                        said = Some(e);
                    }
                    // Discord quit (or restarted): connect again next time.
                    pipe = None;
                    sent = None;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A pretend Discord: what it will say, and what it was sent.
    struct Fake {
        replies: VecDeque<u8>,
        sent: Vec<u8>,
    }
    impl Fake {
        fn new(frames: &[(u32, Value)]) -> Self {
            Fake { replies: frames.iter().flat_map(|(op, v)| frame(*op, v)).collect(), sent: Vec::new() }
        }
        fn sent_frames(&self) -> Vec<(u32, Value)> {
            let mut r = &self.sent[..];
            let mut out = Vec::new();
            while !r.is_empty() {
                out.push(read_frame(&mut r).unwrap());
            }
            out
        }
    }
    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = buf.len().min(self.replies.len());
            for b in buf.iter_mut().take(n) {
                *b = self.replies.pop_front().unwrap();
            }
            Ok(n)
        }
    }
    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.sent.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Shows the status on this PC's Discord for 20 seconds, then clears it.
    /// cargo test --lib discord_rpc::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        let mut p = connect().expect("Discord isn't running");
        handshake(&mut p, DISCORD_APP_ID).unwrap();
        set_activity(&mut p, &Shown::Game { game: "Valorant".into(), since: now_ms(), clips: 3, icon: None, clip: None, song: None, live: None }, 1).unwrap();
        std::thread::sleep(Duration::from_secs(20));
        set_activity(&mut p, &Shown::Nothing, 2).unwrap();
    }

    #[test]
    fn the_timer_keeps_going_on_the_same_page() {
        window(Some(false));
        let (_, a) = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).unwrap();
        window(Some(false));
        assert_eq!(*WINDOW.lock().unwrap_or_else(|e| e.into_inner()), Some((false, a)));
        window(Some(true));
        assert_eq!(WINDOW.lock().unwrap_or_else(|e| e.into_inner()).map(|w| w.0), Some(true));
        window(None);
        assert_eq!(*WINDOW.lock().unwrap_or_else(|e| e.into_inner()), None);
    }

    #[test]
    fn frames_are_opcode_length_then_json() {
        let f = frame(1, &json!({ "a": 1 }));
        assert_eq!(&f[..4], &1u32.to_le_bytes());
        assert_eq!(&f[4..8], &7u32.to_le_bytes());
        assert_eq!(&f[8..], br#"{"a":1}"#);
        assert_eq!(read_frame(&mut &f[..]).unwrap(), (1, json!({ "a": 1 })));
    }

    #[test]
    fn the_status_says_the_game_and_the_clips_this_session() {
        let a = activity(&Shown::Game { game: "Valorant".into(), since: 1000, clips: 3, icon: None, clip: None, song: None, live: None }).unwrap();
        assert_eq!(a["name"], "Valorant with Hindsight");
        assert_eq!(a["details"], "Clipping Valorant");
        assert_eq!(a["state"], "3 clips saved this session");
        assert_eq!(a["timestamps"]["start"], 1000);
        assert_eq!(a["assets"]["large_image"], LOGO);
        assert_eq!(a["buttons"][0]["label"], "Get Hindsight");
        assert_eq!(a["buttons"].as_array().unwrap().len(), 1, "no shared clip: no Watch button");
        assert_eq!(a["details_url"], SITE);
        assert_eq!(a["assets"]["large_url"], SITE);
        // No logo address: Hindsight's logo alone, as before.
        assert!(a["assets"].get("small_image").is_none());
        let url = "https://shared.akamai.steamstatic.com/community_assets/images/apps/1/abc.jpg";
        let clip = "https://files.catbox.moe/abc123.mp4";
        let b = activity(&Shown::Game { game: "VALORANT".into(), since: 0, clips: 0, icon: Some(url.into()), clip: Some(Clip { url: clip.into(), favorite: false }), song: None, live: None }).unwrap();
        let fav = activity(&Shown::Game { game: "VALORANT".into(), since: 0, clips: 0, icon: None, clip: Some(Clip { url: clip.into(), favorite: true }), song: None, live: None }).unwrap();
        assert_eq!(fav["buttons"][0], json!({ "label": "Watch my favorite clip", "url": clip }));
        assert_eq!((b["assets"]["large_image"].as_str(), b["assets"]["large_text"].as_str()), (Some(url), Some("VALORANT")), "the game is the big picture");
        assert_eq!((b["assets"]["small_image"].as_str(), b["assets"]["small_text"].as_str()), (Some(BADGE), Some("Hindsight")), "Hindsight in the corner");
        assert_eq!(b["buttons"], json!([{ "label": "Watch my last clip", "url": clip }, { "label": "Get Hindsight", "url": SITE }]));
        let studio = activity(&Shown::Studio { since: 5 }).unwrap();
        assert!(studio["assets"].get("small_image").is_none() && studio.get("name").is_none(), "the Studio keeps Hindsight's name and logo");
        assert_eq!(activity(&Shown::Game { game: "Valorant".into(), since: 0, clips: 1, icon: None, clip: None, song: None, live: None }).unwrap()["state"], "1 clip saved this session");
        assert_eq!(activity(&Shown::Game { game: "Valorant".into(), since: 0, clips: 0, icon: None, clip: None, song: None, live: None }).unwrap()["state"], "Replay buffer on");
        assert_eq!(activity(&Shown::Studio { since: 5 }).unwrap()["details"], "Editing clips");
        assert_eq!(activity(&Shown::Browsing { since: 5 }).unwrap()["details"], "Browsing clips");
        assert!(activity(&Shown::Nothing).is_none());
        // Discord turns down text over 128 characters or under 2.
        let long = activity(&Shown::Game { game: "x".repeat(300), since: 0, clips: 0, icon: None, clip: None, song: None, live: None }).unwrap();
        assert_eq!(long["details"].as_str().unwrap().chars().count(), 128);
        assert_eq!(long["name"].as_str().unwrap().chars().count(), 128);
    }

    #[test]
    fn a_song_in_a_game_is_a_line_on_its_card() {
        let song = Song { app: "Apple Music", title: "A Song".into(), artist: "Someone".into(), album: "An Album".into(), times: Some((1000, Some(201_000))) };
        let cover = Cover { url: "https://cdn-images.dzcdn.net/images/cover/1/500x500.jpg".into(), album: "An Album".into(), length: None, link: None, artist: false };
        let logo = "https://shared.akamai.steamstatic.com/community_assets/images/apps/1/abc.jpg";
        let game = |clips, song: Option<(Song, Option<Cover>)>| Shown::Game { game: "VALORANT".into(), since: 7, clips, icon: Some(logo.into()), clip: None, song, live: None };
        let a = activity(&game(3, Some((song.clone(), Some(cover.clone()))))).unwrap();
        assert_eq!((a["name"].as_str(), a["details"].as_str(), a["state"].as_str()), (Some("VALORANT with Hindsight"), Some("Clipping VALORANT · 3 clips"), Some("♪ A Song · Someone")));
        assert_eq!(a["timestamps"], json!({ "start": 1000 }), "the song's time, counting up");
        let unplaced = Song { times: None, ..song.clone() };
        assert_eq!(activity(&game(3, Some((unplaced, None)))).unwrap()["timestamps"]["start"], 7, "no place known: the game's time");
        assert_eq!(activity(&game(3, None)).unwrap()["timestamps"]["start"], 7);
        assert_eq!(a.get("type"), None, "still Playing");
        assert_eq!((a["assets"]["large_image"].as_str(), a["assets"]["small_image"].as_str(), a["assets"]["small_text"].as_str()), (Some(logo), Some(cover.url.as_str()), Some("A Song · Someone")));
        assert!(a["assets"].get("small_url").is_none());
        assert_eq!(activity(&game(1, Some((song.clone(), None)))).unwrap()["details"], "Clipping VALORANT · 1 clip");
        assert_eq!(activity(&game(0, Some((song.clone(), None)))).unwrap()["details"], "Clipping VALORANT");
        // No cover: Hindsight stays in the corner.
        assert_eq!(activity(&game(0, Some((song.clone(), None)))).unwrap()["assets"]["small_image"], BADGE);
        let bare = Song { artist: String::new(), ..song.clone() };
        assert_eq!(activity(&game(0, Some((bare, None)))).unwrap()["state"], "♪ A Song");
        // A match being played takes the first line, with a song or without.
        let playing = |song| Shown::Game { game: "VALORANT".into(), since: 7, clips: 3, icon: None, clip: None, song, live: Some(Playing { mode: Some("Swiftplay".into()), result: "Winning 3–2".into(), map: Some("Ascent".into()) }) };
        let (with, without) = (activity(&playing(Some((song.clone(), None)))).unwrap(), activity(&playing(None)).unwrap());
        assert_eq!((with["name"].as_str(), with["details"].as_str(), with["state"].as_str()), (Some("VALORANT · Swiftplay"), Some("Winning 3–2"), Some("♪ A Song · Someone")));
        assert_eq!((without["name"].as_str(), without["details"].as_str(), without["state"].as_str()), (Some("VALORANT · Swiftplay"), Some("Winning 3–2"), Some("Ascent")));
        // The map is on the picture too, for when a song has its line.
        let pictured = Shown::Game { game: "VALORANT".into(), since: 7, clips: 3, icon: Some(logo.into()), clip: None, song: Some((song.clone(), None)), live: Some(Playing { map: Some("Ascent".into()), ..Default::default() }) };
        assert_eq!(activity(&pictured).unwrap()["assets"]["large_text"], "VALORANT · Ascent");
        // The map's picture in the corner, with the score; a song's cover goes before it.
        let corner = |song, live| {
            let a = activity(&Shown::Game { game: "VALORANT".into(), since: 7, clips: 3, icon: Some(logo.into()), clip: None, song, live: Some(live) }).unwrap()["assets"].clone();
            (a["small_image"].as_str().unwrap().to_string(), a["small_text"].as_str().unwrap().to_string(), a.get("small_url").is_some())
        };
        let on = |map: Option<&str>, result: &str| Playing { map: map.map(Into::into), result: result.into(), ..Default::default() };
        let ascent = crate::map_pictures::of("VALORANT", "Ascent").unwrap();
        assert_eq!(corner(None, on(Some("Ascent"), "Winning 3–2")), (ascent.clone(), "Ascent · Winning 3–2".into(), false));
        assert_eq!(corner(None, on(None, "Ascent")), (ascent, "Ascent".into(), false), "no score: the map alone");
        assert_eq!(corner(None, on(Some("Brand New"), "Winning 3–2")), (BADGE.into(), "Hindsight".into(), true), "no picture: as before");
        assert_eq!(corner(Some((song.clone(), Some(cover.clone()))), on(Some("Ascent"), "Winning 3–2")), (cover.url.clone(), "A Song · Someone".into(), false));
        // Siege without a map this knows: the game alone, and the clips.
        let siege = activity(&Shown::Game { game: "Rainbow Six Siege".into(), since: 7, clips: 3, icon: None, clip: None, song: None, live: Some(Playing { result: "Winning 3–2 · K/D 1.5".into(), ..Default::default() }) }).unwrap();
        assert_eq!((siege["name"].as_str(), siege["details"].as_str(), siege["state"].as_str()), (Some("Rainbow Six Siege"), Some("Winning 3–2 · K/D 1.5"), Some("3 clips saved this session")));
        assert!(!playing(None).same(&game(3, None)), "a new round is sent");
        // No song: the card as it always was.
        assert_eq!(activity(&game(3, None)).unwrap()["state"], "3 clips saved this session");
        // The song's place wobbling isn't news; a new song is.
        let wobble = Song { times: Some((1900, Some(201_900))), ..song.clone() };
        assert!(game(3, Some((song.clone(), None))).same(&game(3, Some((wobble, None)))));
        assert!(!game(3, Some((song.clone(), None))).same(&game(3, Some((Song { title: "Next".into(), ..song.clone() }, None)))));
        assert!(!game(3, Some((song.clone(), None))).same(&game(3, None)));
        assert!(!game(3, None).same(&game(4, None)));
    }

    #[test]
    fn an_adobe_program_shows_like_a_game() {
        let song = Song { app: "Apple Music", title: "A Song".into(), artist: "Someone".into(), album: String::new(), times: Some((1000, None)) };
        let cover = Cover { url: "https://cdn-images.dzcdn.net/images/cover/1/500x500.jpg".into(), album: String::new(), length: None, link: None, artist: false };
        let on = |project: Option<&str>, song| Shown::Editing { program: "After Effects", project: project.map(Into::into), since: 7, song };
        let a = activity(&on(Some("Summer montage"), None)).unwrap();
        assert_eq!((a["name"].as_str(), a["details"].as_str(), a["state"].as_str()), (Some("After Effects"), Some("Editing Summer montage"), Some("With Hindsight")));
        assert_eq!((a["assets"]["large_image"].as_str(), a["assets"]["small_image"].as_str()), (Some("https://aattiaibrahim.github.io/hindsight/discord-aftereffects.png"), Some(BADGE)));
        assert_eq!(a["timestamps"]["start"], 7);
        assert_eq!(activity(&on(None, None)).unwrap()["details"], "Editing a project", "no name unless it's allowed and saved");
        let b = activity(&on(None, Some((song.clone(), Some(cover.clone()))))).unwrap();
        assert_eq!((b["state"].as_str(), b["assets"]["small_image"].as_str(), b["timestamps"]["start"].as_i64()), (Some("♪ A Song · Someone"), Some(cover.url.as_str()), Some(1000)));
        let wobble = Song { times: Some((1900, None)), ..song.clone() };
        assert!(on(None, Some((song.clone(), None))).same(&on(None, Some((wobble, None)))));
        assert!(!on(None, None).same(&on(Some("Summer montage"), None)));
        // Each program's logo is on the website.
        for n in ["aftereffects", "premierepro", "photoshop"] {
            assert!(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../docs/discord-{n}.png")).exists());
        }
    }

    #[test]
    fn a_song_shows_as_listening_with_its_place() {
        let song = Song { app: "Apple Music", title: "A Song".into(), artist: "Someone".into(), album: "An Album".into(), times: Some((1000, Some(201_000))) };
        let a = activity(&Shown::Listening { song: song.clone(), cover: None }).unwrap();
        assert_eq!((a["type"].as_i64(), a["name"].as_str()), (Some(2), Some("Apple Music")), "Listening to Apple Music");
        assert_eq!((a["details"].as_str(), a["state"].as_str()), (Some("A Song"), Some("Someone")));
        assert_eq!(a["assets"]["large_text"], "An Album");
        assert!(a["assets"]["large_image"].as_str().unwrap().starts_with("https://is1-ssl.mzstatic.com/"));
        assert_eq!(a["timestamps"], json!({ "start": 1000, "end": 201_000 }));
        let counting = activity(&Shown::Listening { song: Song { times: Some((1000, None)), ..song.clone() }, cover: None }).unwrap();
        assert_eq!(counting["timestamps"], json!({ "start": 1000 }), "no length known: counts up");
        // An app that says little: no empty lines, which Discord would turn down.
        let bare = Song { app: "MusicBee", artist: String::new(), album: String::new(), times: None, ..song.clone() };
        let b = activity(&Shown::Listening { song: bare.clone(), cover: None }).unwrap();
        assert!(b.get("state").is_none() && b.get("timestamps").is_none() && b["assets"].get("large_text").is_none());
        assert_eq!(b["assets"]["large_image"], LOGO);
        // Told again only for another song or a skip.
        let wobble = Shown::Listening { song: Song { times: Some((1900, Some(201_900))), ..song.clone() }, cover: None };
        assert!(Shown::Listening { song: song.clone(), cover: None }.same(&wobble) && !Shown::Listening { song: song.clone(), cover: None }.same(&Shown::Nothing));
        // Like a game's status: Hindsight's logo in the corner, and its button.
        assert_eq!((a["assets"]["small_image"].as_str(), a["buttons"][0]["label"].as_str()), (Some(BADGE), Some("Get Hindsight")));
    }

    #[test]
    fn no_more_than_five_changes_in_twenty_seconds() {
        let (mut p, t) = (Pace::default(), Instant::now());
        for i in 0..5 {
            assert!(!p.full(t + Duration::from_secs(i)));
            p.0.push_back(t + Duration::from_secs(i));
        }
        assert!(p.full(t + Duration::from_secs(5)) && p.full(t + Duration::from_secs(19)));
        assert!(!p.full(t + Duration::from_secs(20)), "the first one is 20 seconds old");
    }

    #[test]
    fn a_found_cover_is_the_picture() {
        let cover = Cover { url: "https://cdn-images.dzcdn.net/images/cover/1/500x500.jpg".into(), album: "Found Album".into(), length: None, link: Some("https://music.apple.com/us/album/t/1?i=2".into()), artist: false };
        let song = Song { app: "Feishin", title: "T1".into(), artist: "A1".into(), album: String::new(), times: None };
        let show = |song: &Song, cover: Option<Cover>| Shown::Listening { song: song.clone(), cover };
        let a = activity(&show(&song, Some(cover.clone()))).unwrap();
        assert_eq!((a["assets"]["large_image"].as_str(), a["assets"]["large_text"].as_str()), (Some(cover.url.as_str()), Some("Found Album")));
        assert_eq!(a["assets"]["small_image"], BADGE);
        assert_eq!((a["details_url"].as_str(), a["assets"]["large_url"].as_str()), (cover.link.as_deref(), cover.link.as_deref()), "a click opens the song");
        assert!(activity(&show(&song, None)).unwrap().get("details_url").is_none());
        // The app's own album name wins.
        let own = Song { album: "Own Album".into(), ..song.clone() };
        let b = activity(&show(&own, Some(cover.clone()))).unwrap();
        assert_eq!(b["assets"]["large_text"], "Own Album");
        // The cover coming in is worth telling Discord about.
        assert!(!show(&song, None).same(&show(&song, Some(cover))));
    }

    /// Shows the song playing now on this PC's Discord for 20 seconds, then clears it.
    #[test]
    #[ignore]
    fn live_song() {
        // Nothing playing: a song of its own, only for a second.
        let now = crate::listening::now_playing();
        let secs = if now.is_some() { 20 } else { 1 };
        let song = now.unwrap_or(Song { app: "Feishin", title: "Around the World".into(), artist: "Daft Punk".into(), album: String::new(), times: None });
        let mut p = connect().expect("Discord isn't running");
        handshake(&mut p, DISCORD_APP_ID).unwrap();
        // As if the song had just come up, to see the progress bar.
        let both = Pictures { online: true, own: true };
        let mut cover = cover_of(&song, both, Duration::from_secs(5));
        let from = Instant::now();
        while secs > 1 && cover.as_ref().is_none_or(|c| c.artist) && from.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_secs(1));
            cover = cover_of(&song, both, Duration::ZERO);
        }
        println!("picture after {} ms: {:?}", from.elapsed().as_millis(), cover.as_ref().map(|c| &c.url));
        let song = Song { times: song.times.or(Some((now_ms(), None))), ..song }.ending(cover.as_ref().and_then(|c| c.length), now_ms());
        println!("cover: {}, bar: {}", cover.is_some(), song.times.is_some_and(|t| t.1.is_some()));
        // Discord's answer is the status as it took it: is the link still there?
        let shown = activity(&Shown::Listening { song, cover }).unwrap();
        p.write_all(&frame(OP_FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": shown }, "nonce": "1" }))).unwrap();
        let v = answer(&mut p).unwrap();
        assert!(v["evt"] != "ERROR", "{}", v["data"]);
        println!("Discord's picture: {}", v["data"]["assets"]["large_image"]);
        println!("sent a link: {}, Discord kept it: title {}, cover {}", shown.get("details_url").is_some(), v["data"]["details_url"] == shown["details_url"], v["data"]["assets"]["large_url"] == shown["assets"]["large_url"]);
        std::thread::sleep(Duration::from_secs(secs));
        set_activity(&mut p, &Shown::Nothing, 2).unwrap();
    }

    #[test]
    fn handshake_waits_for_ready_and_answers_pings() {
        let mut d = Fake::new(&[(OP_PING, json!({ "x": 1 })), (OP_FRAME, json!({ "cmd": "DISPATCH", "evt": "READY" }))]);
        handshake(&mut d, "123").unwrap();
        let sent = d.sent_frames();
        assert_eq!(sent[0], (OP_HANDSHAKE, json!({ "v": 1, "client_id": "123" })));
        assert_eq!(sent[1], (OP_PONG, json!({ "x": 1 })));
        // An unknown app ID: Discord closes.
        let mut d = Fake::new(&[(OP_CLOSE, json!({ "code": 4000, "message": "Invalid Client ID" }))]);
        assert!(handshake(&mut d, "0").unwrap_err().contains("Invalid Client ID"));
    }

    #[test]
    fn set_activity_sends_the_status_or_clears_it() {
        let mut d = Fake::new(&[(OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "evt": null })), (OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "evt": null }))]);
        set_activity(&mut d, &Shown::Studio { since: 7 }, 1).unwrap();
        set_activity(&mut d, &Shown::Nothing, 2).unwrap();
        let sent = d.sent_frames();
        assert_eq!(sent[0].1["cmd"], "SET_ACTIVITY");
        assert_eq!(sent[0].1["args"]["activity"]["state"], "In the Studio");
        assert_eq!(sent[0].1["args"]["pid"], std::process::id());
        assert!(sent[1].1["args"].get("activity").is_none());
        // Turned down (e.g. a bad button): an error, so it's logged.
        let mut d = Fake::new(&[(OP_FRAME, json!({ "evt": "ERROR", "data": { "message": "bad" } }))]);
        assert!(set_activity(&mut d, &Shown::Studio { since: 7 }, 3).is_err());
    }
}
