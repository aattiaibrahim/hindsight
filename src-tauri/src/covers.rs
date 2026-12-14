//! Album covers for the song on your Discord status (Settings → Discord, off until turned
//! on). Discord only shows pictures from the public internet, so a cover from a song's file
//! or your own music server can't be used: the song is looked up by its name and artist on
//! Apple Music's and then Deezer's public search, and their picture's address is used.
//!
//! Only the song's name and artist are sent, once per song each time Hindsight runs, and
//! neither is written to the log. A wrong cover is worse than none, so the match is strict;
//! a song neither has (a remix only on SoundCloud, say) shows its artist's picture instead.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Debug)]
pub struct Cover {
    pub url: String,
    pub album: String,
    /// How long the song is (ms), if it's the very same name: another release's can differ.
    pub length: Option<i64>,
    /// The song's own page on the service that had it.
    pub link: Option<String>,
    /// It's only the artist's picture: the song's cover wasn't found.
    pub artist: bool,
}

enum Looked {
    /// Being looked up now.
    Asking,
    Done(Option<Cover>),
    /// No answer (offline, or asked too often): tried again a minute later.
    Failed(Instant),
}

static LOOKED: Mutex<Option<HashMap<String, Looked>>> = Mutex::new(None);

/// The cover for a song. A song not seen before is looked up, waiting up to `wait` for it,
/// so the status can come up with its cover rather than change a moment later. Not found
/// by then: None, and a later call has it. `deezer`: asks Deezer first, for its link.
pub fn get(title: &str, artist: &str, album: &str, deezer: bool, wait: Duration) -> Option<Cover> {
    let until = Instant::now() + wait;
    let (id, asked) = match ask(title, artist, album, deezer) {
        Ok(known) => return known,
        Err(asked) => asked,
    };
    while asked && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
        match LOOKED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&id)) {
            Some(Looked::Asking) => {}
            Some(Looked::Done(c)) => return c.clone(),
            _ => return None,
        }
    }
    None
}

/// The song was looked up, so no cover means there's none to find (not that it's still
/// being looked for, or that nobody answered).
pub fn looked_up(title: &str, artist: &str, album: &str, deezer: bool) -> bool {
    key(title).is_empty() || key(artist).is_empty() || matches!(LOOKED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&place(title, artist, album, deezer))), Some(Looked::Done(_)))
}

fn place(title: &str, artist: &str, album: &str, deezer: bool) -> String {
    format!("{}\n{}\n{}\n{deezer}", key(title), key(artist), key(album))
}

/// What's known of a song's cover, or Err with its place in LOOKED: being looked up, and
/// whether this call is what started that.
fn ask(title: &str, artist: &str, album: &str, deezer: bool) -> Result<Option<Cover>, (String, bool)> {
    if key(title).is_empty() || key(artist).is_empty() {
        return Ok(None);
    }
    let id = place(title, artist, album, deezer);
    let mut looked = LOOKED.lock().unwrap_or_else(|e| e.into_inner());
    let map = looked.get_or_insert_with(HashMap::new);
    match map.get(&id) {
        Some(Looked::Done(c)) => return Ok(c.clone()),
        Some(Looked::Asking) => return Err((id, false)),
        Some(Looked::Failed(at)) if at.elapsed() < Duration::from_secs(60) => return Ok(None),
        _ => {}
    }
    if map.len() > 500 {
        map.retain(|_, l| matches!(l, Looked::Asking));
    }
    map.insert(id.clone(), Looked::Asking);
    let (title, artist, album) = (title.to_string(), artist.to_string(), album.to_string());
    let place = id.clone();
    std::thread::spawn(move || {
        let result = match look_up(&title, &artist, &album, deezer) {
            Ok(c) => Looked::Done(c),
            Err(e) => {
                crate::log!("[covers] {e}");
                Looked::Failed(Instant::now())
            }
        };
        LOOKED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(place, result);
    });
    Err((id, true))
}

/// One search result.
struct Found {
    title: String,
    artist: String,
    cover: Cover,
}

fn look_up(title: &str, artist: &str, album: &str, deezer_first: bool) -> Result<Option<Cover>, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).user_agent("Hindsight").build().map_err(|_| "couldn't start a lookup".to_string())?;
    // The error never carries the address: it has the song in it.
    let ask = |who: &str, url: &str| -> Result<Value, String> {
        let r = client.get(url).send().map_err(|_| format!("{who} didn't answer"))?;
        if !r.status().is_success() {
            return Err(format!("{who} said {}", r.status().as_u16()));
        }
        r.json().map_err(|_| format!("{who}'s answer made no sense"))
    };
    let words = words(artist, title);
    let apple = || ask("Apple Music", &format!("https://itunes.apple.com/search?media=music&entity=song&limit=25&term={words}")).map(|j| apple_songs(&j));
    let deezer = || ask("Deezer", &format!("https://api.deezer.com/search?limit=25&q={words}")).map(|j| deezer_songs(&j));
    let first = if deezer_first { deezer() } else { apple() };
    if let Ok(songs) = &first
        && let Some(c) = best(songs, title, artist, album)
    {
        return Ok(Some(c));
    }
    let second = if deezer_first { apple() } else { deezer() };
    if let Ok(songs) = &second
        && let Some(c) = best(songs, title, artist, album)
    {
        return Ok(Some(c));
    }
    // "No such song" only when both were really asked.
    first.and(second)?;
    ask("Deezer", &format!("https://api.deezer.com/search/artist?limit=25&q={}", self::words(artist, ""))).map(|j| artist_picture(&j, artist))
}

/// The picture of the artist of exactly this name (the one with the most fans, if several
/// have it), as a cover with nothing else known about the song.
fn artist_picture(j: &Value, artist: &str) -> Option<Cover> {
    let artist = key(artist);
    j["data"]
        .as_array()?
        .iter()
        .filter(|a| key(&text(&a["name"])) == artist)
        .filter_map(|a| {
            // With no picture of them, Deezer's address has nothing where its name goes.
            let url = address(&text(&a["picture_big"]), "dzcdn.net").filter(|u| !u.contains("/artist//"))?;
            Some((a["nb_fan"].as_i64().unwrap_or(0), url))
        })
        .max_by_key(|(fans, _)| *fans)
        .map(|(_, url)| Cover { url, album: String::new(), length: None, link: None, artist: true })
}

/// "artist title" for a search address.
pub fn words(artist: &str, title: &str) -> String {
    format!("{artist} {title}").trim().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// A picture's or song's address, only on the two services' own hosts, and no longer than
/// Discord takes.
fn address(url: &str, host: &str) -> Option<String> {
    let at = url.strip_prefix("https://")?.split('/').next()?;
    ((at == host || at.ends_with(&format!(".{host}"))) && url.len() <= 256).then(|| url.to_string())
}

fn apple_songs(j: &Value) -> Vec<Found> {
    let all = j["results"].as_array().into_iter().flatten();
    all.filter_map(|r| {
        let url = address(&text(&r["artworkUrl100"]).replace("/100x100bb.", "/512x512bb."), "mzstatic.com")?;
        Some(Found { title: text(&r["trackName"]), artist: text(&r["artistName"]), cover: Cover { url, album: text(&r["collectionName"]), length: r["trackTimeMillis"].as_i64().filter(|l| *l > 0), link: address(text(&r["trackViewUrl"]).trim_end_matches("&uo=4"), "music.apple.com"), artist: false } })
    })
    .collect()
}

fn deezer_songs(j: &Value) -> Vec<Found> {
    let all = j["data"].as_array().into_iter().flatten();
    all.filter_map(|r| {
        let url = address(&text(&r["album"]["cover_big"]), "dzcdn.net")?;
        Some(Found { title: text(&r["title"]), artist: text(&r["artist"]["name"]), cover: Cover { url, album: text(&r["album"]["title"]), length: r["duration"].as_i64().filter(|l| *l > 0).map(|l| l * 1000), link: address(&text(&r["link"]), "deezer.com"), artist: false } })
    })
    .collect()
}

/// The first of the closest matches: the album you're playing from, then the very same
/// name, then one that only adds something in brackets.
fn best(songs: &[Found], title: &str, artist: &str, album: &str) -> Option<Cover> {
    let album = key(album);
    songs
        .iter()
        .filter(|f| same_artist(&f.artist, artist))
        .filter_map(|f| {
            let name = closeness(&f.title, title)?;
            let other_album = album.is_empty() || key(&f.cover.album) != album;
            Some(((other_album, name), f))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|((_, name), f)| Cover { length: f.cover.length.filter(|_| name == 0), ..f.cover.clone() })
}

/// Letters and numbers only, lowercase, without accents ("Cafuné" is "cafune").
fn key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'à'..='å' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ñ' => 'n',
            'ò'..='ö' | 'ø' => 'o',
            'ù'..='ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c => c,
        })
        .collect()
}

/// A song's name without what's in brackets, after " - " or after "feat.".
fn plain(title: &str) -> String {
    let lower = title.to_lowercase();
    let end = ["(", "[", " - ", " feat. ", " ft. ", " featuring "].iter().filter_map(|m| lower.find(m)).filter(|i| *i > 0).min();
    // Lowercasing can change a letter's length; then the whole name is compared.
    end.and_then(|i| lower.get(..i)).map(key).unwrap_or_else(|| key(title))
}

/// Words that make it another recording, with its own cover.
const OTHER_VERSIONS: &[&str] = &[
    "remix", "live", "cover", "karaoke", "instrumental", "acoustic", "sped up", "slowed", "nightcore", "mix", "edit", "version", "vip", "flip", "bootleg", "rework", "tribute", "demo", "8d",
];

/// How close a found name is to the song's: 0 the same, 1 only an addition that isn't
/// another version. None: another song.
fn closeness(found: &str, title: &str) -> Option<u8> {
    if key(found) == key(title) {
        return Some(0);
    }
    let versions = |s: &str| {
        let s = s.to_lowercase();
        let words: Vec<&str> = s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        let spaced = format!(" {} ", words.join(" "));
        OTHER_VERSIONS.iter().filter(|v| spaced.contains(&format!(" {v} "))).copied().collect::<Vec<_>>()
    };
    let name = plain(title);
    // A remix of it by someone else is a different one too: those need the very same name.
    (!name.is_empty() && plain(found) == name && versions(found).is_empty() && versions(title).is_empty()).then_some(1)
}

/// One of the artists is the same ("Skeler & Juche" for "Skeler").
fn same_artist(found: &str, artist: &str) -> bool {
    if key(found) == key(artist) {
        return true;
    }
    let parts = |s: &str| -> Vec<String> {
        let mut s = format!(" {} ", s.to_lowercase());
        for between in [" feat. ", " ft. ", " featuring ", " x ", " and ", " with ", "&", ";", "/", "•", "·", "、"] {
            s = s.replace(between, ",");
        }
        s.split(',').map(key).filter(|k| !k.is_empty()).collect()
    };
    let theirs = parts(found);
    parts(artist).iter().any(|a| theirs.contains(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(title: &str, artist: &str, album: &str) -> Found {
        Found { title: title.into(), artist: artist.into(), cover: Cover { url: format!("https://x/{title}/{album}"), album: album.into(), length: Some(200_000), link: None, artist: false } }
    }

    #[test]
    fn the_same_song_matches_and_another_version_does_not() {
        assert_eq!(closeness("Around the World", "Around The World"), Some(0));
        assert_eq!(closeness("Tokyo Drift (Fast & Furious) [From \"The Soundtrack\"]", "Tokyo Drift"), Some(1));
        assert_eq!(closeness("One More Time", "One More Time (feat. Someone)"), Some(1));
        assert_eq!(closeness("Song - 2011 Remaster", "Song"), Some(1));
        assert_eq!(closeness("Blinding Lights (Remix)", "Blinding Lights"), None);
        assert_eq!(closeness("Blinding Lights (Live)", "Blinding Lights"), None);
        assert_eq!(closeness("Blinding Lights", "Blinding Lights (Sped Up)"), None);
        assert_eq!(closeness("Song (A Remix)", "Song (B Remix)"), None);
        assert_eq!(closeness("Song (A Remix)", "Song (A Remix)"), Some(0));
        assert_eq!(closeness("Around the World Again", "Around the World"), None);
        // Names that aren't in the Latin alphabet count as well.
        assert_eq!(closeness("夜に駆ける", "夜に駆ける"), Some(0));
        assert_eq!(closeness("夜に駆ける", "群青"), None);
    }

    #[test]
    fn one_shared_artist_is_enough_and_a_lookalike_is_not() {
        assert!(same_artist("Skeler & Juche", "Skeler"));
        assert!(same_artist("cafune", "Cafuné"));
        assert!(same_artist("Tyler, The Creator", "Tyler, The Creator"));
        assert!(same_artist("A", "A • B"));
        assert!(!same_artist("Skelerton", "Skeler"));
        assert!(!same_artist("Piano Tribute Players", "Skeler"));
    }

    #[test]
    fn the_album_being_played_wins_then_the_exact_name() {
        let songs = [found("Song (Bonus)", "A", "Extras"), found("Song", "B", "Other"), found("Song", "A", "Single"), found("Song", "A", "The Album")];
        assert_eq!(best(&songs, "Song", "A", "").unwrap().album, "Single");
        assert_eq!(best(&songs, "Song", "A", "The Album").unwrap().album, "The Album");
        assert!(best(&songs, "Song", "C", "").is_none());
        // A length only from the very same name: "Song (Bonus)" may well be longer.
        assert_eq!(best(&songs, "Song", "A", "").unwrap().length, Some(200_000));
        assert_eq!(best(&songs[..1], "Song", "A", "").unwrap().length, None);
        assert!(best(&songs, "Another", "A", "").is_none());
    }

    #[test]
    fn answers_are_read_and_only_the_services_own_pictures_used() {
        let j = serde_json::json!({ "results": [
            { "trackName": "T", "artistName": "A", "collectionName": "L", "trackTimeMillis": 127_000, "trackViewUrl": "https://music.apple.com/us/album/t/1?i=2&uo=4", "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/a.jpg/100x100bb.jpg" },
            { "trackName": "T", "artistName": "A", "artworkUrl100": "https://mzstatic.com.evil.example/a.jpg" },
            { "trackName": "T", "artistName": "A" },
        ] });
        let s = apple_songs(&j);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].cover, Cover { url: "https://is1-ssl.mzstatic.com/image/thumb/a.jpg/512x512bb.jpg".into(), album: "L".into(), length: Some(127_000), link: Some("https://music.apple.com/us/album/t/1?i=2".into()), artist: false });
        let d = serde_json::json!({ "data": [{ "title": "T", "duration": 127, "link": "https://www.deezer.com/track/1", "artist": { "name": "A" }, "album": { "title": "L", "cover_big": "https://cdn-images.dzcdn.net/images/cover/1/500x500.jpg" } }] });
        assert_eq!(deezer_songs(&d).len(), 1);
        assert_eq!(deezer_songs(&d)[0].cover.link.as_deref(), Some("https://www.deezer.com/track/1"));
        assert_eq!(address("https://deezer.com.evil.example/track/1", "deezer.com"), None);
        assert_eq!(address("http://www.deezer.com/track/1", "deezer.com"), None);
        assert_eq!(deezer_songs(&d)[0].cover.length, Some(127_000), "seconds there");
        assert!(deezer_songs(&serde_json::json!({ "error": { "code": 4 } })).is_empty());
    }

    #[test]
    fn an_artists_picture_needs_their_exact_name() {
        let a = |name: &str, fans: i64, id: &str| serde_json::json!({ "name": name, "nb_fan": fans, "picture_big": format!("https://cdn-images.dzcdn.net/images/artist/{id}/500x500.jpg") });
        let j = serde_json::json!({ "data": [a("Lorna Shore", 70_000, "x"), a("Lorn", 10, "small"), a("Lorn", 28_000, "big"), a("Empty", 5, "")] });
        assert_eq!(artist_picture(&j, "lorn.").unwrap().url, "https://cdn-images.dzcdn.net/images/artist/big/500x500.jpg");
        assert_eq!(artist_picture(&j, "Lor"), None);
        assert_eq!(artist_picture(&j, "Empty"), None, "Deezer's blank picture");
        assert_eq!(artist_picture(&serde_json::json!({ "error": {} }), "Lorn"), None);
    }

    /// Real lookups: cargo test --lib covers::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        for (t, a, want) in [
            ("Around The World", "Skeler", true),
            ("Around the World", "Daft Punk", true),
            ("Blinding Lights", "The Weeknd", true),
            ("Resonance", "HOME", true),
            ("Midnight City", "M83", true),
            ("Tokyo Drift", "Teriyaki Boyz", true),
            ("Tek It", "Cafuné", true),
            ("Dishonored 2 Main Theme", "Daniel Licht", true),
            ("Not A Real Song Zzqx", "Nobody Qwv", false),
        ] {
            let from = Instant::now();
            let c = get(t, a, "", false, Duration::from_secs(8));
            println!("{t} / {a}: {} ms, {:?}", from.elapsed().as_millis(), c.as_ref().map(|c| (&c.album, c.length, &c.link)));
            assert_eq!(c.is_some(), want, "{t}");
            assert!(c.is_none_or(|c| c.link.is_some()), "{t}: no link");
        }
        let r = get("Acid Rain (Skeler Remix)", "skeler.", "", false, Duration::from_secs(8)).expect("the artist's picture");
        println!("a remix neither has: {r:?}");
        assert!(r.url.contains("/artist/") && r.length.is_none() && r.link.is_none());
        let d = get("Around the World", "Daft Punk", "", true, Duration::from_secs(8)).unwrap();
        assert!(d.link.unwrap().contains("deezer.com/"), "Deezer's link for Deezer");
    }
}
