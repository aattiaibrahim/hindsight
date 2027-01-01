use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub clips_dir: String,
    /// "auto" (best the GPU can do) | "av1" | "hevc" | "h264"
    pub encoder: String,
    /// NVENC constant-quality value (lower = better, bigger files)
    pub quality: u32,
    pub fps: u32,
    /// Clip height: 0 = same as the monitor, else 720 / 1080 / 1440 / 2160
    pub output_height: u32,
    pub buffer_seconds: u32,
    /// Keep the replay buffer in memory (no SSD writes) instead of on disk
    pub buffer_in_ram: bool,
    /// "native" (Windows Graphics Capture + NVENC, default) or "ffmpeg" (compatibility)
    pub capture_engine: String,
    /// "primary" | "cursor" | "fixed"
    pub monitor_mode: String,
    /// Device name like \\.\DISPLAY1, used when monitor_mode == "fixed"
    pub fixed_monitor: String,
    /// That screen's hardware id (see monitors::Monitor::id): finds it again
    /// when Windows renumbers the displays. "" = only the name is known.
    pub fixed_monitor_id: String,
    pub draw_cursor: bool,
    /// Note W A S D, Q, E, Space and the mouse buttons while a game is in front, for Studio (keys.rs)
    pub show_keys: bool,
    /// The game's own window instead of the screen while a game fills it (needs NVIDIA).
    pub record_game_only: bool,
    /// The game's last picture in clips instead of the screen while tabbed out of it (needs NVIDIA).
    pub hide_when_away: bool,
    /// Part of the screen to record, as fractions of the monitor; None = all of it.
    pub capture_area: Option<Area>,
    /// "" = no hotkey (save from the app, tray or Stream Deck only).
    pub hotkey: String,
    /// Start / stop a full recording
    /// "" = no hotkey.
    pub record_hotkey: String,
    /// Full recordings (the Record button, tray item and hotkey). Off for new
    /// installs; a settings file from before this option keeps it on.
    #[serde(default = "recording_was_on")]
    pub recording_enabled: bool,
    pub buffer_enabled: bool,
    pub launch_on_startup: bool,
    /// Download updates in the background and install them when safe
    pub auto_update: bool,
    /// Test updates: get new versions from the test feed first, before everyone else
    /// (for whoever tests Hindsight before a release goes public). Off by default.
    pub test_updates: bool,
    pub start_minimized: bool,
    /// Clips are changed to MP4 once saved (as MKV, which a crash can't ruin)
    pub save_as_mp4: bool,
    /// Recordings are joined into an MP4 when they stop (an MKV if that fails)
    pub record_as_mp4: bool,
    /// Trims / exports replace the file you edited (original goes to the Recycle Bin)
    pub replace_original_on_edit: bool,
    /// Videos opened from outside the clips folder
    pub external_files: Vec<String>,
    pub desktop_audio: bool,
    /// Record Discord on its own track (and leave it out of desktop audio)
    pub discord_track: bool,
    /// While a game runs: the game alone on the desktop track, and other apps playing
    /// sound on tracks of their own (app_split). Off until turned on.
    pub split_apps: bool,
    /// Performance mode: the extras that work while you play stay off (see `extra`).
    pub performance_mode: bool,
    pub mic_enabled: bool,
    pub mic_mono: bool,
    /// "" = Windows default microphone
    pub mic_device: String,
    /// Microphone volume while recording, in dB (-20..+20, 0 = as Windows gives it).
    #[serde(default)]
    pub mic_gain_db: f64,
    /// Background noise in the mic of new clips: "off" (kept) | "some" | "most" (removed)
    pub mic_clean: String,
    /// Look of the app: "night" (the default) | "ink" | "ember" | "tinted" | "midnight" | "graphite" | "oled" (an old "light" becomes "midnight")
    pub theme: String,
    /// Night has been the default since 0.1.227. Not in older settings files: there, the
    /// old default look (Tinted in Windows blue) becomes Night, once.
    pub night_default: bool,
    /// Whether the plain themes' Windows blue was moved to Hindsight's own blue (once, in `load`).
    pub own_blue: bool,
    /// Highlight colour: "winblue" (default), "system" (follows Windows), "cyan", "rose", "lime", "amber", "violet", "emerald", "gold", "pink", "teal", "mono", "green", or a colour of your own ("#rrggbb")
    pub accent: String,
    /// Settings › Look › Custom theme: your own CSS over Hindsight's look, and whether it's on
    pub custom_css: String,
    pub custom_css_on: bool,
    /// Turn off fades and motion in the interface
    pub reduce_motion: bool,
    /// Open editor audio controls by default. Otherwise reveal with Audio.
    pub show_audio_controls: bool,
    /// Studio opens a clip with its editing tools showing (off: focus view, T shows them)
    pub show_studio_tools: bool,
    /// One-time tips already seen (or made pointless by using the feature): each shows
    /// once ever, so updates never bring them back.
    pub tips_seen: Vec<String>,
    /// Show the first-run setup guide. A new install starts with it on; a settings file from
    /// before the guide (someone already using Hindsight) reads as off, so they never see it.
    #[serde(default)]
    pub setup_guide: bool,
    /// Animations: "system" (follow Windows' Animation effects), "on" (always, even
    /// when Windows has them off) or "off". Empty: from `reduce_motion` (older settings).
    pub animations: String,
    /// The sidebar: "names" (always open with names, the default) or "icons" (names on
    /// hover of each icon). "hover" (opening when the cursor was on it) was removed: it
    /// becomes "names".
    pub sidebar: String,
    /// How big clips are in the clip lists: "small" | "medium" (the default) | "large"
    pub clip_size: String,
    /// Streamers in your Valorant matches (Settings → Streamers): off until set up
    pub streamers: bool,
    /// Also look for the players on Kick (Settings → Streamers → Check Kick too)
    pub kick_streamers: bool,
    /// Your Riot ID, "Name#TAG", for looking up your matches
    pub riot_id: String,
    /// Your Valorant region for HenrikDev: "na" | "eu" | "ap" | "kr" | "br" | "latam"
    pub riot_region: String,
    /// Your League of Legends region, for players' op.gg pages: "" (not set) or op.gg's code ("euw", "na"…)
    pub league_region: String,
    /// Look your Deadlock matches up on deadlock-api.com, which sends it your Steam ID: off until turned on
    pub deadlock_matches: bool,
    /// Show what you're clipping as your Discord status (Settings → Sharing): on unless turned off
    pub discord_presence: bool,
    /// On that status, the match being played: Siege's score and K/D, Valorant's mode, score
    /// and map, CS2's mode, score, K/D and map (see `siege_replay::Live`, `valorant_live`,
    /// `cs2_live`): on unless turned off. A new name, so the off that 0.1.273 saved for everyone doesn't stick.
    pub discord_match_on: bool,
    /// On that status, the name of the project open in After Effects, Premiere Pro or Photoshop: off
    /// until turned on, as it could be a client's.
    pub discord_project: bool,
    /// Show the song playing in a music app on your Discord status, in a game and out of one: on for a new
    /// install. Settings saved before that keep their off: it could be a choice, and songs show to others.
    pub discord_listening: bool,
    /// Look up that song's album cover online, by its name and artist (see `covers`): off until turned on
    pub discord_listening_covers: bool,
    /// Upload the music app's own cover for a song that isn't online (see `own_cover`): off until turned on
    pub discord_listening_own_covers: bool,
    /// The clip button on your Discord status in a game: "none" (until you choose),
    /// "favorite" (`discord_clip_url`, one of your shared links) or "newest" (the last one shared).
    pub discord_clip: String,
    pub discord_clip_url: String,
    /// The sidebar's (and Settings') icons, in every theme: "plain" (no colour, like the
    /// text; the default), "color" (each page's colour), "tiles" (on a coloured tile, the
    /// old look) or "accent" (all in the accent colour).
    pub icon_style: String,
    /// Play a short chime when a clip or recording is saved (and a low one if it fails)
    pub save_sound: bool,
    /// Which one (sound.rs's SOUNDS)
    pub save_sound_kind: String,
    /// Saving again soon after a clip only keeps what's new (no_repeat.rs)
    pub no_repeat_clips: bool,
    /// New clips' file names (see naming.rs): "{game} {date} {time}" by default
    pub file_name_template: String,
    /// Add this PC's name (" - GAMING-PC") to new clips' names. Off by default: a name
    /// that's taken (another PC on the same NAS) gets " (2)" anyway.
    pub file_name_pc: bool,
    /// Network folder (e.g. \\nas\clips) that saved clips are copied to in the background; "" = off
    pub nas_dir: String,
    /// The id in the NAS folder's `.hindsight-library` marker, set when the folder
    /// was checked and confirmed. Syncing stops if the folder's marker differs.
    pub nas_library_id: String,
    /// The NAS app this PC is paired with (e.g. http://nas:8420), "" = not paired
    pub nas_server: String,
    /// Delete the copy on this PC once a clip is safely on the NAS
    pub nas_remove_local: bool,
    /// Keep copying to the NAS while a game runs (off: it waits until you're done)
    pub nas_sync_while_gaming: bool,
    /// Other recorders' folders (Medal, OBS, NVIDIA, any folder) shown in the library in place
    pub linked_folders: Vec<String>,
    /// The folder spelling picked when merging a game's folders (game key → name); new clips use it
    pub folder_names: std::collections::BTreeMap<String, String>,
    /// Games whose folder spellings the user chose to keep separate (game keys)
    pub similar_dismissed: Vec<String>,
    /// Cleanup: clips the user chose to keep (path → size then): hidden from Cleanup, listed under Kept
    pub cleanup_kept: std::collections::BTreeMap<String, u64>,
    /// Cleanup: duplicates the user keeps both copies of (each set's paths): not offered again
    pub dupes_kept: Vec<Vec<String>>,
    /// Show the Performance page (benchmark against other recorders)
    pub benchmark_mode: bool,
    /// Where Upload sends clips: "catbox" | "litterbox" | "discord" | "streamable"
    pub upload_host: String,
    /// How long Litterbox keeps a clip: "1h" | "12h" | "24h" | "72h"
    pub litterbox_time: String,
    /// Upload every newly saved clip in the background (link copied when done)
    pub auto_upload: bool,
    /// After uploading to Catbox / Litterbox / Streamable, also post the link to the Discord webhook
    pub post_link_to_discord: bool,
    /// A clip over Catbox's 200 MB is compressed to fit (on the GPU) instead of refused
    pub catbox_shrink: bool,
    /// A Catbox upload that fails (no link, an empty file, no answer) goes to Litterbox instead
    pub catbox_fallback: bool,
    pub streamable_email: String,
    /// The saved Discord webhook's name (just for display; the address itself is a secret)
    pub discord_webhook_name: String,
    /// Ask before uploading (a link is public to anyone who has it)
    pub confirm_uploads: bool,
    /// Check clips for damage in the background (only while no game is in front)
    pub health_check: bool,
    /// Make every clip's thumbnail and details ahead of time (only while no game is running)
    pub prepare_thumbnails: bool,
    /// Find the game in clips from folders that don't say (OBS, Desktop…) from the picture (downloads a model)
    pub game_detect: bool,
    /// Clips whose game suggestion was turned down
    pub detect_dismissed: Vec<String>,
    /// Your own folders (not a game's) the game finder looks through too, picked with
    /// "Find the game" on the folder
    pub detect_folders: Vec<String>,
    /// Folders that aren't a game (your own, like "aim" or "BenQ"): the game finder
    /// never learns from them and never offers them as a clip's game
    pub not_game_folders: Vec<String>,
    /// Clips taken off "To trim" ("Keep whole")
    pub keep_whole: Vec<String>,
    /// Game logos from Steam (only the game's name is sent), else the game's program icon
    pub online_game_logos: bool,
    /// Keep a detailed log file (logs\hindsight.log in the app's data folder): every
    /// message, error and step, kept across restarts, for finding problems
    pub detailed_log: bool,
    /// A camera drawn into clips and recordings (like a facecam in OBS).
    pub camera_enabled: bool,
    /// Which camera: its device link ("" = the first one found)
    pub camera_id: String,
    /// Its name, to show (and to find it again if the link changes)
    pub camera_name: String,
    /// Where its box goes: the top-left corner as fractions of the clip's width and height
    pub camera_x: f64,
    pub camera_y: f64,
    /// The box's width, as a fraction of the clip's width
    pub camera_size: f64,
    /// Flipped left to right, like a mirror
    pub camera_mirror: bool,
    /// A thin light outline around it
    pub camera_border: bool,
    /// Zoomed in to fill a 4:3 box (the sides cut off) instead of the whole picture
    pub camera_fill: bool,
    /// Behind you: "off", "blur" or "remove" (only you, over the game)
    pub camera_background: String,
    /// Clips marked as a spoiler (blurred in the app until clicked, posted to Discord as a
    /// spoiler), by file name in lower case: the mark stays through moves and NAS copies.
    pub spoilers: Vec<String>,
    /// Your tags ("Aim", "Good shot"…), each with its colour, in the order they're shown
    pub tags: Vec<Tag>,
    /// Each clip's tags (tag ids), by file name in lower case like `spoilers`
    pub clip_tags: std::collections::BTreeMap<String, Vec<String>>,
    /// Each clip's title (shown instead of its file name; the file itself is never
    /// changed), by file name in lower case like `clip_tags`
    pub clip_titles: std::collections::BTreeMap<String, String>,
    /// Your collections: groups of clips by file name in lower case like `spoilers`.
    /// Nothing is copied; a clip can be in any number of them.
    pub collections: Vec<Collection>,
    /// Live: "twitch" | "youtube" | "kick" | "custom" (the key itself is a secret, secrets.rs)
    pub stream_platform: String,
    /// The server for Kick ("Stream URL") and Custom RTMP; Twitch and YouTube use their own
    pub stream_server: String,
    /// "h264" (everywhere) | "hevc" | "av1" (YouTube and Custom only)
    pub stream_codec: String,
    /// Stream height: 0 = the same as clips, or 720 / 1080 / 1440
    pub stream_height: u32,
    pub stream_fps: u32,
    /// kbit/s for the video
    pub stream_bitrate: u32,
    /// Go live / end stream (empty = no hotkey)
    pub stream_hotkey: String,
    /// Stream setup has been done once (the first Go live opens it)
    pub stream_ready: bool,
    /// Live streaming: the Live page, Go live in the status bar and its hotkey. Off for
    /// new installs; a settings file from before this option keeps it if streaming was
    /// set up (see `load`).
    pub live_enabled: bool,
    /// Pause the Live and recording-area previews while a game is open (in front or
    /// not), so the game gets the graphics card. On by default.
    pub pause_preview_in_game: bool,
    /// A clip plays in its picture while the mouse is on it. On by default.
    pub hover_play: bool,
    /// Programs allowed through Windows' Controlled folder access from Hindsight
    /// (Windows doesn't let an ordinary program read that list back).
    pub cfa_allowed: Vec<String>,
    /// Mark a moment mid-game for Montage's Find highlights ("" = off, the default:
    /// a global hotkey takes the keys from games).
    pub mark_hotkey: String,
    /// Auto clips (autoclip.rs): your kills saved by themselves. Off by default.
    pub auto_clips: bool,
    /// What's worth a clip: "kill" | "double" (and up) | "triple" (and up) | "ace"
    pub auto_min: String,
    /// Seconds kept before the first kill: 5, 10 or 20
    pub auto_lead: u32,
    /// Your League deaths too, each its own clip, with this many seconds before it: 10, 20 or 30
    pub auto_deaths: bool,
    pub auto_death_lead: u32,
    /// Days until one you didn't keep goes to the Recycle Bin: 3, 7, 30, or 0 = never
    pub auto_days: u32,
    /// Play the save sound for them too
    pub auto_sound: bool,
}

/// A collection of clips (no copies: just their names).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Collection {
    pub id: String,
    pub name: String,
    /// Clips, by file name in lower case, in the order they were added
    pub clips: Vec<String>,
}

/// A tag you can put on clips and filter by.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Tag {
    pub id: String,
    pub name: String,
    /// "#rrggbb"
    pub color: String,
}

/// A rectangle of the screen, as fractions (0..1) of the monitor.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Area {
    /// Kept inside the screen and at least 5% each way; None for the whole screen.
    pub fn cleaned(self) -> Option<Area> {
        if ![self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite()) {
            return None;
        }
        let w = self.w.clamp(0.05, 1.0);
        let h = self.h.clamp(0.05, 1.0);
        let a = Area { x: self.x.clamp(0.0, 1.0 - w), y: self.y.clamp(0.0, 1.0 - h), w, h };
        let whole = a.x <= 0.002 && a.y <= 0.002 && a.w >= 0.998 && a.h >= 0.998;
        (!whole).then_some(a)
    }

    /// In pixels of a `width` × `height` screen: (x, y, w, h), even sizes, inside the screen.
    pub fn pixels(&self, width: i32, height: i32) -> (i32, i32, i32, i32) {
        let even = |v: f64| ((v.round() as i32) / 2 * 2).max(2);
        let w = even(self.w * width as f64).min(width / 2 * 2);
        let h = even(self.h * height as f64).min(height / 2 * 2);
        let x = ((self.x * width as f64).round() as i32).clamp(0, width - w);
        let y = ((self.y * height as f64).round() as i32).clamp(0, height - h);
        (x, y, w, h)
    }
}

fn recording_was_on() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            clips_dir: String::new(),
            encoder: "auto".into(),
            quality: 24,
            fps: 60,
            output_height: 0,
            buffer_seconds: 120,
            buffer_in_ram: true,
            capture_engine: "native".into(),
            monitor_mode: "primary".into(),
            fixed_monitor: String::new(),
            fixed_monitor_id: String::new(),
            draw_cursor: true,
            show_keys: false,
            record_game_only: false,
            hide_when_away: false,
            capture_area: None,
            hotkey: "Alt+F10".into(),
            record_hotkey: "Alt+F9".into(),
            recording_enabled: false,
            buffer_enabled: true,
            launch_on_startup: false,
            auto_update: true,
            test_updates: false,
            start_minimized: true,
            save_as_mp4: false,
            record_as_mp4: false,
            replace_original_on_edit: true,
            external_files: Vec::new(),
            desktop_audio: true,
            discord_track: true,
            split_apps: false,
            performance_mode: false,
            mic_enabled: true,
            mic_mono: true,
            mic_device: String::new(),
            mic_gain_db: 0.0,
            mic_clean: "off".into(),
            theme: "night".into(),
            night_default: true,
            own_blue: true,
            accent: "theme".into(),
            custom_css: String::new(),
            custom_css_on: false,
            reduce_motion: false,
            show_audio_controls: false,
            show_studio_tools: false,
            tips_seen: Vec::new(),
            setup_guide: true,
            animations: String::new(),
            sidebar: "names".into(),
            clip_size: "medium".into(),
            streamers: false,
            kick_streamers: true,
            riot_id: String::new(),
            riot_region: "na".into(),
            league_region: String::new(),
            deadlock_matches: false,
            discord_presence: true,
            discord_match_on: true,
            discord_project: false,
            discord_listening: true,
            discord_listening_covers: false,
            discord_listening_own_covers: false,
            discord_clip: "none".into(),
            discord_clip_url: String::new(),
            icon_style: "plain".into(),
            save_sound: true,
            no_repeat_clips: true,
            save_sound_kind: crate::sound::DEFAULT.into(),
            file_name_template: crate::naming::DEFAULT_TEMPLATE.into(),
            file_name_pc: false,
            nas_dir: String::new(),
            nas_library_id: String::new(),
            nas_server: String::new(),
            nas_remove_local: false,
            nas_sync_while_gaming: false,
            linked_folders: Vec::new(),
            folder_names: std::collections::BTreeMap::new(),
            similar_dismissed: Vec::new(),
            cleanup_kept: std::collections::BTreeMap::new(),
            dupes_kept: Vec::new(),
            benchmark_mode: false,
            upload_host: "catbox".into(),
            litterbox_time: "72h".into(),
            auto_upload: false,
            post_link_to_discord: false,
            catbox_shrink: true,
            catbox_fallback: false,
            streamable_email: String::new(),
            discord_webhook_name: String::new(),
            confirm_uploads: true,
            health_check: true,
            prepare_thumbnails: true,
            game_detect: false,
            detect_dismissed: Vec::new(),
            detect_folders: Vec::new(),
            not_game_folders: Vec::new(),
            keep_whole: Vec::new(),
            online_game_logos: true,
            detailed_log: true,
            camera_enabled: false,
            camera_id: String::new(),
            camera_name: String::new(),
            camera_x: 0.76,
            camera_y: 0.71,
            camera_size: 0.22,
            camera_mirror: false,
            camera_border: false,
            camera_fill: false,
            camera_background: "off".into(),
            spoilers: Vec::new(),
            tags: Vec::new(),
            clip_tags: std::collections::BTreeMap::new(),
            clip_titles: std::collections::BTreeMap::new(),
            collections: Vec::new(),
            live_enabled: false,
            pause_preview_in_game: true,
            hover_play: true,
            cfa_allowed: Vec::new(),
            mark_hotkey: String::new(),
            auto_clips: false,
            auto_min: "double".into(),
            auto_lead: 10,
            auto_deaths: false,
            auto_death_lead: 20,
            auto_days: 7,
            auto_sound: false,
            stream_platform: "twitch".into(),
            stream_server: String::new(),
            stream_codec: "h264".into(),
            stream_height: 1080,
            stream_fps: 60,
            stream_bitrate: 6000,
            stream_hotkey: "Alt+F8".into(),
            stream_ready: false,
        }
    }
}

/// How a clip is known in `Settings::spoilers`: its file name, lower case.
pub fn spoiler_key(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// "#rrggbb": an accent colour of your own.
fn is_hex_colour(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

impl Settings {
    /// An extra that works while you play: on, unless performance mode pauses it.
    pub fn extra(&self, on: bool) -> bool {
        on && !self.performance_mode
    }

    /// Is this clip marked as a spoiler?
    pub fn is_spoiler(&self, path: &str) -> bool {
        let k = spoiler_key(path);
        self.spoilers.iter().any(|s| *s == k)
    }

    /// Pull every value into a range the engine can actually use.
    pub fn sanitized(mut self) -> Settings {
        let d = Settings::default();
        if !["auto", "av1", "hevc", "h264"].contains(&self.encoder.as_str()) {
            self.encoder = d.encoder;
        }
        if self.sidebar != "icons" {
            self.sidebar = "names".into();
        }
        if !["none", "favorite", "newest"].contains(&self.discord_clip.as_str()) {
            self.discord_clip = d.discord_clip.clone();
        }
        if !["plain", "color", "tiles", "accent"].contains(&self.icon_style.as_str()) {
            self.icon_style = d.icon_style.clone();
        }
        // Not a setting any more: Hindsight picks how to capture by itself (FFmpeg's engine
        // only without an NVIDIA card, or when the main one can't start).
        self.capture_engine = d.capture_engine.clone();
        if !["primary", "cursor", "fixed"].contains(&self.monitor_mode.as_str()) {
            self.monitor_mode = d.monitor_mode;
        }
        self.quality = self.quality.clamp(10, 45);
        self.fps = self.fps.clamp(15, 240);
        self.buffer_seconds = self.buffer_seconds.clamp(5, 1800);
        self.mic_gain_db = if self.mic_gain_db.is_finite() { (self.mic_gain_db.clamp(-20.0, 20.0) * 2.0).round() / 2.0 } else { 0.0 };
        if ![0, 720, 1080, 1440, 2160].contains(&self.output_height) {
            self.output_height = 0;
        }
        self.capture_area = self.capture_area.and_then(Area::cleaned);
        let unit = |v: f64, d: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { d };
        self.camera_size = if self.camera_size.is_finite() { self.camera_size.clamp(0.08, 0.5) } else { d.camera_size };
        self.camera_x = unit(self.camera_x, d.camera_x).min(1.0 - self.camera_size);
        self.camera_y = unit(self.camera_y, d.camera_y);
        if !["off", "blur", "remove"].contains(&self.camera_background.as_str()) {
            self.camera_background = d.camera_background.clone();
        }
        if self.file_name_template.trim().is_empty() || self.file_name_template.chars().count() > 120 {
            self.file_name_template = d.file_name_template.clone();
        }
        // An empty hotkey is a choice now: no hotkey.
        self.hotkey = self.hotkey.trim().to_string();
        self.record_hotkey = self.record_hotkey.trim().to_string();
        self.mark_hotkey = self.mark_hotkey.trim().to_string();
        self.stream_hotkey = self.stream_hotkey.trim().to_string();
        if !crate::stream::PLATFORMS.contains(&self.stream_platform.as_str()) {
            self.stream_platform = d.stream_platform.clone();
        }
        self.stream_server = self.stream_server.trim().to_string();
        self.stream_codec = crate::stream::codec_for(&self.stream_platform, &self.stream_codec).into();
        if ![0, 720, 1080, 1440].contains(&self.stream_height) {
            self.stream_height = d.stream_height;
        }
        if ![30, 60].contains(&self.stream_fps) {
            self.stream_fps = d.stream_fps;
        }
        self.stream_bitrate = self.stream_bitrate.clamp(1000, 50_000);
        if !["kill", "double", "triple", "ace"].contains(&self.auto_min.as_str()) {
            self.auto_min = d.auto_min.clone();
        }
        if !["off", "some", "most"].contains(&self.mic_clean.as_str()) {
            self.mic_clean = d.mic_clean.clone();
        }
        if ![10, 20, 30].contains(&self.auto_death_lead) {
            self.auto_death_lead = d.auto_death_lead;
        }
        if ![5, 10, 20].contains(&self.auto_lead) {
            self.auto_lead = d.auto_lead;
        }
        if ![0, 3, 7, 30].contains(&self.auto_days) {
            self.auto_days = d.auto_days;
        }
        self.external_files.dedup();
        self.nas_dir = self.nas_dir.trim().trim_end_matches(['\\', '/']).to_string();
        if self.nas_dir.is_empty() {
            self.nas_remove_local = false;
            self.nas_library_id.clear();
            self.nas_server.clear();
        }
        self.nas_server = self.nas_server.trim().trim_end_matches('/').to_string();
        if !["catbox", "litterbox", "discord", "streamable"].contains(&self.upload_host.as_str()) {
            self.upload_host = d.upload_host.clone();
        }
        if !["1h", "12h", "24h", "72h"].contains(&self.litterbox_time.as_str()) {
            self.litterbox_time = d.litterbox_time.clone();
        }
        self.streamable_email = self.streamable_email.trim().to_string();
        // One entry per folder, however it was written (see library::tidy_path).
        let mut seen = std::collections::HashSet::new();
        self.linked_folders = std::mem::take(&mut self.linked_folders)
            .into_iter()
            .filter(|f| !f.trim().is_empty())
            .map(|f| crate::library::tidy_path(&f))
            .filter(|f| seen.insert(f.to_lowercase()))
            .collect();
        self.folder_names.retain(|k, v| !k.is_empty() && !v.trim().is_empty());
        self.similar_dismissed.sort();
        self.similar_dismissed.dedup();
        self.tips_seen.retain(|t| !t.trim().is_empty());
        self.tips_seen.sort();
        self.tips_seen.dedup();
        if self.theme == "light" {
            self.theme = "midnight".into();
        }
        if ![
            "night", "ink", "ember", "tinted", "midnight", "graphite", "oled",
            "darkmodern", "dracula", "onedark", "monokai", "nord", "tokyonight", "catppuccin", "githubdark", "solarized", "gruvbox",
        ]
        .contains(&self.theme.as_str())
        {
            self.theme = d.theme.clone();
        }
        if !["na", "eu", "ap", "kr", "br", "latam"].contains(&self.riot_region.as_str()) {
            self.riot_region = d.riot_region.clone();
        }
        if !self.league_region.is_empty() && !["na", "euw", "eune", "kr", "jp", "br", "lan", "las", "oce", "tr", "ru", "me", "sg", "tw", "vn"].contains(&self.league_region.as_str()) {
            self.league_region = d.league_region.clone();
        }
        // Tiny and Huge were sizes too, until 0.1.270: the nearest one now.
        self.clip_size = match self.clip_size.as_str() {
            "tiny" | "small" => "small".into(),
            "large" | "huge" => "large".into(),
            _ => d.clip_size.clone(),
        };
        if !["winblue", "system", "theme", "cyan", "rose", "lime", "amber", "violet", "emerald", "gold", "pink", "teal", "mono", "green"].contains(&self.accent.as_str()) && !is_hex_colour(&self.accent) {
            self.accent = d.accent.clone();
        }
        self
    }
}

/// Missing or broken settings fall back to defaults (a broken file is kept as .bak).
pub fn load(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Settings::default();
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(mut s) => {
            // Before the Live switch: keep Live for whoever had set streaming up.
            if !text.contains("\"liveEnabled\"") {
                s.live_enabled = s.stream_ready;
            }
            // Before Night: the old default look, never changed, becomes the new one.
            // Any other theme or accent was picked, so it stays.
            if !text.contains("\"nightDefault\"") {
                let has = |key: &str| text.contains(&format!("\"{key}\""));
                if !has("theme") {
                    s.theme = "tinted".into();
                }
                if !has("accent") {
                    s.accent = "winblue".into();
                }
                if s.theme == "tinted" && s.accent == "winblue" {
                    s.theme = "night".into();
                    s.accent = "theme".into();
                }
                s.night_default = true;
            }
            // Picking a plain theme used to set the old light blue by itself: once, Hindsight's own instead.
            if !text.contains("\"ownBlue\"") {
                if s.accent == "winblue" && ["tinted", "midnight", "graphite", "oled"].contains(&s.theme.as_str()) {
                    s.accent = "theme".into();
                }
                s.own_blue = true;
            }
            s.sanitized()
        }
        Err(_) => {
            let _ = std::fs::copy(path, path.with_extension("json.bak"));
            Settings::default()
        }
    }
}

/// Write to a temp file first so a crash mid-save can't corrupt settings.
pub fn save(path: &Path, s: &Settings) -> Result<(), String> {
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    crate::library::flush_to_disk(&tmp)?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setup_guide_is_for_new_installs_only() {
        assert!(Settings::default().setup_guide, "a new install shows it");
        let old: Settings = serde_json::from_str(r#"{"bufferSeconds":120}"#).unwrap();
        assert!(!old.setup_guide, "a settings file from before the guide: already using Hindsight");
        let dir = std::env::temp_dir().join(format!("hs-guide-{}", std::process::id()));
        assert!(load(&dir.join("missing.json")).setup_guide, "no settings file yet: new");
    }

    #[test]
    fn spoilers_are_known_by_file_name_anywhere() {
        let s = Settings { spoilers: vec![spoiler_key(r"C:\Clips\Valorant\Ace 2026-11-28 21-00-00.mp4")], ..Default::default() };
        assert_eq!(s.spoilers[0], "ace 2026-11-28 21-00-00.mp4");
        assert!(s.is_spoiler(r"\\nas\clips\Valorant\ACE 2026-11-28 21-00-00.mp4"), "the NAS copy, any case");
        assert!(s.is_spoiler("D:/Moved/Ace 2026-11-28 21-00-00.mp4"), "after a move");
        assert!(!s.is_spoiler(r"C:\Clips\Valorant\Ace 2026-11-28 21-00-00 (trim).mp4"));
    }

    #[test]
    fn open_on_hover_sidebar_becomes_always_names() {
        let hover: Settings = serde_json::from_str(r#"{"sidebar":"hover"}"#).unwrap();
        assert_eq!(hover.sanitized().sidebar, "names");
        let icons: Settings = serde_json::from_str(r#"{"sidebar":"icons"}"#).unwrap();
        assert_eq!(icons.sanitized().sidebar, "icons");
        assert_eq!(Settings::default().sidebar, "names");
        // Icons: plain by default, and an unknown style (or none, from older settings) is plain.
        assert_eq!(Settings::default().icon_style, "plain");
        let odd = Settings { icon_style: "neon".into(), ..Settings::default() };
        assert_eq!(odd.sanitized().icon_style, "plain");
        let tiles = Settings { icon_style: "tiles".into(), ..Settings::default() };
        assert_eq!(tiles.sanitized().icon_style, "tiles");
    }

    #[test]
    fn the_old_default_look_becomes_night_once_and_picked_ones_stay() {
        let dir = std::env::temp_dir().join(format!("hindsight-night-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("settings.json");
        let look = |json: &str| {
            std::fs::write(&f, json).unwrap();
            let s = load(&f);
            (s.theme, s.accent)
        };
        let is = |t: &str, a: &str| (t.to_string(), a.to_string());
        assert_eq!((Settings::default().theme, Settings::default().accent), is("night", "theme"));
        assert_eq!(look(r#"{"theme":"tinted","accent":"winblue"}"#), is("night", "theme"), "never changed");
        assert_eq!(look(r#"{"fps":60}"#), is("night", "theme"), "from before there were themes");
        assert_eq!(look(r#"{"theme":"tinted","accent":"rose"}"#), is("tinted", "rose"), "their own accent");
        assert_eq!(look(r#"{"accent":"rose"}"#), is("tinted", "rose"));
        assert_eq!(look(r#"{"theme":"nord","accent":"theme"}"#), is("nord", "theme"), "their own theme");
        assert_eq!(look(r#"{"theme":"oled","accent":"winblue","nightDefault":true}"#), is("oled", "theme"), "the picker set that blue");
        assert_eq!(look(r#"{"theme":"oled","accent":"winblue","ownBlue":true}"#), is("oled", "winblue"), "picked since");
        assert_eq!(look(r#"{"theme":"oled","accent":"rose"}"#), is("oled", "rose"));
        // Going back to Tinted afterwards sticks.
        let mut s = load(&f);
        (s.theme, s.accent) = ("tinted".into(), "winblue".into());
        save(&f, &s).unwrap();
        assert_eq!((load(&f).theme, load(&f).accent), is("tinted", "winblue"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_is_off_unless_streaming_was_set_up() {
        let dir = std::env::temp_dir().join(format!("hindsight-live-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("settings.json");
        assert!(!Settings::default().live_enabled);
        assert!(Settings::default().pause_preview_in_game);
        assert!(Settings::default().hover_play);
        std::fs::write(&f, r#"{"streamReady": true}"#).unwrap();
        assert!(load(&f).live_enabled, "set up before the switch: Live stays");
        std::fs::write(&f, r#"{"streamReady": false}"#).unwrap();
        assert!(!load(&f).live_enabled, "never set up: Live is hidden");
        std::fs::write(&f, r#"{"streamReady": true, "liveEnabled": false}"#).unwrap();
        assert!(!load(&f).live_enabled, "turned off: stays off");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn your_own_accent_is_kept() {
        let kept = |a: &str| Settings { accent: a.into(), ..Default::default() }.sanitized().accent;
        assert_eq!((kept("#6cb8ff"), kept("rose")), ("#6cb8ff".into(), "rose".into()));
        for odd in ["#6cb", "#6cb8fg", "6cb8ff", "#6cb8ff;", "red"] {
            assert_eq!(kept(odd), Settings::default().accent, "{odd}");
        }
    }

    #[test]
    fn sanitize_clamps_bad_values() {
        let s = Settings { fps: 9999, quality: 0, buffer_seconds: 0, encoder: "xvid".into(), hotkey: " ".into(), ..Default::default() }
            .sanitized();
        assert_eq!((s.fps, s.quality, s.buffer_seconds), (240, 10, 5));
        assert_eq!(s.encoder, "auto");
        // A blank hotkey means "no hotkey" now.
        assert_eq!(s.hotkey, "");
    }

    #[test]
    fn performance_mode_pauses_extras_and_keeps_your_choices() {
        let s: Settings = serde_json::from_str(r#"{"autoClips":true}"#).unwrap();
        assert!(!s.performance_mode && s.extra(s.auto_clips) && !s.extra(s.show_keys), "off by default: your choices count");
        let s = Settings { performance_mode: true, ..s }.sanitized();
        assert!(s.auto_clips && !s.extra(s.auto_clips), "paused, still your choice");
    }

    #[test]
    fn discord_status_is_on_unless_turned_off() {
        assert!(Settings::default().discord_presence);
        // Saved before the setting existed: on. Turned off: stays off.
        assert!(serde_json::from_str::<Settings>("{}").unwrap().discord_presence);
        assert!(!serde_json::from_str::<Settings>(r#"{"discordPresence":false}"#).unwrap().discord_presence);
        assert!(serde_json::from_str::<Settings>(r#"{"discordMatch":false}"#).unwrap().discord_match_on, "your match: on, whatever 0.1.273 saved");
        assert!(!serde_json::from_str::<Settings>(r#"{"discordMatchOn":false}"#).unwrap().discord_match_on, "turned off: stays off");
    }

    #[test]
    fn what_you_listen_to_is_shown_unless_turned_off() {
        assert!(Settings::default().discord_listening);
        assert!(!serde_json::from_str::<Settings>(r#"{"discordListening":false}"#).unwrap().discord_listening, "saved as off: stays off");
        assert!(!Settings::default().discord_listening_covers && !Settings::default().discord_listening_own_covers, "nothing goes online by default");
        assert!(!serde_json::from_str::<Settings>(r#"{"discordListening":true}"#).unwrap().discord_listening_covers, "songs aren't looked up unless asked");
        assert!(!serde_json::from_str::<Settings>(r#"{"discordListening":true,"discordListeningCovers":true}"#).unwrap().discord_listening_own_covers, "nothing is uploaded unless asked");
    }

    #[test]
    fn no_clip_is_linked_on_discord_until_chosen() {
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().discord_clip, "none");
        let mode = |v: &str| Settings { discord_clip: v.into(), ..Settings::default() }.sanitized().discord_clip;
        assert_eq!((mode("favorite").as_str(), mode("newest").as_str(), mode("odd").as_str()), ("favorite", "newest", "none"));
    }

    #[test]
    fn clip_size_defaults_to_medium_and_keeps_a_known_size() {
        assert_eq!(Settings::default().clip_size, "medium");
        for (saved, now) in [("small", "small"), ("medium", "medium"), ("large", "large"), ("tiny", "small"), ("huge", "large"), ("gigantic", "medium")] {
            assert_eq!(Settings { clip_size: saved.into(), ..Default::default() }.sanitized().clip_size, now);
        }
        // Settings saved before there was a clip size.
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.sanitized().clip_size, "medium");
    }

    #[test]
    fn recordings_off_for_new_installs_on_for_old_settings() {
        assert!(!Settings::default().recording_enabled);
        let old: Settings = serde_json::from_str(r#"{"hotkey":"Alt+F10"}"#).unwrap();
        assert!(old.recording_enabled);
        let off: Settings = serde_json::from_str(r#"{"recordingEnabled":false}"#).unwrap();
        assert!(!off.recording_enabled);
    }

    #[test]
    fn stream_settings_stay_usable() {
        let s = Settings {
            stream_platform: "myspace".into(),
            stream_codec: "av1".into(),
            stream_height: 999,
            stream_fps: 144,
            stream_bitrate: 900_000,
            stream_hotkey: " Alt+F8 ".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(s.stream_platform, "twitch");
        assert_eq!(s.stream_codec, "h264", "Twitch takes H.264 only");
        assert_eq!((s.stream_height, s.stream_fps, s.stream_bitrate), (1080, 60, 50_000));
        assert_eq!(s.stream_hotkey, "Alt+F8");
        let y = Settings { stream_platform: "youtube".into(), stream_codec: "av1".into(), ..Default::default() }.sanitized();
        assert_eq!(y.stream_codec, "av1");
        assert!(!Settings::default().stream_ready, "the first Go live opens the setup");
    }

    #[test]
    fn defaults_have_mic_on_and_mono() {
        let s = Settings::default();
        assert!(s.mic_enabled && s.mic_mono && s.desktop_audio);
    }

    #[test]
    fn broken_file_falls_back_and_is_kept() {
        let dir = std::env::temp_dir().join(format!("rewind-test-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        std::fs::write(&p, "{ not json").unwrap();
        let s = load(&p);
        assert_eq!(s.hotkey, "Alt+F10");
        assert!(p.with_extension("json.bak").exists());
        save(&p, &s).unwrap();
        assert_eq!(load(&p).hotkey, "Alt+F10");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
