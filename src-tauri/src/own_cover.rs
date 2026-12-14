//! The cover your music app itself shows, for a song neither Apple Music nor Deezer has
//! (Settings → Discord, off until turned on). The app hands it to Windows for its media
//! controls, but Discord only shows pictures from the public internet, so it's uploaded to
//! Litterbox, which deletes it after 3 days. Only the picture is sent, named "cover": not
//! the song or its name. The same picture (an album's songs) is uploaded once.

use crate::listening::{now_ms, Song};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// Uploaded again a little before Litterbox deletes it (ms).
const KEPT: i64 = 71 * 3_600_000;
/// No real cover is bigger.
const MOST: usize = 8_000_000;

#[derive(Clone, PartialEq, Debug)]
enum Own {
    /// Being read and uploaded now.
    Asking,
    /// Its address, until then (ms since 1970).
    Done(String, i64),
    /// Nothing to show: not tried again until then.
    Not(i64),
}

static SONGS: Mutex<Option<HashMap<String, Own>>> = Mutex::new(None);
/// Pictures uploaded already: their address, until then.
static PICTURES: Mutex<Option<HashMap<Vec<u8>, (String, i64)>>> = Mutex::new(None);

/// The address of the song's own cover if it's up; otherwise starts on it and says None.
pub fn get(song: &Song) -> Option<String> {
    let id = format!("{}\n{}\n{}\n{}", song.app, song.title, song.artist, song.album);
    let now = now_ms();
    let mut songs = SONGS.lock().unwrap_or_else(|e| e.into_inner());
    let map = songs.get_or_insert_with(HashMap::new);
    match map.get(&id) {
        Some(Own::Done(url, until)) if *until > now => return Some(url.clone()),
        Some(Own::Asking) => return None,
        Some(Own::Not(until)) if *until > now => return None,
        _ => {}
    }
    if map.len() > 500 {
        map.retain(|_, o| matches!(o, Own::Asking));
    }
    map.insert(id.clone(), Own::Asking);
    let song = song.clone();
    std::thread::spawn(move || {
        let own = find(|| crate::listening::picture(&song), Duration::from_millis(1200), |p, kind| crate::upload::send_picture(p, kind, &Default::default()));
        SONGS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id, own);
    });
    None
}

/// Reads the picture and uploads it. The app changes the song's name first and its picture
/// a moment later, so it's read twice, `apart`: only one that stays is this song's (and a
/// song that's skipped is never uploaded).
fn find(read: impl Fn() -> Option<Vec<u8>>, apart: Duration, upload: impl FnOnce(Vec<u8>, &str) -> Result<String, String>) -> Own {
    std::thread::sleep(apart);
    let first = read();
    std::thread::sleep(apart);
    let Some(picture) = read().filter(|p| first.as_ref() == Some(p)) else { return Own::Not(now_ms() + 5_000) };
    let Some(kind) = kind(&picture).filter(|_| picture.len() <= MOST) else { return Own::Not(now_ms() + 3_600_000) };
    let now = now_ms();
    let known = |p: &Vec<u8>| PICTURES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(p).cloned()).filter(|(_, until)| *until > now);
    if let Some((url, until)) = known(&picture) {
        return Own::Done(url, until);
    }
    match upload(picture.clone(), kind) {
        Ok(url) => {
            let mut pictures = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
            let map = pictures.get_or_insert_with(HashMap::new);
            if map.len() > 50 {
                map.clear();
            }
            map.insert(picture, (url.clone(), now + KEPT));
            Own::Done(url, now + KEPT)
        }
        Err(e) => {
            crate::log!("[covers] {e}");
            Own::Not(now + 5 * 60_000)
        }
    }
}

/// What kind of picture it is, from its first bytes; None for anything else.
fn kind(p: &[u8]) -> Option<&'static str> {
    match p {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const NO_WAIT: Duration = Duration::ZERO;

    fn png(n: u8) -> Vec<u8> {
        vec![0x89, b'P', b'N', b'G', n]
    }

    #[test]
    fn a_picture_is_uploaded_once_for_all_its_songs() {
        let Own::Done(url, until) = find(|| Some(png(1)), NO_WAIT, |_, k| Ok(format!("https://x/1.{k}"))) else { panic!() };
        assert_eq!(url, "https://x/1.png");
        assert!(until > now_ms() + 70 * 3_600_000 && until < now_ms() + 72 * 3_600_000);
        assert_eq!(find(|| Some(png(1)), NO_WAIT, |_, _| panic!("uploaded again")), Own::Done(url, until));
    }

    #[test]
    fn nothing_is_uploaded_while_the_picture_is_still_changing() {
        let looks = Cell::new(1);
        let changing = || {
            looks.set(looks.get() + 1);
            Some(png(looks.get()))
        };
        assert!(matches!(find(changing, NO_WAIT, |_, _| panic!("uploaded")), Own::Not(_)));
        assert!(matches!(find(|| None, NO_WAIT, |_, _| panic!("uploaded")), Own::Not(_)), "skipped, or no picture");
        assert!(matches!(find(|| Some(b"<html>".to_vec()), NO_WAIT, |_, _| panic!("uploaded")), Own::Not(_)), "not a picture");
        assert!(matches!(find(|| Some([png(9), vec![0; MOST]].concat()), NO_WAIT, |_, _| panic!("uploaded")), Own::Not(_)), "far too big");
    }

    #[test]
    fn a_failed_upload_waits_before_the_next() {
        let Own::Not(until) = find(|| Some(png(200)), NO_WAIT, |_, _| Err("no".into())) else { panic!() };
        assert!(until > now_ms() + 4 * 60_000);
    }

    /// Reads the cover of the song playing now and uploads it (or the picture at COVER):
    /// cargo test --lib own_cover::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        let playing = crate::listening::now_playing().and_then(|s| crate::listening::picture(&s));
        println!("the app's own picture: {:?} bytes", playing.as_ref().map(Vec::len));
        let picture = playing.or_else(|| std::env::var("COVER").ok().and_then(|f| std::fs::read(f).ok())).expect("no picture");
        let kind = kind(&picture).expect("not a picture");
        println!("{:?}", crate::upload::send_picture(picture, kind, &Default::default()));
    }

    #[test]
    fn pictures_are_known_by_their_first_bytes() {
        assert_eq!(kind(&png(0)), Some("png"));
        assert_eq!(kind(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(kind(b"RIFF1234WEBPVP8"), Some("webp"));
        assert_eq!(kind(b""), None);
    }
}
