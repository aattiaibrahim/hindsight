//! What you're listening to, for your Discord status (Settings → Sharing, off until turned
//! on): the music app, the song, who it's by and where in the song you are.
//!
//! Windows keeps this for its own media controls (the player in the volume flyout), so any
//! music app that shows up there works, with no sign-in and nothing asked of the app.
//! Only music apps count: a video in a browser is never shown. Songs go to the Discord app
//! on this PC and nowhere else, and their names are never written to the log.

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
    /// through (ms since 1970): what Discord draws its progress bar from.
    pub times: Option<(i64, i64)>,
}

impl Song {
    /// The same song at the same place. The start is worked out from a position the app
    /// reports now and then, so it wobbles a little; only a real jump counts.
    pub fn same(&self, other: &Song) -> bool {
        let close = match (self.times, other.times) {
            (Some(a), Some(b)) => (a.0 - b.0).abs() < 3000 && (a.1 - b.1).abs() < 3000,
            (None, None) => true,
            _ => false,
        };
        close && (self.app, &self.title, &self.artist, &self.album) == (other.app, &other.title, &other.artist, &other.album)
    }
}

/// Apple Music puts the album after the artist ("Artist — Album") and leaves the album empty.
fn artist_album(artist: &str, album: &str) -> (String, String) {
    match artist.split_once(" — ") {
        Some((a, b)) if album.trim().is_empty() => (a.trim().into(), b.trim().into()),
        _ => (artist.trim().into(), album.trim().into()),
    }
}

/// When the song started and ends, from a position that was right at `at` (all in ms).
/// None when the app doesn't say how long the song is, or what it says can't be right.
fn times(position: i64, length: i64, at: i64, now: i64) -> Option<(i64, i64)> {
    if length <= 0 || position < 0 || position > length {
        return None;
    }
    // An app that never says when: the position is from just now.
    let at = if at <= 0 || at > now { now } else { at };
    let start = at - position;
    // Past the end and still "playing": an old position, so no bar rather than a wrong one.
    (start + length > now).then_some((start, start + length))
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
        let song = playing();
        ASKING.store(false, Ordering::SeqCst);
        let _ = tx.send(song);
    });
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok().flatten()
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
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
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
        assert_eq!(times(60_000, 200_000, 990_000, 1_000_000), Some((930_000, 1_130_000)));
        // No time given, or one in the future: the position is from now.
        assert_eq!(times(60_000, 200_000, -5, 1_000_000), Some((940_000, 1_140_000)));
        assert_eq!(times(60_000, 200_000, 2_000_000, 1_000_000), Some((940_000, 1_140_000)));
        // No length, a position past the end, or one gone stale: no bar.
        assert_eq!(times(0, 0, 0, 1_000_000), None);
        assert_eq!(times(300_000, 200_000, 0, 1_000_000), None);
        assert_eq!(times(60_000, 200_000, 500_000, 1_000_000), None);
    }

    #[test]
    fn apple_musics_artist_line_is_split() {
        assert_eq!(artist_album("Artist — Album", ""), ("Artist".into(), "Album".into()));
        assert_eq!(artist_album("Artist", "Album"), ("Artist".into(), "Album".into()));
        assert_eq!(artist_album("A — B", "Album"), ("A — B".into(), "Album".into()));
    }

    #[test]
    fn a_wobble_is_the_same_song_and_a_skip_is_not() {
        let a = Song { app: "TIDAL", title: "T".into(), artist: "A".into(), album: String::new(), times: Some((1000, 201_000)) };
        assert!(a.same(&Song { times: Some((2500, 202_500)), ..a.clone() }));
        assert!(!a.same(&Song { times: Some((31_000, 231_000)), ..a.clone() }));
        assert!(!a.same(&Song { title: "Next".into(), ..a.clone() }));
        assert!(!a.same(&Song { times: None, ..a.clone() }));
    }

    /// What's playing on this PC now (lengths only, no names):
    /// cargo test --lib listening::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        match playing() {
            Some(s) => println!("{}: title {} letters, artist {}, album {}, times {:?}", s.app, s.title.len(), s.artist.len(), s.album.len(), s.times),
            None => println!("nothing playing in a music app"),
        }
    }
}
