//! What you're listening to, for your Discord status (Settings → Sharing, off until turned
//! on): the music app, the song, who it's by and where in the song you are.
//!
//! Windows keeps this for its own media controls (the player in the volume flyout), so any
//! music app that shows up there works, with no sign-in and nothing asked of the app.
//! Only music apps count: a video in a browser is never shown. Songs go to the Discord app
//! on this PC and, only with album covers turned on, to be looked up (see `covers`). Their
//! names are never written to the log.

/// Music apps by a piece of the ID Windows knows them by (lowercase): a program's file name
/// ("Spotify.exe") or a Store app's package ("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App").
const APPS: &[(&str, &str)] = &[
    ("spotify", "Spotify"),
    ("applemusic", "Apple Music"),
    ("itunes", "iTunes"),
    ("tidal", "TIDAL"),
    ("qobuz", "Qobuz"),
    ("deezer", "Deezer"),
    ("amazon music", "Amazon Music"),
    ("amazonmusic", "Amazon Music"),
    ("youtube-music", "YouTube Music"),
    ("youtube music", "YouTube Music"),
    ("music.youtube.com", "YouTube Music"),
    ("soundcloud", "SoundCloud"),
    ("pandora", "Pandora"),
    ("plexamp", "Plexamp"),
    ("feishin", "Feishin"),
    ("foobar2000", "foobar2000"),
    ("musicbee", "MusicBee"),
    ("winamp", "Winamp"),
];

/// Each app's own icon, on the App Store (Discord fetches it; nothing is looked up here).
const ICONS: &[(&str, &str)] = &[
    ("Spotify", "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/83/10/7d/83107d9b-3ecb-2132-f8dd-eb762f30aeac/AppIcon-0-0-1x_U007epad-0-1-0-0-85-220.png/512x512bb.jpg"),
    ("Apple Music", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/ef/cf/1e/efcf1ef2-c20a-0363-c9eb-4f1de6bad7ec/musicValkyrie-0-0-1x_U007epad-0-1-0-85-220.png/512x512bb.jpg"),
    ("iTunes", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/ef/cf/1e/efcf1ef2-c20a-0363-c9eb-4f1de6bad7ec/musicValkyrie-0-0-1x_U007epad-0-1-0-85-220.png/512x512bb.jpg"),
    ("TIDAL", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/d6/b8/d6/d6b8d628-2e64-eb1b-b1ab-ca22d848a79e/AppIcon-0-0-1x_U007epad-0-1-0-85-220.png/512x512bb.jpg"),
    ("Deezer", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/45/b5/6f/45b56f9d-ef6b-d4a3-1fcb-fa5e87e84c1a/AppIcon-0-0-1x_U007epad-0-11-0-0-85-220.png/512x512bb.jpg"),
    ("Amazon Music", "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/ce/a3/c6/cea3c6f6-a0ba-6204-7bf1-a9eeb8f78b86/AppIcon-0-0-1x_U007epad-0-1-0-85-220.png/512x512bb.jpg"),
    ("YouTube Music", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/ed/e3/6e/ede36e3e-05fb-5b93-c24e-245a6cf19736/logo_youtube_music_2024_q4_color-0-0-1x_U007emarketing-0-0-0-7-0-0-0-85-220.png/512x512bb.jpg"),
    ("SoundCloud", "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/e5/4f/8d/e54f8dcb-452d-6085-d8de-ae7e13fa5b02/AppIcon-0-0-1x_U007epad-0-1-0-85-220.png/512x512bb.jpg"),
    ("Pandora", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/07/85/24/078524eb-e0aa-86b8-f926-bdefe678a668/AppIcon-0-0-1x_U007epad-0-1-0-0-85-220.png/512x512bb.jpg"),
    ("Plexamp", "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/f9/9c/5d/f99c5d72-7883-d8a4-be52-cb3c7df1f5e6/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/512x512bb.jpg"),
    ("Feishin", "https://raw.githubusercontent.com/jeffvli/feishin/development/assets/icons/icon.png"),
    ("foobar2000", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/e1/89/26/e18926b8-2895-5372-5902-0412c8aaf291/AppIcon-0-0-1x_U007emarketing-0-10-0-85-220.png/512x512bb.jpg"),
    ("Qobuz", "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/ca/5c/bb/ca5cbbab-69db-5820-850f-834ef13f38a7/AppIcon-Release-0-0-1x_U007epad-0-1-0-85-220.png/512x512bb.jpg"),
    ("Winamp", "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/70/7d/b2/707db2e2-78b2-1be2-41a4-4fee7cb2f021/Winamp_player_apple_icon-0-0-1x_U007epad-0-1-sRGB-85-220.png/512x512bb.jpg"),
];

pub fn icon(app: &str) -> Option<&'static str> {
    ICONS.iter().find(|(n, _)| *n == app).map(|(_, u)| *u)
}

/// Where each service searches for a song. They don't tell Windows which song of theirs
/// is playing, only its name.
const SEARCHES: &[(&str, &str)] = &[
    ("Spotify", "https://open.spotify.com/search/"),
    ("TIDAL", "https://tidal.com/search?q="),
    ("YouTube Music", "https://music.youtube.com/search?q="),
    ("Qobuz", "https://www.qobuz.com/us-en/search/tracks/"),
    ("Amazon Music", "https://music.amazon.com/search/"),
    ("SoundCloud", "https://soundcloud.com/search?q="),
    ("Pandora", "https://www.pandora.com/search/"),
];

/// What clicking the song opens: a search in the service it plays on, or for the rest
/// (Apple Music, Deezer, players of your own files) the page the cover's lookup found.
pub fn link(song: &Song, found: Option<&str>) -> Option<String> {
    let url = match SEARCHES.iter().find(|(n, _)| *n == song.app) {
        Some((_, search)) => format!("{search}{}", crate::covers::words(&song.artist, &song.title)),
        // Deezer's song on Apple Music is no use to someone with Deezer.
        None if song.app == "Deezer" => found.filter(|l| l.contains("deezer.com/"))?.to_string(),
        None => found?.to_string(),
    };
    // Discord takes no longer ones (and would turn the whole status down).
    (url.len() <= 256).then_some(url)
}

/// The music app a Windows media ID belongs to; None for browsers, video players and the rest.
pub fn app_name(id: &str) -> Option<&'static str> {
    let id = id.to_lowercase();
    APPS.iter().find(|(piece, _)| id.contains(piece)).map(|(_, name)| *name)
}

/// Is this "game" really a music app (Apple Music full screen looks like one)?
pub fn is_music_app(name: &str) -> bool {
    APPS.iter().any(|(_, n)| n.eq_ignore_ascii_case(name.trim()))
}

#[derive(Clone, PartialEq, Debug)]
pub struct Song {
    pub app: &'static str,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// When the song would have started, and when it will end, had it played straight
    /// through (ms since 1970): what Discord draws its progress bar from. With no end,
    /// Discord only counts up.
    pub times: Option<(i64, Option<i64>)>,
}

impl Song {
    /// The same song at the same place. The start is worked out from a position the app
    /// reports now and then, so it wobbles a little; only a real jump counts.
    pub fn same(&self, other: &Song) -> bool {
        let close = match (self.times, other.times) {
            (Some(a), Some(b)) => {
                let ends = match (a.1, b.1) {
                    (Some(x), Some(y)) => (x - y).abs() < 3000,
                    (x, y) => x == y,
                };
                ends && (a.0 - b.0).abs() < 3000
            }
            (None, None) => true,
            _ => false,
        };
        close && (self.app, &self.title, &self.artist, &self.album) == (other.app, &other.title, &other.artist, &other.album)
    }
}

impl Song {
    /// A song timed from when it came up (Feishin's) has no end: `length` from its lookup
    /// gives it one, for the progress bar. Played past that, the length was another
    /// version's, and it only counts up again. A length the app itself gives is never changed.
    pub fn ending(mut self, length: Option<i64>, now: i64) -> Song {
        if let (Some((start, None)), Some(length)) = (self.times, length)
            && start + length > now
        {
            self.times = Some((start, Some(start + length)));
        }
        self
    }
}

/// Apple Music puts the album after the artist ("Artist — Album") and leaves the album empty.
/// A music server's stand-in for a file with no album or artist ("[Unknown Album]") is nothing.
fn artist_album(artist: &str, album: &str) -> (String, String) {
    let known = |s: &str, stand_in: &str| if s.trim().eq_ignore_ascii_case(stand_in) { String::new() } else { s.to_string() };
    let (artist, album) = (&known(artist, "[Unknown Artist]"), &known(album, "[Unknown Album]"));
    match artist.split_once(" — ") {
        Some((a, b)) if album.trim().is_empty() => (a.trim().into(), b.trim().into()),
        _ => (artist.trim().into(), album.trim().into()),
    }
}

/// When the song started and ends, from a position that was right at `at` (all in ms).
/// None when the app doesn't say how long the song is, or what it says can't be right.
fn times(position: i64, length: i64, at: i64, now: i64) -> Option<(i64, Option<i64>)> {
    if length <= 0 || position < 0 || position > length {
        return None;
    }
    // An app that never says when: the position is from just now.
    let at = if at <= 0 || at > now { now } else { at };
    let start = at - position;
    // Past the end and still "playing": an old position, so no bar rather than a wrong one.
    (start + length > now).then_some((start, Some(start + length)))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Feishin tells Windows what's playing only with its "Enable media session" setting on
/// and not with its MPV player, but its window's title always has it:
/// "(3 / 12) Song — Artist — Feishin". Paused, something comes before the "(3 / 12)"
/// ("(Paused) ", in the app's language); in its private mode, something comes after the
/// name, and then nothing is shown. (song, artist), None when nothing is playing.
fn feishin_title(title: &str) -> Option<(&str, &str)> {
    let (place, rest) = title.strip_prefix('(')?.split_once(") ")?;
    let (index, count) = place.split_once(" / ")?;
    let number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if !number(index) || !number(count) {
        return None;
    }
    let (song, artist) = rest.strip_suffix(" — Feishin")?.rsplit_once(" — ")?;
    let (song, artist) = (song.trim(), artist.trim());
    (!song.is_empty()).then_some((song, artist))
}

/// How long Feishin's song has been playing when only its title says what's on: timed from
/// when the song came up, known only if Hindsight was looking then.
///
/// With its media session on, Feishin gives Windows the exact place and length, but stops
/// when a song repeats (it plays on, and Windows hears nothing more). So what it said is
/// kept, and the song carried on from there, over again each time it ends.
#[derive(Default)]
struct Timed {
    /// As its title has it.
    song: (String, String),
    /// What Windows was told about this song.
    heard: Option<Song>,
    start: Option<i64>,
    /// Played so far when it was last seen playing (ms).
    played: i64,
    playing: bool,
    /// Last look with Feishin open (ms since 1970).
    seen: i64,
    /// Exact lengths heard (ms).
    lengths: std::collections::HashMap<(String, String), i64>,
}

impl Timed {
    /// Looks are 1 to 4 seconds apart; longer without one (a game was on), and where the song
    /// is now is anyone's guess.
    const GAP: i64 = 15_000;

    /// What Feishin told Windows, with the place worked out here when it leaves that out
    /// (as it does between a song's end and its start over).
    fn hear(&mut self, titles: &[String], song: Song, now: i64) -> Song {
        let Some((start, Some(end))) = song.times else {
            let times = self.look(titles, now).filter(|s| s.title == song.title).and_then(|s| s.times);
            return Song { times, ..song };
        };
        // The title changes at its own moment: only when both have the same song.
        if let Some((title, artist)) = titles.iter().find_map(|t| feishin_title(t)).filter(|t| t.0 == song.title) {
            self.song = (title.to_string(), artist.to_string());
            if self.lengths.len() > 500 {
                self.lengths.clear();
            }
            self.lengths.insert(self.song.clone(), end - start);
            (self.start, self.played, self.playing, self.seen) = (Some(start), now - start, true, now);
            self.heard = Some(song.clone());
        }
        song
    }

    fn look(&mut self, titles: &[String], now: i64) -> Option<Song> {
        let watched = now - self.seen < Self::GAP && now >= self.seen;
        if titles.is_empty() {
            *self = Timed { lengths: std::mem::take(&mut self.lengths), ..Timed::default() };
            return None;
        }
        self.seen = now;
        let Some((title, artist)) = titles.iter().find_map(|t| feishin_title(t)) else {
            self.playing = false;
            return None;
        };
        if (self.song.0.as_str(), self.song.1.as_str()) != (title, artist) {
            self.song = (title.to_string(), artist.to_string());
            self.heard = None;
            self.start = watched.then_some(now);
        } else if !watched {
            self.start = None;
        } else if !self.playing {
            // Played on after a pause.
            self.start = self.start.map(|_| now - self.played);
        }
        let length = self.lengths.get(&self.song).copied().filter(|l| *l > 0);
        // Still playing past its end: it's on repeat.
        if let (Some(start), Some(length)) = (self.start, length)
            && now >= start + length
        {
            self.start = Some(start + (now - start) / length * length);
        }
        self.playing = true;
        self.played = self.start.map_or(0, |s| now - s);
        let times = self.start.map(|s| (s, length.map(|l| s + l)));
        Some(match &self.heard {
            Some(song) => Song { times, ..song.clone() },
            None => Song { app: "Feishin", title: title.into(), artist: artist.into(), album: String::new(), times },
        })
    }
}

/// The song playing in Feishin: what Windows was told (`heard`), or else its window's title.
fn feishin(heard: Option<Song>) -> Option<Song> {
    static TIMED: std::sync::Mutex<Option<Timed>> = std::sync::Mutex::new(None);
    let titles = crate::games::window_titles_of("feishin");
    let mut timed = TIMED.lock().unwrap_or_else(|e| e.into_inner());
    let timed = timed.get_or_insert_with(Timed::default);
    match heard {
        Some(song) => Some(timed.hear(&titles, song, now_ms())),
        None => timed.look(&titles, now_ms()),
    }
}

/// `playing`, given up on after 3 seconds (a music app that hangs mustn't hold up the
/// Discord status), and not asked again until that one has come back.
pub fn now_playing() -> Option<Song> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::SeqCst) {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let song = match playing() {
            Some(s) if s.app != "Feishin" => Some(s),
            heard => feishin(heard),
        };
        ASKING.store(false, Ordering::SeqCst);
        let _ = tx.send(song);
    });
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok().flatten()
}

/// The picture the song's app gave Windows for it, if that song is still the one there.
#[cfg(windows)]
pub fn picture(song: &Song) -> Option<Vec<u8>> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    use windows::Storage::Streams::DataReader;
    let sessions = Manager::RequestAsync().ok()?.get().ok()?.GetSessions().ok()?;
    for s in sessions {
        if s.SourceAppUserModelId().ok().and_then(|id| app_name(&id.to_string_lossy())) != Some(song.app) {
            continue;
        }
        let Some(p) = s.TryGetMediaPropertiesAsync().ok().and_then(|o| o.get().ok()) else { continue };
        if p.Title().ok()?.to_string_lossy().trim() != song.title {
            continue;
        }
        let stream = p.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
        let size = u32::try_from(stream.Size().ok()?).ok().filter(|s| (1..=8_000_000).contains(s))?;
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let got = reader.LoadAsync(size).ok()?.get().ok()?;
        let mut bytes = vec![0u8; got as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        return Some(bytes);
    }
    None
}
#[cfg(not(windows))]
pub fn picture(_song: &Song) -> Option<Vec<u8>> {
    None
}

/// The song playing right now in a music app. Paused or stopped: None.
#[cfg(windows)]
pub fn playing() -> Option<Song> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    /// Windows counts in 100 ns steps from 1601.
    const TO_1970_MS: i64 = 11_644_473_600_000;
    let sessions = Manager::RequestAsync().ok()?.get().ok()?.GetSessions().ok()?;
    for s in sessions {
        let Some(app) = s.SourceAppUserModelId().ok().and_then(|id| app_name(&id.to_string_lossy())) else { continue };
        if s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()) != Ok(Status::Playing) {
            continue;
        }
        let Some(p) = s.TryGetMediaPropertiesAsync().ok().and_then(|o| o.get().ok()) else { continue };
        let text = |t: windows::core::Result<windows::core::HSTRING>| t.map(|t| t.to_string_lossy()).unwrap_or_default();
        let title = text(p.Title()).trim().to_string();
        if title.is_empty() {
            continue;
        }
        let (artist, album) = artist_album(&text(p.Artist()), &text(p.AlbumTitle()));
        let now = now_ms();
        let times = s.GetTimelineProperties().ok().and_then(|t| {
            let (from, to) = (t.StartTime().ok()?.Duration / 10_000, t.EndTime().ok()?.Duration / 10_000);
            let at = t.LastUpdatedTime().ok()?.UniversalTime / 10_000 - TO_1970_MS;
            times(t.Position().ok()?.Duration / 10_000 - from, to - from, at, now)
        });
        return Some(Song { app, title, artist, album, times });
    }
    None
}
/// Linux / macOS: MPRIS and Now Playing are phase 4.
#[cfg(not(windows))]
pub fn playing() -> Option<Song> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_apps_count_and_browsers_do_not() {
        for (id, name) in [
            ("Spotify.exe", "Spotify"),
            ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify"),
            ("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", "Apple Music"),
            ("com.squirrel.TIDAL.TIDAL", "TIDAL"),
            ("com.squirrel.Qobuz.Qobuz", "Qobuz"),
            ("org.jeffvli.feishin", "Feishin"),
        ] {
            assert_eq!(app_name(id), Some(name), "{id}");
        }
        for id in ["chrome.exe", "MSEdge", "firefox.exe", "308046B0AF4A39CB", "vlc.exe", "Discord.exe", ""] {
            assert_eq!(app_name(id), None, "{id}");
        }
        assert!(is_music_app("Apple Music") && is_music_app("apple music"));
        assert!(!is_music_app("Valorant") && !is_music_app("Music Racer"));
    }

    #[test]
    fn the_start_comes_from_the_position_and_when_it_was_right() {
        // 60 s in, said 10 s ago: started 70 s ago.
        assert_eq!(times(60_000, 200_000, 990_000, 1_000_000), Some((930_000, Some(1_130_000))));
        // No time given, or one in the future: the position is from now.
        assert_eq!(times(60_000, 200_000, -5, 1_000_000), Some((940_000, Some(1_140_000))));
        assert_eq!(times(60_000, 200_000, 2_000_000, 1_000_000), Some((940_000, Some(1_140_000))));
        // No length, a position past the end, or one gone stale: no bar.
        assert_eq!(times(0, 0, 0, 1_000_000), None);
        assert_eq!(times(300_000, 200_000, 0, 1_000_000), None);
        assert_eq!(times(60_000, 200_000, 500_000, 1_000_000), None);
    }

    #[test]
    fn apple_musics_artist_line_is_split() {
        assert_eq!(artist_album("Artist — Album", ""), ("Artist".into(), "Album".into()));
        assert_eq!(artist_album("Artist", "Album"), ("Artist".into(), "Album".into()));
        assert_eq!(artist_album("skeler.", "[Unknown Album]"), ("skeler.".into(), String::new()));
        assert_eq!(artist_album("[Unknown Artist]", "Unknown"), (String::new(), "Unknown".into()));
        assert_eq!(artist_album("A — B", "Album"), ("A — B".into(), "Album".into()));
    }

    #[test]
    fn a_wobble_is_the_same_song_and_a_skip_is_not() {
        let a = Song { app: "TIDAL", title: "T".into(), artist: "A".into(), album: String::new(), times: Some((1000, Some(201_000))) };
        assert!(a.same(&Song { times: Some((2500, Some(202_500))), ..a.clone() }));
        assert!(!a.same(&Song { times: Some((31_000, Some(231_000))), ..a.clone() }));
        assert!(!a.same(&Song { title: "Next".into(), ..a.clone() }));
        assert!(!a.same(&Song { times: None, ..a.clone() }));
        assert!(!a.same(&Song { times: Some((1000, None)), ..a.clone() }));
    }

    #[test]
    fn a_looked_up_length_only_fills_in_a_missing_end() {
        let s = |times| Song { app: "Feishin", title: "T".into(), artist: "A".into(), album: String::new(), times };
        assert_eq!(s(Some((1000, None))).ending(Some(127_000), 5000).times, Some((1000, Some(128_000))));
        assert_eq!(s(Some((1000, None))).ending(None, 5000).times, Some((1000, None)));
        assert_eq!(s(Some((1000, None))).ending(Some(127_000), 128_000).times, Some((1000, None)), "played past it");
        assert_eq!(s(Some((1000, Some(90_000)))).ending(Some(127_000), 5000).times, Some((1000, Some(90_000))), "the app knows better");
        assert_eq!(s(None).ending(Some(127_000), 5000).times, None, "no telling where it is");
    }

    #[test]
    fn a_song_opens_in_its_own_service() {
        let s = |app| Song { app, title: "T & U?".into(), artist: "A".into(), album: String::new(), times: None };
        let apple = Some("https://music.apple.com/us/album/t/1?i=2");
        assert_eq!(link(&s("Spotify"), apple).as_deref(), Some("https://open.spotify.com/search/A%20T%20%26%20U%3F"));
        assert_eq!(link(&s("Spotify"), None), link(&s("Spotify"), apple), "a search needs no lookup");
        assert_eq!(link(&s("Feishin"), apple).as_deref(), apple);
        assert_eq!(link(&s("Feishin"), None), None);
        assert_eq!(link(&s("Deezer"), apple), None);
        assert!(link(&s("Deezer"), Some("https://www.deezer.com/track/1")).is_some());
        assert_eq!(link(&Song { title: "夜".repeat(60), ..s("Spotify") }, None), None, "too long for Discord");
        assert!(SEARCHES.iter().all(|(n, _)| APPS.iter().any(|(_, a)| a == n)));
    }

    #[test]
    fn feishins_title_says_the_song_only_while_it_plays() {
        assert_eq!(feishin_title("(1 / 1) Around The World — Skeler — Feishin"), Some(("Around The World", "Skeler")));
        assert_eq!(feishin_title("(3 / 120) A — B — C (Live) — Someone — Feishin"), Some(("A — B — C (Live)", "Someone")));
        for t in ["Feishin", "", "(Paused) (1 / 1) A — B — Feishin", "(Pausiert) (1 / 1) A — B — Feishin", "(1 / 1) A — B — Feishin (Private mode)", "(Live) A — B — Feishin", "(1 / 1) A"] {
            assert_eq!(feishin_title(t), None, "{t}");
        }
    }

    #[test]
    fn feishins_song_is_timed_from_when_it_came_up() {
        let playing = |s: &str| vec![format!("(1 / 2) {s} — B — Feishin")];
        let paused = |s: &str| vec![format!("(Paused) (1 / 2) {s} — B — Feishin")];
        let start = |s: Option<Song>| s.expect("playing").times.map(|t| t.0);
        let mut t = Timed::default();
        let n = 1_000_000_000;
        // Already playing at the first look: no telling where in the song it is.
        assert_eq!(start(t.look(&playing("One"), n)), None);
        assert_eq!(start(t.look(&playing("One"), n + 4000)), None);
        // The next one came up while looking.
        assert_eq!(start(t.look(&playing("Two"), n + 8000)), Some(n + 8000));
        assert_eq!(start(t.look(&playing("Two"), n + 12_000)), Some(n + 8000));
        // A pause doesn't count: 4 s played, then on again 8 s later.
        assert!(t.look(&paused("Two"), n + 16_000).is_none());
        assert_eq!(start(t.look(&playing("Two"), n + 20_000)), Some(n + 16_000));
        // A game in between, with nobody looking: not known any more.
        assert_eq!(start(t.look(&playing("Two"), n + 900_000)), None);
        // Closed and opened again.
        assert!(t.look(&[], n + 904_000).is_none());
        assert_eq!(start(t.look(&playing("Two"), n + 908_000)), None);
    }

    #[test]
    fn a_song_on_repeat_starts_its_bar_over() {
        let titles = |s: &str| vec![format!("(1 / 1) {s} — B, C — Feishin")];
        let n = 1_000_000_000;
        let heard = Song { app: "Feishin", title: "One".into(), artist: "B".into(), album: "L".into(), times: Some((n - 60_000, Some(n + 40_000))) };
        let mut t = Timed::default();
        // Opened in the middle of the song: Feishin told Windows where it is.
        assert_eq!(t.hear(&titles("One"), heard.clone(), n), heard);
        // It stops telling before the end: carried on, with the artist and album it gave.
        assert_eq!(t.look(&titles("One"), n + 10_000), Some(heard.clone()));
        // Between the end and the start over, it says nothing of the place.
        t.seen = n + 35_000;
        let over = t.hear(&titles("One"), Song { times: None, ..heard.clone() }, n + 41_000);
        assert_eq!(over.times, Some((n + 40_000, Some(n + 140_000))));
        // Twice more round, then a pause of 5 s.
        t.seen = n + 249_000;
        assert_eq!(t.look(&titles("One"), n + 250_000).unwrap().times, Some((n + 240_000, Some(n + 340_000))));
        assert!(t.look(&["(Paused) (1 / 1) One — B, C — Feishin".into()], n + 251_000).is_none());
        assert_eq!(t.look(&titles("One"), n + 255_000).unwrap().times, Some((n + 245_000, Some(n + 345_000))));
        // Another song: nothing of the old one stays. Back to the first: its length is known.
        let two = t.look(&titles("Two"), n + 256_000).unwrap();
        assert_eq!((two.artist.as_str(), two.album.as_str(), two.times), ("B, C", "", Some((n + 256_000, None))));
        assert_eq!(t.look(&titles("One"), n + 260_000).unwrap().times, Some((n + 260_000, Some(n + 360_000))));
    }

    /// What's playing on this PC now (lengths only, no names):
    /// cargo test --lib listening::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        match now_playing() {
            Some(s) => println!("{}: title {} letters, artist {}, album {}, times {:?}", s.app, s.title.len(), s.artist.len(), s.album.len(), s.times),
            None => println!("nothing playing in a music app"),
        }
        // A look happens every second while a song plays: it has to cost next to nothing.
        let from = std::time::Instant::now();
        for _ in 0..50 {
            let _ = (crate::games::running_game(), now_playing());
        }
        println!("one look: {:.1} ms", from.elapsed().as_secs_f64() * 20.0);
    }
}
