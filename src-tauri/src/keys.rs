//! "Show keys on clips": notes when W A S D, Q, E, Space and the mouse buttons go down and up while
//! a game is in front, so Studio can draw them on the clip. Only those nine are ever looked
//! at, nothing is drawn on or put into the game, and nothing is read while one of Riot's games
//! is open (Riot doesn't say whether its anti-cheat minds).

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

/// The file's own note of its keys: its length, then each time one goes down or up, as
/// hundredths of a second since the one before (base 36, small letters) and the key.
/// Another length means an edit copied it: it's not about that file.
pub const TAG: &str = "HINDSIGHT_KEYS";
/// The letter each is noted by, and its Windows key code. J is Space, L and R the mouse buttons.
const KEYS: [(char, i32); 9] = [('W', 0x57), ('A', 0x41), ('S', 0x53), ('D', 0x44), ('J', 0x20), ('L', 0x01), ('R', 0x02), ('Q', 0x51), ('E', 0x45)];
/// About an hour of busy play.
const KEEP: usize = 20_000;
/// It travels to ffmpeg on its command line, which Windows limits to 32,000 letters.
const LONGEST: usize = 24_000;

static ON: AtomicBool = AtomicBool::new(false);
static SEEN: Mutex<VecDeque<(Instant, usize, bool)>> = Mutex::new(VecDeque::new());

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
    static WATCH: Once = Once::new();
    if on {
        WATCH.call_once(|| {
            std::thread::spawn(watch);
        });
    } else {
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// Riot's games share one anti-cheat, so none of them is read, not even one left open behind.
fn off_limits(game: &str, running: &HashSet<String>) -> bool {
    const GAMES: [&str; 4] = ["valorant", "league of legends", "teamfight tactics", "2xko"];
    let game = game.to_lowercase();
    GAMES.iter().any(|g| game.contains(g)) || running.iter().any(|e| e.starts_with("valorant") || e.starts_with("league") || e.starts_with("2xko"))
}

#[cfg(windows)]
fn watch() {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let mut held = [false; KEYS.len()];
    // The game's window while it may be read, and when that was last looked at.
    let (mut game, mut looked): (Option<_>, Option<Instant>) = (None, None);
    let (mut riot, mut listed): (HashSet<String>, Option<Instant>) = (HashSet::new(), None);
    loop {
        if looked.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
            looked = Some(Instant::now());
            let was = game;
            game = None;
            if ON.load(Ordering::Relaxed)
                && let Some(name) = crate::games::foreground_game()
            {
                if was.is_none() || listed.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                    riot = crate::hotkey_check::running();
                    listed = Some(Instant::now());
                }
                if !off_limits(&name, &riot) {
                    game = crate::native::away::front();
                }
            }
        }
        // Looked at every time: what you type after tabbing out is never noted.
        let playing = game.is_some() && crate::native::away::front() == game;
        for (i, (_, code)) in KEYS.iter().enumerate() {
            let down = playing && {
                let v = unsafe { GetAsyncKeyState(*code) };
                // The lowest bit: tapped since the last look, however quickly.
                (v as u16) & 0x8000 != 0 || v & 1 != 0
            };
            if down != held[i] {
                held[i] = down;
                let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
                if seen.len() >= KEEP {
                    seen.pop_front();
                }
                seen.push_back((Instant::now(), i, down));
            }
        }
        std::thread::sleep(Duration::from_millis(if playing { 15 } else { 250 }));
    }
}
#[cfg(not(windows))]
fn watch() {}

/// The tag for a clip that began at `start`: "" when nothing was pressed in it.
pub fn tag_for(start: Instant, seconds: f64) -> String {
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let mut held: [Option<f64>; KEYS.len()] = [None; KEYS.len()];
    let mut spans = Vec::new();
    for &(at, key, down) in seen.iter() {
        // Held since before it: from its first picture.
        let t = at.saturating_duration_since(start).as_secs_f64().min(seconds);
        if down {
            held[key] = Some(t);
        } else if let Some(from) = held[key].take() {
            spans.push((KEYS[key].0, from, t));
        }
    }
    drop(seen);
    spans.extend(held.iter().enumerate().filter_map(|(i, from)| from.map(|f| (KEYS[i].0, f, seconds))));
    write(seconds, &spans)
}

/// A key, and from when to when it was down (seconds from the clip's start).
pub type Span = (char, f64, f64);

fn write(seconds: f64, spans: &[Span]) -> String {
    let cs = |t: f64| (t * 100.0).round().max(0.0) as u64;
    let mut turns: Vec<(u64, char)> = spans.iter().filter(|s| cs(s.2) > cs(s.1)).flat_map(|s| [(cs(s.1), s.0), (cs(s.2), s.0)]).collect();
    if turns.is_empty() {
        return String::new();
    }
    turns.sort_by_key(|t| t.0);
    let (mut out, mut last) = (format!("{seconds:.2}:"), 0);
    for (at, key) in turns {
        let (mut n, mut digits) = (at - last, Vec::new());
        while n > 0 {
            digits.push(char::from_digit((n % 36) as u32, 36).unwrap());
            n /= 36;
        }
        out.extend(digits.iter().rev());
        out.push(key);
        last = at;
    }
    if out.len() > LONGEST {
        crate::log!("[rewind] too many keys were pressed to keep them with this clip");
        return String::new();
    }
    out
}

/// The keys noted in a clip `duration` long: none when the tag is about another length.
pub fn parse(tag: &str, duration: f64) -> Vec<Span> {
    let Some((len, list)) = tag.split_once(':') else { return Vec::new() };
    if !len.parse::<f64>().is_ok_and(|l| (l - duration).abs() <= 0.5) {
        return Vec::new();
    }
    let (mut out, mut held, mut at, mut n) = (Vec::new(), [None; KEYS.len()], 0u64, 0u64);
    for c in list.chars() {
        if let Some(d) = c.to_digit(36).filter(|_| !c.is_ascii_uppercase()) {
            n = n.saturating_mul(36).saturating_add(d as u64);
        } else if let Some(i) = KEYS.iter().position(|k| k.0 == c) {
            at = at.saturating_add(n);
            n = 0;
            let t = (at as f64 / 100.0).min(duration);
            match held[i].take() {
                Some(from) => out.push((c, from, t)),
                None => held[i] = Some(t),
            }
        }
    }
    out
}

/// The tag for an edit that keeps `pieces` of the clip (seconds of the original), in order.
pub fn cut(tag: &str, duration: f64, pieces: &[(f64, f64)]) -> String {
    let (mut out, mut at) = (Vec::new(), 0.0);
    for &(a, b) in pieces {
        let b = b.min(duration);
        out.extend(parse(tag, duration).into_iter().filter(|s| s.2 > a && s.1 < b).map(|(k, from, to)| (k, from.max(a) - a + at, to.min(b) - a + at)));
        at += b - a;
    }
    write(at, &out)
}

/// The keys as subtitles for ffmpeg to draw on a picture `w` by `h`, `start` seconds into the
/// clip and `len` long. The same places and sizes as KeysOverlay.tsx, in 1080ths of its short side.
pub fn subtitles(spans: &[Span], start: f64, len: f64, w: i64, h: i64, right: bool) -> String {
    let unit = 1080.0 / w.min(h).max(1) as f64;
    let (pw, ph) = (w as f64 * unit, h as f64 * unit);
    let x0 = if right { pw - 36.0 - 288.0 } else { 36.0 };
    let y0 = ph - 96.0 - 186.0;
    let time = |t: f64| {
        let cs = (t.max(0.0) * 100.0).round() as u64;
        format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
    };
    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {pw:.0}\nPlayResY: {ph:.0}\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: K,Segoe UI Semibold,34,&H00FFFFFF,&H00FFFFFF,&H00FFFFFF,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1\n\n[Events]\n\
         Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );
    let mut say = |layer: u8, from: f64, to: f64, text: String| out.push_str(&format!("Dialogue: {layer},{},{},K,,0,0,0,,{text}\n", time(from), time(to)));
    // Colours are BGR, and 00 is solid.
    const IDLE: &str = r"\1c&H17100D&\1a&H33&\3c&HFFFFFF&\3a&H99&\bord2";
    const DOWN: &str = r"\1c&HFFFFFF&\1a&H00&\3c&HFFFFFF&\3a&H00&\bord2";
    let shape = |look: &str, path: &str| format!(r"{{\an7\pos({x0:.1},{y0:.1}){look}\p1}}{path}");
    let words = |x: f64, y: f64, ink: &str, t: &str| format!(r"{{\an5\pos({:.1},{:.1})\1c&H{ink}&\bord0}}{t}", x0 + x, y0 + y);
    let caps = [('Q', "Q", 0.0, 0.0, 58.0), ('E', "E", 128.0, 0.0, 58.0), ('W', "W", 64.0, 0.0, 58.0), ('A', "A", 0.0, 64.0, 58.0), ('S', "S", 64.0, 64.0, 58.0), ('D', "D", 128.0, 64.0, 58.0), ('J', "Space", 0.0, 128.0, 186.0)];
    let downs = |key: char| spans.iter().filter(move |s| s.0 == key && s.2 > start && s.1 < start + len).map(move |s| (s.1 - start, (s.2 - start).min(len)));
    for (key, name, x, y, wide) in caps {
        let path = rounded(x, y, wide, 58.0, 8.0);
        say(0, 0.0, len, shape(IDLE, &path));
        say(1, 0.0, len, words(x + wide / 2.0, y + 29.0, "FFFFFF", name));
        for (from, to) in downs(key) {
            say(2, from, to, shape(DOWN, &path));
            say(3, from, to, words(x + wide / 2.0, y + 29.0, "17100D", name));
        }
    }
    say(0, 0.0, len, shape(IDLE, &rounded(208.0, 64.0, 80.0, 122.0, 38.0)));
    for (key, path) in [
        ('L', "m 247 65 b 226 65 209 82 209 103 l 209 114 l 247 114"),
        ('R', "m 249 65 b 270 65 287 82 287 103 l 287 114 l 249 114"),
    ] {
        for (from, to) in downs(key) {
            say(1, from, to, shape(r"\1c&HFFFFFF&\1a&H00&\bord0", path));
        }
    }
    say(2, 0.0, len, shape(r"\1c&HFFFFFF&\1a&H99&\bord0", "m 208 114 l 288 114 l 288 116 l 208 116 m 247 65 l 249 65 l 249 114 l 247 114"));
    say(3, 0.0, len, shape(r"\1c&H17100D&\1a&H00&\3c&HFFFFFF&\3a&H77&\bord2", &rounded(243.0, 80.0, 10.0, 20.0, 5.0)));
    out
}

/// A rounded box, in ASS drawing commands.
fn rounded(x: f64, y: f64, w: f64, h: f64, r: f64) -> String {
    let (k, e, s) = (r * 0.45, x + w, y + h);
    format!(
        "m {:.1} {y:.1} l {:.1} {y:.1} b {:.1} {y:.1} {e:.1} {:.1} {e:.1} {:.1} l {e:.1} {:.1} b {e:.1} {:.1} {:.1} {s:.1} {:.1} {s:.1} l {:.1} {s:.1} b {:.1} {s:.1} {x:.1} {:.1} {x:.1} {:.1} l {x:.1} {:.1} b {x:.1} {:.1} {:.1} {y:.1} {:.1} {y:.1}",
        x + r, e - r, e - k, y + k, y + r, s - r, s - k, e - k, e - r, x + r, x + k, s - k, s - r, y + r, y + k, x + k, x + r
    )
}

/// ffmpeg's filter that draws the subtitles in `file`.
pub fn filter(file: &std::path::Path) -> String {
    let path = file.to_string_lossy().replace('\\', "/").replace(':', r"\:").replace('\'', r"\'").replace('\'', r"'\''");
    format!("ass=filename='{path}'")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_survive_the_tag_and_a_cut() {
        let spans = vec![('W', 0.0, 4.25), ('D', 1.5, 2.0), ('L', 1.98, 2.02), ('Q', 6.0, 6.5), ('E', 7.0, 7.1), ('W', 9.0, 10.0)];
        let tag = write(10.0, &spans);
        let mut back = parse(&tag, 10.2);
        back.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(back, spans, "{tag}");
        assert!(parse(&tag, 7.0).is_empty(), "another length: an edit's copy");
        assert!(parse("junk", 1.0).is_empty() && parse("1.00:zz!W", 1.0).is_empty());
        // 1 to 3 s, then 9.5 to 10 s.
        let mut kept = parse(&cut(&tag, 10.0, &[(1.0, 3.0), (9.5, 10.0)]), 2.5);
        kept.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(kept.iter().map(|k| (k.0, (k.1 * 100.0).round(), (k.2 * 100.0).round())).collect::<Vec<_>>(), [('W', 0.0, 200.0), ('D', 50.0, 100.0), ('L', 98.0, 102.0), ('W', 200.0, 250.0)]);
        assert_eq!(write(10.0, &[]), "");
    }

    #[test]
    fn a_clip_starts_with_what_was_held() {
        let start = Instant::now() + Duration::from_secs(100);
        let at = |s: f64| if s < 0.0 { start - Duration::from_secs_f64(-s) } else { start + Duration::from_secs_f64(s) };
        SEEN.lock().unwrap().extend([(at(-3.0), 0, true), (at(-2.0), 3, true), (at(-1.0), 3, false), (at(2.0), 0, false), (at(4.0), 5, true)]);
        assert_eq!(parse(&tag_for(start, 5.0), 5.0), [('W', 0.0, 2.0), ('L', 4.0, 5.0)]);
        SEEN.lock().unwrap().clear();
        assert_eq!(tag_for(start, 5.0), "");
    }

    #[test]
    fn riots_games_are_never_read() {
        let on = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        assert!(off_limits("VALORANT", &on(&[])) && off_limits("League of Legends", &on(&[])) && off_limits("Teamfight Tactics", &on(&[])));
        assert!(off_limits("Counter-Strike 2", &on(&["cs2.exe", "valorant-win64-shipping.exe"])), "one left open behind");
        assert!(off_limits("Hades", &on(&["leagueclientux.exe"])));
        assert!(!off_limits("Counter-Strike 2", &on(&["cs2.exe", "vgtray.exe"])));
    }
}
