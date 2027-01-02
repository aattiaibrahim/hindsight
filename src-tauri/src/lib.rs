#[cfg(windows)]
mod app_audio;
#[cfg(windows)]
mod app_split;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/app_audio.rs"]
mod app_audio;
mod encoders;
mod no_repeat;
mod overlap;
#[cfg(windows)]
mod audio_sessions;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/audio_sessions.rs"]
mod audio_sessions;
mod scrub;
#[cfg(windows)]
mod session_end;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/session_end.rs"]
mod session_end;
mod autoclip;
mod tft_live;
mod fortnite_live;
mod deadlock;
mod collection_folder;
mod background;
mod prepare;
mod game_icons;
mod hotkey_check;
mod duplicates;
mod trim_match;
mod lookalike;
mod map_pictures;
mod camera;
mod cfa;
mod segment;
mod ramp;
mod replay_fix;
mod short;
mod montage;
mod montage_moments;
#[cfg(windows)]
mod montage_ai_job;
#[cfg(windows)]
mod montage_ai;
#[cfg(windows)]
mod montage_highlights;
mod game_detect;
#[macro_use]
mod diag;
mod discord_rpc;
mod audio;
mod audio_edit;
mod tempo;
#[cfg(windows)]
mod bench;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/bench.rs"]
mod bench;
mod consolidate;
mod covers;
mod own_cover;
mod control;
mod drives;
mod engine;
mod ffmpeg;
mod folder_merge;
mod games;
mod keys;
mod health;
mod library;
mod listening;
mod medal;
mod monitors;
mod media_server;
mod nas;
#[cfg(windows)]
mod nas_connect;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/nas_connect.rs"]
mod nas_connect;
mod old_folders;
#[cfg(windows)]
mod native;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/native.rs"]
mod native;
#[cfg(windows)]
mod secrets;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/secrets.rs"]
mod secrets;
mod naming;
mod settings;
mod streamers;
mod siege_aim;
mod siege_replay;
mod league_live;
mod valorant_live;
mod cs2_live;
mod agent_icons;
mod stats;
mod startup;
mod stream;
#[cfg(windows)]
mod sound;
// Linux and macOS: stand-ins with the same functions (docs/platforms-plan.md).
#[cfg(not(windows))]
#[path = "portable/sound.rs"]
mod sound;
mod updater;
mod upload;

use settings::Settings;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub struct AppState {
    pub(crate) settings: Arc<Mutex<Settings>>,
    settings_path: PathBuf,
    pub(crate) engine: engine::Engine,
    thumbs_dir: PathBuf,
    flyout_hidden_at: Mutex<Instant>,
    #[cfg(windows)]
    ai_gate: Mutex<montage_ai_job::Gate>,
}

fn settings_of(app: &AppHandle) -> Settings {
    app.state::<AppState>().settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Clips folder/<Game or Desktop>/<name from the template in Settings>.mkv
/// ("Valorant 2026-11-22 14-05-33" by default). This PC's name is added only if
/// that's ticked; a name that's taken (here or on the NAS) gets " (2)".
fn output_path(s: &Settings, recording: bool) -> PathBuf {
    let folder = merged_name(s, games::clip_folder());
    let dir = PathBuf::from(&s.clips_dir).join(&folder);
    free_name(s, &dir, &clip_stem(s, &folder, recording))
}

/// A spelling picked when merging this game's folders wins, so they don't split again.
fn merged_name(s: &Settings, folder: String) -> String {
    // Merged under the game's full name too: a clip for "Tarkov" goes to "Escape From Tarkov".
    let name = s.folder_names.get(&consolidate::game_key(&folder)).or_else(|| s.folder_names.get(&folder_merge::folder_key(&folder)));
    name.cloned().unwrap_or(folder)
}

/// A clip's name saved now, from the template in Settings.
fn clip_stem(s: &Settings, folder: &str, recording: bool) -> String {
    let pc_name = nas::pc_suffix().trim_start_matches(" - ").to_string();
    let mut stem = naming::file_stem(&s.file_name_template, folder, recording, chrono::Local::now(), &pc_name);
    if s.file_name_pc && !s.file_name_template.contains("{pc}") {
        stem.push_str(&nas::pc_suffix());
    }
    stem
}

/// `stem` in `dir`, with " (2)" if that's taken (here or on the NAS).
fn free_name(s: &Settings, dir: &Path, stem: &str) -> PathBuf {
    let there = |p: &Path| p.exists() || nas::exists_on_nas(s, p);
    let taken = |p: &PathBuf| there(p) || there(&p.with_extension("mp4"));
    let mut p = dir.join(format!("{stem}.mkv"));
    let mut n = 2;
    while taken(&p) {
        p = dir.join(format!("{stem} ({n}).mkv"));
        n += 1;
    }
    p
}

/// A clip just saved, changed to an MP4 if that's what you save as. It stays an MKV if that fails.
fn as_saved(s: &Settings, clip: PathBuf) -> PathBuf {
    if !s.save_as_mp4 || library::ext_of(&clip) != "mkv" {
        return clip;
    }
    library::into_mp4(&clip).unwrap_or_else(|e| {
        crate::log!("[rewind] couldn't change a clip to MP4, kept the MKV: {e}");
        clip
    })
}

/// What a clip saved now would be called, for the example in Settings.
#[tauri::command]
fn preview_file_name(app: AppHandle, template: String, pc: bool) -> String {
    let pc_name = nas::pc_suffix().trim_start_matches(" - ").to_string();
    let mut stem = naming::file_stem(&template, "Valorant", false, chrono::Local::now(), &pc_name);
    if pc && !template.contains("{pc}") {
        stem.push_str(&nas::pc_suffix());
    }
    format!("{stem}.{}", if settings_of(&app).save_as_mp4 { "mp4" } else { "mkv" })
}

/// Moments marked with the mark key, waiting for the save that covers them.
static MARKS: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
/// The clip tag they're kept in: seconds before the clip's end, comma-separated.
const MARKS_TAG: &str = "HINDSIGHT_MARKS";

fn mark_now(app: &AppHandle) {
    let now = Instant::now();
    let mut m = MARKS.lock().unwrap_or_else(|e| e.into_inner());
    m.retain(|t| now.duration_since(*t) < Duration::from_secs(1800));
    m.push(now);
    drop(m);
    crate::log!("[rewind] moment marked");
    let _ = app.emit("moment-marked", ());
}

/// The marks a clip saved at `asked` covering `seconds` holds, as seconds before its
/// end (the save also takes in the second or so after the key: counted in). Taken
/// marks, and ones too old for any later clip, are dropped.
fn take_marks(marks: &mut Vec<Instant>, asked: Instant, seconds: u32) -> Vec<f64> {
    let window = Duration::from_secs(seconds as u64);
    let mut out = Vec::new();
    marks.retain(|t| match asked.checked_duration_since(*t) {
        Some(ago) if ago <= window => {
            out.push(((ago.as_secs_f64() + 1.0) * 10.0).round() / 10.0);
            false
        }
        Some(_) => false,
        None => true, // pressed after the save started: for the next one
    });
    out
}

fn save_now(app: &AppHandle, seconds: Option<u32>) -> Result<String, String> {
    let s = settings_of(app);
    let asked = Instant::now();
    let want = seconds.unwrap_or(s.buffer_seconds);
    let engine = &app.state::<AppState>().engine;
    // Don't repeat the last clip: only what's new, or the last clip made longer.
    let last = if s.no_repeat_clips { no_repeat::last() } else { None };
    let plan = no_repeat::plan(
        want,
        last.as_ref().map(|l| {
            // Not an auto clip, not being uploaded, and still there.
            let can_extend = !l.auto && !s.auto_upload && l.path.is_file();
            (asked.saturating_duration_since(l.at).as_secs_f64(), l.seconds, can_extend)
        }),
        engine.reach(s.buffer_seconds),
    );
    let (out, secs) = match (plan, &last) {
        (no_repeat::Plan::Extend(n), Some(l)) => (no_repeat::joining_path(&l.path).with_extension("mkv"), n),
        (no_repeat::Plan::Extend(n) | no_repeat::Plan::NewPart(n) | no_repeat::Plan::Full(n), _) => (output_path(&s, false), n),
    };
    let saved = engine.save_clip(secs, &out).map_err(ffmpeg::explain_own_block);
    match &saved {
        Ok(_) => crate::log!("[rewind] saving the last {secs} s took {:.1} s", asked.elapsed().as_secs_f64()),
        Err(e) => diag::event(&format!("clip NOT saved after {:.1} s: {e}", asked.elapsed().as_secs_f64())),
    }
    // Saved, but a game had the screen to itself: the clip is a still picture.
    let frozen = saved.is_ok() && native::watch::take_frozen_save();
    if s.save_sound {
        if saved.is_ok() && !frozen { sound::saved(&s.save_sound_kind) } else { sound::failed() }
    }
    if saved.is_err() && matches!(plan, no_repeat::Plan::Extend(_)) {
        let _ = std::fs::remove_file(&out); // never leave a half-written hidden one
    }
    let end_ms = saved?;
    let mut marks = take_marks(&mut MARKS.lock().unwrap_or_else(|e| e.into_inner()), asked, secs);
    let mut out = out;
    let mut continues: Option<PathBuf> = None;
    match (plan, &last) {
        (no_repeat::Plan::Extend(_), Some(l)) => {
            // The old clip's marks come along, now further from the end.
            let gap = asked.saturating_duration_since(l.at).as_secs_f64();
            for m in montage_moments::parse_marks(&library::format_tag(&l.path.to_string_lossy(), MARKS_TAG)) {
                marks.push(((m + gap) * 10.0).round() / 10.0);
            }
            // The last clip is an MP4: the longer one has to be too.
            let same = if library::ext_of(&l.path) == "mp4" { library::into_mp4(&out).map(|p| out = p) } else { Ok(()) };
            match same.and_then(|_| std::fs::rename(&out, &l.path).map_err(|e| e.to_string())) {
                Ok(()) => {
                    crate::log!("[rewind] saved {:.0} s after the last clip: made it longer ({secs} s)", gap);
                    out = l.path.clone();
                }
                Err(e) => {
                    // Open somewhere (Studio): keep the longer one as its own clip instead.
                    crate::log!("[rewind] couldn't make the last clip longer ({e}); kept as a new clip");
                    let alt = output_path(&s, false).with_extension(library::ext_of(&out));
                    std::fs::rename(&out, &alt).map_err(|e| format!("Couldn't save the clip: {e}"))?;
                    out = alt;
                }
            }
        }
        (no_repeat::Plan::NewPart(_), Some(l)) => {
            crate::log!("[rewind] saved soon after the last clip: kept only what's new ({secs} s)");
            continues = Some(l.path.clone());
        }
        _ => {}
    }
    let out = as_saved(&s, out);
    no_repeat::set_last(no_repeat::LastSave { at: asked, path: out.clone(), seconds: secs, auto: false });
    if let (Some(prev), Ok(dir)) = (&continues, data_file(app, ""))
        && let Err(e) = no_repeat::note(&dir, &out, prev)
    {
        crate::log!("[rewind] couldn't note which clip this continues: {e}");
    }
    if !marks.is_empty() {
        // Only clips with marks are rewritten (a quick copy): the clip is fine without them.
        if let Err(e) = library::set_format_tag(&out, MARKS_TAG, &marks.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(",")) {
            crate::log!("[rewind] couldn't keep {} marked moment(s) in the clip: {e}", marks.len());
        }
    }
    note_end(app, &out, end_ms);
    // Asked for less than the buffer holds: that length was picked, so it's not one to trim.
    if want >= s.buffer_seconds {
        remember_save(app, &out);
    }
    let path = out.to_string_lossy().into_owned();
    let _ = app.emit("clip-saved", &path);
    if frozen {
        let _ = app.emit(
            "clip-error",
            "This clip is probably a frozen picture: the game had the screen to itself (exclusive fullscreen), which Windows hides from screen capture. Set the game's display mode to Windowed fullscreen to stop this.",
        );
    }
    if !s.nas_dir.is_empty() {
        nas::clip_saved();
    }
    if s.auto_upload {
        // In the background; the link is copied and a toast shows when it's done.
        let (a, p) = (app.clone(), path.clone());
        thread::spawn(move || {
            let _ = upload_now(&a, &p, None, false);
        });
    }
    Ok(path)
}

// ---------- Auto clips (autoclip.rs) ----------

/// Save a moment `game` reported, which began at `from`, into the waiting folder. Same as the
/// clip hotkey, but quiet: no toast, no upload, and not copied to the NAS until it's kept.
/// False: nothing to save, the last clip already has it.
fn save_moment(app: &AppHandle, game: &str, title: String, from: i64, kills: &[i64]) -> Result<bool, String> {
    save_auto(app, game, title, from, kills, false)
}

/// `death`: `kills` is the one time you died.
fn save_auto(app: &AppHandle, game: &str, title: String, from: i64, kills: &[i64], death: bool) -> Result<bool, String> {
    let s = settings_of(app);
    let lead = if death { s.auto_death_lead } else { s.auto_lead };
    let root = PathBuf::from(&s.clips_dir).join(autoclip::DIR);
    let folder = merged_name(&s, game.into());
    let out = free_name(&s, &root, &clip_stem(&s, &folder, false));
    let now = chrono::Utc::now().timestamp_millis();
    let asked = Instant::now();
    let engine = &app.state::<AppState>().engine;
    let want = autoclip::seconds(from, now, lead, s.buffer_seconds);
    // Don't repeat the last clip: an auto clip only keeps what's new since it. Auto clips
    // are never made longer (their kills and title are noted when saved).
    // A last clip that began after the last kill doesn't have it.
    let last_age = kills.last().map(|k| (now - k) as f64 / 1000.0);
    let last = if s.no_repeat_clips { no_repeat::last() } else { None }
        .filter(|l| last_age.is_none_or(|a| a <= asked.saturating_duration_since(l.at).as_secs_f64() + l.seconds as f64));
    let plan = no_repeat::plan(want, last.as_ref().map(|l| (asked.saturating_duration_since(l.at).as_secs_f64(), l.seconds, false)), engine.reach(s.buffer_seconds));
    let secs = match plan {
        no_repeat::Plan::Full(n) | no_repeat::Plan::NewPart(n) | no_repeat::Plan::Extend(n) => n,
    };
    if last_age.is_some_and(|a| a > secs as f64 + 1.0) {
        crate::log!("[rewind] auto clip not saved, your last clip has it: {title}");
        return Ok(false);
    }
    let end_ms = engine.save_clip(secs, &out).map_err(ffmpeg::explain_own_block)?;
    note_end(app, &out, end_ms);
    let cut = kills.last().map(|k| autoclip::waiting(*k, now)).filter(|c| *c > 0.0).map_or(0.0, |c| match cut_wait(app, &out, c) {
        Ok(()) => c,
        Err(e) => {
            crate::log!("[rewind] couldn't cut the wait off an auto clip: {e}");
            0.0
        }
    });
    let ended = asked.checked_sub(Duration::from_secs_f64(cut)).unwrap_or(asked);
    no_repeat::set_last(no_repeat::LastSave { at: ended, path: out.clone(), seconds: secs.saturating_sub(cut as u32), auto: true });
    if let (no_repeat::Plan::NewPart(_), Some(l), Ok(dir)) = (plan, &last, data_file(app, ""))
        && let Err(e) = no_repeat::note(&dir, &out, &l.path)
    {
        crate::log!("[rewind] couldn't note which clip this continues: {e}");
    }
    if s.auto_sound {
        sound::saved(&s.save_sound_kind);
    }
    let entry = autoclip::Entry {
        file: out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        title,
        folder,
        saved_ms: now,
        seconds: library::probe(&out.to_string_lossy()).map(|p| p.duration).unwrap_or(0.0),
        // Kills before the clip's start are in the clip before it.
        from_end: kills.iter().map(|k| (end_ms.unwrap_or(now) - k) as f64 / 1000.0).filter(|f| *f <= secs as f64 + 1.0).map(|f| f - cut).collect(),
        death,
    };
    crate::log!("[rewind] auto clip: {} ({:.0} s)", entry.title, entry.seconds);
    if let Err(e) = autoclip::add(&data_file(app, "")?, &root, entry) {
        crate::log!("[rewind] couldn't note the auto clip: {e}");
    }
    let _ = app.emit("auto-clips-changed", ());
    Ok(true)
}

/// Cut `secs` off the end of an auto clip just saved, in place (a copy, nothing re-encoded).
fn cut_wait(app: &AppHandle, clip: &Path, secs: f64) -> Result<(), String> {
    let path = clip.to_string_lossy();
    let len = duration_of(&path).ok_or("couldn't read its length")?;
    let dates = library::dates_of(clip);
    let made = library::trim(&path, 0.0, len - secs, false, &audio_edit::AudioEdit::default())?;
    library::keep_notes(&path, &made, &[(0.0, len - secs)], false);
    if let Some(d) = dates {
        library::set_dates(Path::new(&made), d);
    }
    std::fs::rename(&made, clip).map_err(|e| {
        let _ = std::fs::remove_file(&made);
        e.to_string()
    })?;
    // So the match panel still knows when it was.
    let end_ms = clip_ends(app).get(&end_key(&path)).and_then(|e| e.end_ms);
    remember_end(app, &path, Some(Tail { cut: Some(secs), end_ms, parts: Vec::new() }));
    Ok(())
}

/// League's live data while it runs: who's in the game, every 10 s, for finding streamers
/// afterwards (league_live), and your kills, every second, for auto clips. Only what's
/// turned on is asked for, and the answers come from this PC.
fn follow_league(app: &AppHandle) {
    let Ok(client) = league_live::client() else { return };
    let mut w = autoclip::Watcher::default();
    let mut noted: Option<Instant> = None;
    // Auto clips saved this match, looks in a row with no answer, and whether a failed
    // save was already reported this match.
    let (mut saved, mut silent, mut told) = (0u32, 0u32, false);
    loop {
        let on = |f: fn(&Settings) -> bool| f(&app.state::<AppState>().settings.lock().unwrap_or_else(|e| e.into_inner()));
        let (auto, streamers) = (on(|s| s.extra(s.auto_clips)), on(|s| s.streamers));
        let playing = (auto || streamers) && games::running_game().as_deref() == Some("League of Legends");
        if playing && streamers && noted.is_none_or(|t| t.elapsed() >= league_live::EVERY) {
            noted = Some(Instant::now());
            if let (Some(body), Ok(dir)) = (league_live::fetch(&client), data_file(app, "")) {
                let _ = league_live::note(&dir, &body, chrono::Utc::now().timestamp_millis());
            }
        }
        // Without auto clips too: who won would be missed otherwise.
        if playing {
            match league_live::events(&client) {
                Some(ev) => {
                    silent = 0;
                    // Who won is only said in the moments before the game closes.
                    if ev["Events"].as_array().into_iter().flatten().any(|e| e["EventName"].as_str() == Some("GameEnd")) {
                        noted = None;
                    }
                    if auto
                        && w.has_news(&ev)
                        && let Some(clock) = league_live::clock(&client)
                    {
                        let now = chrono::Utc::now().timestamp_millis();
                        w.tick(clock);
                        if w.me.is_none() {
                            w.me = league_live::fetch(&client).as_ref().and_then(autoclip::Me::from);
                        }
                        w.feed(&ev, clock, now);
                    }
                }
                None => silent = silent.saturating_add(1),
            }
        }
        if let Some(m) = w.due(chrono::Utc::now().timestamp_millis())
            && auto
            && m.passes(&settings_of(app).auto_min)
        {
            let from = m.kills.first().copied().unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
            match save_moment(app, "League of Legends", m.title(), from, &m.kills) {
                Ok(made) => {
                    saved += u32::from(made);
                    w.deaths_saved();
                }
                Err(e) => {
                    crate::log!("[rewind] couldn't save an auto clip ({}): {e}", m.title());
                    if !told {
                        told = true;
                        let _ = app.emit("clip-error", format!("An auto clip couldn't be saved: {e}"));
                    }
                }
            }
        }
        if let Some((at, title)) = w.due_death(chrono::Utc::now().timestamp_millis())
            && auto
            && on(|s| s.auto_deaths)
        {
            match save_auto(app, "League of Legends", title.clone(), at, &[at], true) {
                Ok(made) => saved += u32::from(made),
                Err(e) => {
                    crate::log!("[rewind] couldn't save an auto clip ({title}): {e}");
                    if !told {
                        told = true;
                        let _ = app.emit("clip-error", format!("An auto clip couldn't be saved: {e}"));
                    }
                }
            }
        }
        // The match is over (League stops answering): say how many there are, once.
        if !w.pending() && (!playing || silent >= 3) {
            if saved > 0 {
                let _ = app.emit("auto-clips-ready", saved);
            }
            (saved, told) = (0, false);
        }
        let busy = w.pending() || (playing && streamers && noted.is_none()) || (playing && auto && silent < 3);
        thread::sleep(if busy { Duration::from_secs(1) } else if playing { Duration::from_secs(3) } else { league_live::EVERY });
    }
}

/// What CS2 sends (cs2_live): asks it to while auto clips or your Discord match need it,
/// and saves your kills.
fn follow_cs2(app: &AppHandle) {
    let mut asked: Option<(bool, bool)> = None;
    let (mut saved, mut told) = (0u32, false);
    loop {
        let s = settings_of(app);
        let auto = s.extra(s.auto_clips);
        // Performance mode leaves this alone: Stats needs it, and CS2 only reads a change when it starts.
        let want = (s.auto_clips || (s.discord_presence && s.discord_match_on), s.auto_clips);
        if asked != Some(want) {
            cs2_live::set(want.0, want.1);
            asked = Some(want);
        }
        let playing = auto && games::running_game().is_some_and(|g| g.eq_ignore_ascii_case(cs2_live::GAME) || g.eq_ignore_ascii_case("cs2"));
        if let Some(m) = cs2_live::due(chrono::Utc::now().timestamp_millis())
            && auto
            && m.passes(&s.auto_min)
        {
            match save_moment(app, cs2_live::GAME, cs2_live::title(&m), m.kills[0], &m.kills) {
                Ok(made) => saved += u32::from(made),
                Err(e) => {
                    crate::log!("[rewind] couldn't save an auto clip ({}): {e}", cs2_live::title(&m));
                    if !told {
                        told = true;
                        let _ = app.emit("clip-error", format!("An auto clip couldn't be saved: {e}"));
                    }
                }
            }
        }
        if let (Some(r), Ok(dir)) = (cs2_live::ended(), data_file(app, "")) {
            stats::keep(&dir, stats::CS2_FILE, r);
        }
        // The match is over: say how many there are, once.
        let (pending, in_match) = cs2_live::busy();
        if !pending && (!playing || !in_match) {
            if saved > 0 {
                let _ = app.emit("auto-clips-ready", saved);
            }
            (saved, told) = (0, false);
        }
        thread::sleep(if pending || playing { Duration::from_secs(1) } else { league_live::EVERY });
    }
}

/// Teamfight Tactics' files while it runs, for auto clips (every second) and Stats (tft_live).
fn follow_tft(app: &AppHandle) {
    let mut tft: Option<tft_live::Follower> = None;
    let (mut saved, mut told) = (0u32, false);
    loop {
        let s = settings_of(app);
        let auto = s.extra(s.auto_clips);
        let playing = games::running_game().as_deref() == Some(tft_live::GAME);
        if playing && tft.is_none() {
            tft = tft_live::Follower::new();
        }
        if let Some(t) = &mut tft {
            let now = chrono::Utc::now().timestamp_millis();
            if playing {
                t.look(now);
            }
            if let (Some(r), Ok(dir)) = (t.ended(), data_file(app, "")) {
                stats::keep(&dir, stats::TFT_FILE, r);
            }
            if let Some(m) = t.due(now)
                && auto
            {
                match save_moment(app, tft_live::GAME, m.title(), m.from, &[]) {
                    Ok(made) => saved += u32::from(made),
                    Err(e) => {
                        crate::log!("[rewind] couldn't save an auto clip ({}): {e}", m.title());
                        if !told {
                            told = true;
                            let _ = app.emit("clip-error", format!("An auto clip couldn't be saved: {e}"));
                        }
                    }
                }
            }
            // The match is decided: say how many there are, once.
            if !t.pending() && (!playing || t.over()) {
                if saved > 0 {
                    let _ = app.emit("auto-clips-ready", saved);
                }
                (saved, told) = (0, false);
                if !playing {
                    tft = None;
                }
            }
        }
        thread::sleep(match tft {
            Some(_) if auto => Duration::from_secs(1),
            Some(_) => Duration::from_secs(5),
            None => league_live::EVERY,
        });
    }
}

/// Fortnite's replay while it's being written, for auto clips.
fn follow_fortnite(app: &AppHandle) {
    let mut fortnite: Option<fortnite_live::Follower> = None;
    let (mut saved, mut told) = (0u32, false);
    loop {
        let s = settings_of(app);
        let playing = s.extra(s.auto_clips) && games::running_game().as_deref() == Some(fortnite_live::GAME);
        if playing && fortnite.is_none() {
            fortnite = fortnite_live::Follower::new();
        }
        if let Some(f) = &mut fortnite {
            let now = chrono::Utc::now().timestamp_millis();
            if playing {
                f.look(now);
            }
            // Closed: nothing else can follow.
            if let Some(m) = f.due(if playing { now } else { i64::MAX })
                && m.passes(&s.auto_min)
            {
                match save_moment(app, fortnite_live::GAME, cs2_live::title(&m), m.kills[0], &m.kills) {
                    Ok(made) => saved += u32::from(made),
                    Err(e) => {
                        crate::log!("[rewind] couldn't save an auto clip ({}): {e}", cs2_live::title(&m));
                        if !told {
                            told = true;
                            let _ = app.emit("clip-error", format!("An auto clip couldn't be saved: {e}"));
                        }
                    }
                }
            }
            // The match is over: say how many there are, once.
            if !f.pending() && (!playing || f.over) {
                if saved > 0 {
                    let _ = app.emit("auto-clips-ready", saved);
                }
                (saved, told) = (0, false);
                if !playing {
                    fortnite = None;
                }
            }
        }
        thread::sleep(if fortnite.is_some() { Duration::from_secs(2) } else { league_live::EVERY });
    }
}

/// Siege's match replays while it runs, for auto clips: it saves one as each round ends.
fn follow_siege(app: &AppHandle) {
    let mut siege: Option<siege_replay::Follower> = None;
    let (mut saved, mut told) = (0u32, false);
    loop {
        let s = settings_of(app);
        let game = games::running_game().filter(|g| s.extra(s.auto_clips) && g.to_lowercase().contains("rainbow six"));
        if let Some(game) = &game {
            let f = siege.get_or_insert_with(siege_replay::Follower::new);
            if let Some(mut m) = f.look(chrono::Utc::now().timestamp_millis())
                && m.passes(&s.auto_min)
            {
                // A long round's first kills can be older than the buffer.
                let oldest = chrono::Utc::now().timestamp_millis() - i64::from(s.buffer_seconds) * 1000;
                m.kills.retain(|k| *k > oldest);
                let title = cs2_live::title(&m);
                match m.kills.first().map(|from| save_moment(app, game, title.clone(), *from, &m.kills)) {
                    Some(Ok(made)) => saved += u32::from(made),
                    Some(Err(e)) => {
                        crate::log!("[rewind] couldn't save an auto clip ({title}): {e}");
                        if !told {
                            told = true;
                            let _ = app.emit("clip-error", format!("An auto clip couldn't be saved: {e}"));
                        }
                    }
                    None => crate::log!("[rewind] auto clip missed, older than the buffer: {title}"),
                }
            }
        }
        // The match is over: say how many there are, once.
        if game.is_none() || siege.as_ref().is_some_and(|f| f.over) {
            if saved > 0 {
                let _ = app.emit("auto-clips-ready", saved);
            }
            (saved, told) = (0, false);
        }
        if game.is_none() {
            siege = None;
        }
        thread::sleep(if siege.is_some() { Duration::from_secs(2) } else { league_live::EVERY });
    }
}

/// Auto clips nobody kept go to the Recycle Bin after the days picked in Settings.
/// Once an hour, and never while a game is open.
fn tidy_auto_clips(app: &AppHandle) {
    thread::sleep(Duration::from_secs(120));
    loop {
        let s = settings_of(app);
        if s.auto_days > 0
            && !games::game_running()
            && let Ok(data) = data_file(app, "")
        {
            let old = autoclip::too_old(&autoclip::roots(&data, &s.clips_dir), s.auto_days, chrono::Utc::now().timestamp_millis());
            let gone = old.iter().filter(|p| library::discard(p).map_err(|e| crate::log!("[rewind] couldn't delete an old auto clip: {e}")).is_ok()).count();
            if gone > 0 {
                crate::log!("[rewind] {gone} auto clip(s) not kept for {} days: moved to the Recycle Bin", s.auto_days);
                let _ = app.emit("auto-clips-changed", ());
            }
        }
        thread::sleep(Duration::from_secs(3600));
    }
}

#[tauri::command]
async fn auto_clips(app: AppHandle) -> Result<Vec<autoclip::AutoClip>, String> {
    let (s, data) = (settings_of(&app), data_file(&app, "")?);
    blocking(move || Ok(autoclip::list(&autoclip::roots(&data, &s.clips_dir)))).await
}

/// Keep an auto clip: it moves into its game's folder, like any other clip. Returns where.
#[tauri::command]
async fn keep_auto_clip(app: AppHandle, path: String) -> Result<String, String> {
    let (s, data) = (settings_of(&app), data_file(&app, "")?);
    let a = app.clone();
    blocking(move || {
        let c = autoclip::find(&autoclip::roots(&data, &s.clips_dir), &path).ok_or("That clip isn't waiting in Auto clips any more.")?;
        let from = PathBuf::from(&c.path);
        // The kills become marked moments, for Montage's Find highlights, and stay on Studio's
        // timeline. The clip is fine without.
        if !c.kills.is_empty() {
            let dates = library::dates_of(&from);
            let marks = c.kills.iter().map(|k| format!("{:.1}", c.seconds - k)).collect::<Vec<_>>().join(",");
            // From its end, as the kills were found: the file may be a little longer or shorter than planned.
            let len = library::probe(&c.path).map(|p| p.duration).unwrap_or(c.seconds);
            let kills = autoclip::kills_tag(len, &c.kills.iter().map(|k| len - (c.seconds - k)).filter(|k| *k >= 0.0).collect::<Vec<_>>());
            match library::set_format_tags(&from, &[(MARKS_TAG, &marks), (autoclip::KILLS_TAG, &kills)]) {
                Ok(()) => {
                    if let Some(d) = dates {
                        library::set_dates(&from, d);
                    }
                }
                Err(e) => crate::log!("[rewind] couldn't mark the kills in an auto clip: {e}"),
            }
        }
        let dir = PathBuf::from(&s.clips_dir).join(consolidate::safe_name(&merged_name(&s, c.folder)));
        let dest = free_name(&s, &dir, &from.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        autoclip::move_to(&from, &dest)?;
        let dest = as_saved(&s, dest);
        let _ = a.emit("auto-clips-changed", ());
        let _ = a.emit("clips-changed", ());
        if !s.nas_dir.is_empty() {
            nas::clip_saved();
        }
        Ok(dest.to_string_lossy().into_owned())
    })
    .await
}

/// Auto clips you don't want, to the Recycle Bin (Undo is `restore_clips`).
#[tauri::command]
async fn delete_auto_clips(app: AppHandle, paths: Vec<String>) -> Result<library::DeleteResult, String> {
    let (s, data) = (settings_of(&app), data_file(&app, "")?);
    let res = blocking(move || {
        let roots = autoclip::roots(&data, &s.clips_dir);
        let mut res = library::DeleteResult::default();
        for p in paths {
            match autoclip::find(&roots, &p).ok_or("That clip isn't waiting in Auto clips any more.".to_string()).and_then(|c| library::discard(Path::new(&c.path))) {
                Ok(()) => res.deleted.push(p),
                Err(e) => res.failed.push((p, e)),
            }
        }
        Ok(res)
    })
    .await;
    let _ = app.emit("auto-clips-changed", ());
    res
}

/// Start or stop a recording. Returns the saved file when stopping.
fn toggle_record_now(app: &AppHandle) -> Result<Option<String>, String> {
    let st = app.state::<AppState>();
    #[cfg(windows)]
    let mut ai_gate = st.ai_gate.lock().unwrap_or_else(|e| e.into_inner());
    if !st.engine.is_recording() && !settings_of(app).recording_enabled {
        return Err("Recordings are off. Turn them on in Settings → Recording, under more options.".into());
    }
    if st.engine.is_recording() {
        let stopped = st.engine.stop_recording();
        let s = settings_of(app);
        if s.save_sound {
            if stopped.is_ok() { sound::saved(&s.save_sound_kind) } else { sound::failed() }
        }
        let files = stopped?;
        #[cfg(windows)]
        ai_gate.recording_stopped();
        nas::clip_saved();
        for f in &files {
            let _ = app.emit("clip-saved", f);
        }
        let _ = app.emit("recording-changed", false);
        Ok(files.into_iter().next())
    } else {
        let settings = settings_of(app);
        if native::window::selected().is_some() && (settings.capture_engine != "native" || !encoders::is_nvenc()) {
            return Err("App windows can only be recorded with an NVIDIA graphics card. Choose Screen in Live before recording.".into());
        }
        #[cfg(windows)]
        ai_gate.recording_starting()?;
        let out = output_path(&settings, true).with_extension(if settings.record_as_mp4 { "mp4" } else { "mkv" });
        if let Err(e) = st.engine.start_recording(&out) {
            #[cfg(windows)]
            ai_gate.recording_stopped();
            return Err(e);
        }
        let _ = app.emit("recording-changed", true);
        Ok(None)
    }
}

fn in_background(app: &AppHandle, job: fn(&AppHandle) -> Result<(), String>) {
    let app = app.clone();
    thread::spawn(move || {
        if let Err(e) = job(&app) {
            let _ = app.emit("clip-error", e);
        }
    });
}

/// Why each hotkey couldn't be used (None = working, or none set), for Settings.
#[derive(serde::Serialize, Clone, Default, PartialEq, Debug)]
pub struct HotkeyProblems {
    save: Option<String>,
    record: Option<String>,
    stream: Option<String>,
    mark: Option<String>,
}
static HOTKEY_PROBLEMS: Mutex<HotkeyProblems> = Mutex::new(HotkeyProblems { save: None, record: None, stream: None, mark: None });

fn hotkey_problem(key: &str, e: impl std::fmt::Display) -> String {
    let e = e.to_string();
    if e.contains("already registered") {
        format!("{key} is already used by another app (often NVIDIA's overlay, Medal or another recorder). Pick a different one, or turn it off in that app.")
    } else {
        format!("Couldn't use {key}: {e}")
    }
}

/// Register each hotkey on its own, so one another app has taken doesn't stop the
/// other (or the rest of Settings) from working. The record hotkey only while
/// recordings are on. Problems are kept for Settings to show under each hotkey.
fn apply_hotkeys(app: &AppHandle, s: &Settings) {
    let gs = app.global_shortcut();
    hotkey_check::hotkeys_changing();
    let _ = gs.unregister_all();
    let mut p = HotkeyProblems::default();
    if !s.hotkey.is_empty() {
        if let Err(e) = gs.register(s.hotkey.as_str()) {
            p.save = Some(hotkey_problem(&s.hotkey, e));
        }
    }
    if s.recording_enabled && !s.record_hotkey.is_empty() {
        if let Err(e) = gs.register(s.record_hotkey.as_str()) {
            p.record = Some(hotkey_problem(&s.record_hotkey, e));
        }
    }
    if s.live_enabled && !s.stream_hotkey.is_empty() {
        if let Err(e) = gs.register(s.stream_hotkey.as_str()) {
            p.stream = Some(hotkey_problem(&s.stream_hotkey, e));
        }
    }
    if !s.mark_hotkey.is_empty() {
        if let Err(e) = gs.register(s.mark_hotkey.as_str()) {
            p.mark = Some(hotkey_problem(&s.mark_hotkey, e));
        }
    }
    for e in [&p.save, &p.record, &p.stream, &p.mark].into_iter().flatten() {
        crate::log!("{e}");
    }
    *HOTKEY_PROBLEMS.lock().unwrap_or_else(|e| e.into_inner()) = p;
    let _ = app.emit("hotkeys-changed", ());
}

#[tauri::command]
fn hotkey_problems() -> HotkeyProblems {
    HOTKEY_PROBLEMS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

// ---------- Live streaming (stream.rs) ----------

/// Go live with the saved setup. Not set up yet: opens the window on the setup instead.
fn go_live(app: &AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    #[cfg(windows)]
    let _source_lock = st.ai_gate.lock().unwrap_or_else(|e| e.into_inner());
    st.engine.check_window_source(false)?;
    let s = settings_of(app);
    if !s.live_enabled {
        return Err("Live streaming is off. Turn it on in Settings → Connections.".into());
    }
    if !s.stream_ready {
        show_main(app);
        let _ = app.emit("stream-setup", ());
        return Err("Set up streaming first: pick where to stream and paste your stream key.".into());
    }
    if s.capture_engine != "native" || !encoders::is_nvenc() {
        return Err("Streaming needs an NVIDIA graphics card.".into());
    }
    let key = secrets::get(&data_file(app, "secrets.json")?, "stream_key").unwrap_or_default();
    if key.trim().is_empty() && s.stream_platform != "custom" {
        return Err(format!("Add your {} stream key first (Settings → Connections).", stream::platform_label(&s.stream_platform)));
    }
    let server = stream::ingest(&s.stream_platform, &s.stream_server);
    let mut codec = stream::codec_for(&s.stream_platform, &s.stream_codec);
    if !native::nvenc::supported_codecs().iter().any(|c| c.setting() == codec) {
        codec = "h264";
    }
    stream::streamer().start(stream::Target {
        platform: s.stream_platform.clone(),
        url: stream::full_url(&server, &key),
        key,
        format: stream::Format { codec, height: s.stream_height, fps: s.stream_fps, kbps: s.stream_bitrate },
    })?;
    let _ = app.emit("stream-status", stream::streamer().status());
    Ok(())
}

fn end_stream(app: &AppHandle) {
    stream::streamer().stop();
    let _ = app.emit("stream-status", stream::streamer().status());
}

/// Alt+F8, the tray, Stream Deck: go live, or end the stream.
pub(crate) fn toggle_stream_now(app: &AppHandle) -> Result<(), String> {
    if stream::streamer().is_on() {
        end_stream(app);
        Ok(())
    } else {
        go_live(app)
    }
}

#[tauri::command]
fn stream_status() -> stream::StreamStatus {
    stream::streamer().status()
}

#[tauri::command]
async fn stream_start(app: AppHandle) -> Result<(), String> {
    blocking(move || go_live(&app)).await
}

#[tauri::command]
async fn stream_stop(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        end_stream(&app);
        Ok(())
    })
    .await
}

/// The mic in the stream: off mutes it there at once (no reconnect). On also turns the
/// mic itself on if it was off (that restarts capture, so a live stream reconnects).
#[tauri::command]
fn stream_set_mic(app: AppHandle, on: bool) -> Result<(), String> {
    stream::streamer().set_mic(on);
    let s = settings_of(&app);
    if on && !s.mic_enabled {
        set_settings(app.clone(), Settings { mic_enabled: true, ..s })?;
    }
    let _ = app.emit("stream-status", stream::streamer().status());
    Ok(())
}

/// The clipboard's text, for pasting a stream key into its (hidden) field.
#[tauri::command]
fn clipboard_text() -> Result<String, String> {
    upload::read_clipboard().map(|t| t.trim().to_string())
}

/// Check a server (and on Twitch the key and upload) before going live. `key`: one typed
/// but not saved yet; None uses the saved one. Nothing comes back but the verdict.
#[tauri::command]
async fn stream_test(app: AppHandle, platform: String, server: String, key: Option<String>, kbps: u32) -> Result<stream::TestResult, String> {
    let file = data_file(&app, "secrets.json")?;
    blocking(move || {
        let key = key.filter(|k| !k.trim().is_empty()).or_else(|| secrets::get(&file, "stream_key")).unwrap_or_default();
        Ok(stream::test(&platform, &stream::ingest(&platform, &server), &key, kbps))
    })
    .await
}

/// The tray's "Start / stop recording" item, shown only while recordings are on.
struct TrayRecord {
    menu: Menu<tauri::Wry>,
    item: MenuItem<tauri::Wry>,
}

fn show_tray_record(app: &AppHandle, on: bool) {
    if let Some(t) = app.try_state::<TrayRecord>() {
        let _ = t.menu.remove(&t.item);
        if on {
            let _ = t.menu.insert(&t.item, 1);
        }
    }
}

/// The app icon, with a red "live" dot in the corner while capturing (like OBS).
fn tray_icon(base: &tauri::image::Image<'_>, live: bool) -> tauri::image::Image<'static> {
    let (w, h) = (base.width(), base.height());
    let mut px = base.rgba().to_vec();
    if live {
        let size = w.min(h) as f32;
        let r = size * 0.16; // dot radius
        let ring = size * 0.05; // dark outline so it reads on any taskbar
        let (cx, cy) = (w as f32 - r - ring, h as f32 - r - ring);
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let color = if d <= r {
                    Some([0xFF, 0x3B, 0x30])
                } else if d <= r + ring {
                    Some([0x0E, 0x10, 0x14])
                } else {
                    None
                };
                if let Some([cr, cg, cb]) = color {
                    // Soft 1px edge
                    let edge = (r + ring - d).clamp(0.0, 1.0);
                    let i = ((y * w + x) * 4) as usize;
                    let a = edge;
                    px[i] = (cr as f32 * a + px[i] as f32 * (1.0 - a)) as u8;
                    px[i + 1] = (cg as f32 * a + px[i + 1] as f32 * (1.0 - a)) as u8;
                    px[i + 2] = (cb as f32 * a + px[i + 2] as f32 * (1.0 - a)) as u8;
                    px[i + 3] = (255.0 * a + px[i + 3] as f32 * (1.0 - a)) as u8;
                }
            }
        }
    }
    tauri::image::Image::new_owned(px, w, h)
}

fn apply_autostart(app: &AppHandle, on: bool) {
    let a = app.autolaunch();
    let _ = if on { a.enable() } else { a.disable() };
}

/// At launch the window waits (hidden) until the page has your clips on it, so it
/// never opens empty and fills in: see main_ready, with a 2 s fallback.
static MAIN_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// This launch opens the window (not started in the tray): the start-up animation plays,
/// once. Opening it from the tray later never plays it.
static INTRO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn show_main(app: &AppHandle) {
    MAIN_WAITING.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The tray panel's width (tauri.conf.json), before display scaling.
const FLY_WIDTH: f64 = 380.0;

/// Where the tray panel goes: how tall it should be for its width (its page measures
/// that), and the tray click it opened from, so it stays put there when its height changes.
struct Fly {
    ratio: f64,
    at: PhysicalPosition<f64>,
}

static FLY: Mutex<Fly> = Mutex::new(Fly { ratio: 560.0 / FLY_WIDTH, at: PhysicalPosition { x: 0.0, y: 0.0 } });

/// The panel's place and height beside a tray click, inside the screen's work area
/// (x, y, width, height), which leaves out the taskbar. It opens away from the nearer edge.
fn fly_place(at: (f64, f64), size: (f64, f64), work: (f64, f64, f64, f64)) -> (f64, f64, f64) {
    const GAP: f64 = 8.0;
    let (left, top, right, bottom) = (work.0 + GAP, work.1 + GAP, work.0 + work.2 - GAP, work.1 + work.3 - GAP);
    let h = size.1.min(bottom - top).max(1.0);
    let x = (at.0 - size.0 + 24.0).min(right - size.0).max(left);
    let y = if at.1 > (top + bottom) / 2.0 { at.1 - 16.0 - h } else { at.1 + 16.0 };
    (x, y.min(bottom - h).max(top), h)
}

fn lay_flyout(w: &tauri::WebviewWindow) {
    let (ratio, at) = {
        let f = FLY.lock().unwrap_or_else(|e| e.into_inner());
        (f.ratio, f.at)
    };
    let Some(m) = w.monitor_from_point(at.x, at.y).ok().flatten().or_else(|| w.primary_monitor().ok().flatten()) else { return };
    let a = m.work_area();
    let width = FLY_WIDTH * m.scale_factor();
    let (x, y, h) = fly_place(
        (at.x, at.y),
        (width, (width * ratio).ceil()),
        (a.position.x as f64, a.position.y as f64, a.size.width as f64, a.size.height as f64),
    );
    let place = PhysicalPosition::new(x.round() as i32, y.round() as i32);
    // The place first: crossing to a screen with another scale resizes the window.
    let _ = w.set_position(place);
    let _ = w.set_size(PhysicalSize::new(width.round() as u32, h.round() as u32));
    let _ = w.set_position(place);
}

fn toggle_flyout(app: &AppHandle, at: PhysicalPosition<f64>) {
    let Some(w) = app.get_webview_window("flyout") else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    // A click on the tray icon blurs (and hides) the flyout first; don't reopen it.
    if app.state::<AppState>().flyout_hidden_at.lock().unwrap_or_else(|e| e.into_inner()).elapsed() < Duration::from_millis(300) {
        return;
    }
    FLY.lock().unwrap_or_else(|e| e.into_inner()).at = at;
    lay_flyout(&w);
    let _ = w.show();
    let _ = w.set_focus();
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

// ---------- commands ----------

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    settings_of(&app)
}

/// "Always one monitor": keep the chosen screen's hardware id next to its
/// DISPLAY number, so it's found again when Windows renumbers the displays
/// (after a driver update, a cable swap, waking up…). A screen picked by
/// number alone (an older version, the Stream Deck) gets its id here, and
/// one that was renumbered gets its new number.
fn pin_monitor(s: &mut Settings, old: Option<&Settings>) {
    if s.monitor_mode != "fixed" {
        return;
    }
    let mons = monitors::list();
    // "Always one monitor" with none chosen yet (picked in the tray, say): the
    // one being recorded now, so it's set and stays put.
    if s.fixed_monitor.is_empty() {
        if let Some(m) = mons.iter().find(|m| m.primary).or(mons.first()) {
            s.fixed_monitor = m.name.clone();
            s.fixed_monitor_id = m.id.clone();
        }
        return;
    }
    // Picked by number only (the id wasn't sent with it): look the id up again.
    if old.is_some_and(|o| o.fixed_monitor != s.fixed_monitor && o.fixed_monitor_id == s.fixed_monitor_id) {
        s.fixed_monitor_id.clear();
    }
    if let Some(m) = monitors::find_fixed(&s.fixed_monitor, &s.fixed_monitor_id, &mons) {
        if m.name != s.fixed_monitor {
            crate::log!("monitor: the chosen screen is now {} (was {})", m.name, s.fixed_monitor);
        }
        s.fixed_monitor = m.name.clone();
        s.fixed_monitor_id = m.id.clone();
    }
}

#[tauri::command]
fn set_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    let mut settings = settings.sanitized();
    apply_log(&app, &settings);
    audio::set_mic_gain_db(settings.mic_gain_db);
    audio::set_mic_clean(&settings.mic_clean);
    keys::set_on(settings.extra(settings.show_keys));
    native::window::set_game_only(settings.record_game_only);
    native::away::set_on(settings.hide_when_away);
    let st = app.state::<AppState>();
    let old = st.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    pin_monitor(&mut settings, Some(&old));
    let recording_counts = settings.recording_enabled && !settings.record_hotkey.is_empty();
    if !settings.hotkey.is_empty()
        && recording_counts
        && Shortcut::from_str(&settings.hotkey).ok() == Shortcut::from_str(&settings.record_hotkey).ok()
    {
        return Err("The clip and record hotkeys can't be the same.".into());
    }
    let same_key = |a: &str, b: &str| !a.is_empty() && !b.is_empty() && Shortcut::from_str(a).ok() == Shortcut::from_str(b).ok();
    if settings.live_enabled
        && (same_key(&settings.stream_hotkey, &settings.hotkey) || (recording_counts && same_key(&settings.stream_hotkey, &settings.record_hotkey)))
    {
        return Err("The Go live hotkey has to be different from the clip and record hotkeys.".into());
    }
    if same_key(&settings.mark_hotkey, &settings.hotkey)
        || (recording_counts && same_key(&settings.mark_hotkey, &settings.record_hotkey))
        || (settings.live_enabled && same_key(&settings.mark_hotkey, &settings.stream_hotkey))
    {
        return Err("The mark hotkey has to be different from your other hotkeys.".into());
    }
    if old.hotkey != settings.hotkey
        || old.record_hotkey != settings.record_hotkey
        || old.recording_enabled != settings.recording_enabled
        || old.stream_hotkey != settings.stream_hotkey
        || old.live_enabled != settings.live_enabled
        || old.mark_hotkey != settings.mark_hotkey
    {
        // A hotkey another app has taken is shown under it in Settings; the rest still saves.
        apply_hotkeys(&app, &settings);
    }
    if old.recording_enabled != settings.recording_enabled {
        show_tray_record(&app, settings.recording_enabled);
    }
    // Live turned off while on air: the stream ends with it.
    if old.live_enabled && !settings.live_enabled && stream::streamer().is_on() {
        end_stream(&app);
    }
    // The camera box moves, changes or turns off at once, without restarting capture.
    camera::apply(&settings);
    if old.clips_dir != settings.clips_dir {
        std::fs::create_dir_all(&settings.clips_dir)
            .map_err(|e| format!("Can't use that clips folder: {e}"))?;
    }
    // A new NAS folder must have been checked and confirmed first (see `nas_confirm`).
    if !settings.nas_dir.is_empty() && settings.nas_dir != old.nas_dir {
        let marker = nas::read_marker(std::path::Path::new(&settings.nas_dir));
        if settings.nas_library_id.is_empty() || marker.as_deref() != Some(settings.nas_library_id.as_str()) {
            return Err("Check the NAS folder first: choose it in Settings → Storage.".into());
        }
    }
    if !settings.nas_dir.is_empty() {
        let (n, c) = (settings.nas_dir.to_lowercase(), settings.clips_dir.trim_end_matches(['\\', '/']).to_lowercase());
        if n == c || n.starts_with(&format!("{c}\\")) || c.starts_with(&format!("{n}\\")) {
            return Err("The NAS folder has to be separate from the clips folder on this PC.".into());
        }
    }
    settings::save(&st.settings_path, &settings)?;
    *st.settings.lock().unwrap_or_else(|e| e.into_inner()) = settings.clone();
    library::set_twin(&settings.nas_dir, &settings.clips_dir);
    library::set_nas_app(&settings.nas_dir, &settings.nas_server);
    if old.launch_on_startup != settings.launch_on_startup {
        apply_autostart(&app, settings.launch_on_startup);
    }
    if old.nas_dir != settings.nas_dir || old.nas_remove_local != settings.nas_remove_local || old.clips_dir != settings.clips_dir {
        nas::wake();
    }
    if old.linked_folders != settings.linked_folders || old.nas_dir != settings.nas_dir {
        let _ = app.emit("clips-changed", ());
    }
    // The game finder's suggestions depend on these: show the new ones.
    if old.not_game_folders != settings.not_game_folders || old.detect_dismissed != settings.detect_dismissed || old.detect_folders != settings.detect_folders {
        let _ = app.emit("detect-changed", ());
    }
    let _ = app.emit("settings-changed", &settings);
    Ok(())
}

#[tauri::command]
fn get_status(app: AppHandle) -> engine::Status {
    app.state::<AppState>().engine.status()
}

#[tauri::command]
fn restart_capture(app: AppHandle) {
    app.state::<AppState>().engine.restart();
}

/// What the player showed for a clip in `codec` (a picture or not). If that changes what
/// "auto" records, capture restarts (never mid-recording) in the codec it can show.
#[tauri::command]
fn report_playback(app: AppHandle, codec: String, ok: bool) {
    if encoders::set_playable(&codec, ok) && settings_of(&app).encoder == "auto" {
        app.state::<AppState>().engine.restart();
    }
}

#[tauri::command]

async fn nas_check(app: AppHandle, dir: String) -> nas::FolderCheck {
    let s = settings_of(&app);
    tauri::async_runtime::spawn_blocking(move || nas::check_folder(std::path::Path::new(&s.clips_dir), std::path::Path::new(&dir)))
        .await
        .unwrap_or_default()
}

/// Mark the checked folder as the library and return its id (for `nasLibraryId`).
#[tauri::command]
async fn nas_confirm(dir: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || nas::confirm_folder(std::path::Path::new(&dir))).await.map_err(|e| e.to_string())?
}

/// Sign in to the NAS (Settings → Library & NAS → Connect) and list its shared folders.
#[tauri::command]
async fn nas_sign_in(host: String, user: String, password: String, remember: bool) -> Result<Vec<nas_connect::NasShare>, String> {
    tauri::async_runtime::spawn_blocking(move || nas_connect::connect(&host, &user, &password, remember))
        .await
        .map_err(|e| e.to_string())?
}

/// Open the share picked after signing in (making the folder in it if asked) and return its path.
#[tauri::command]
async fn nas_open_share(path: String, user: String, password: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || nas_connect::open_share(&path, &user, &password))
        .await
        .map_err(|e| e.to_string())?
}

/// The user name saved in Credential Manager for this NAS (never the password).
#[tauri::command]
fn nas_saved_login(host: String) -> Option<nas_connect::SavedLogin> {
    nas_connect::saved_login(&host)
}

#[tauri::command]
fn nas_forget_login(host: String) {
    nas_connect::forget(&host)
}

#[tauri::command]
async fn nas_pair(dir: String, server: String, code: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || nas::pair(std::path::Path::new(&dir), &server, &code)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn list_monitors() -> Vec<monitors::Monitor> {
    monitors::list()
}

#[tauri::command]
fn capture_windows() -> Vec<native::window::CaptureWindow> {
    native::window::list()
}

#[tauri::command]
fn capture_window() -> Option<native::window::WindowId> {
    native::window::selected()
}

#[tauri::command]
fn select_capture_window(app: AppHandle, window: Option<native::window::WindowId>) -> Result<(), String> {
    let st = app.state::<AppState>();
    #[cfg(windows)]
    let _source_lock = st.ai_gate.lock().unwrap_or_else(|e| e.into_inner());
    if st.engine.is_recording() || stream::hub().wanted().is_some() {
        return Err("Stop recording or streaming before changing capture sources.".into());
    }
    if let Some(window) = window {
        if settings_of(&app).capture_engine != "native" || !encoders::is_nvenc() {
            return Err("App window capture needs an NVIDIA graphics card.".into());
        }
        if !native::window::list().iter().any(|row| row.id == window) {
            return Err("That app window is no longer available. Refresh the list.".into());
        }
    }
    st.engine.change_window_source(window);
    Ok(())
}

/// Width and height in little-endian followed by RGBA pixels. Empty if unchanged.
#[tauri::command]
async fn screen_frame(
    app: AppHandle,
    name: Option<String>,
    id: Option<String>,
    live: Option<bool>,
    force: Option<bool>,
) -> Result<tauri::ipc::Response, String> {
    let s = settings_of(&app);
    tauri::async_runtime::spawn_blocking(move || {
        // A game open (in front or behind Hindsight) pauses the preview, so the game
        // gets the graphics card, unless you pressed Show anyway or turned that off.
        if force != Some(true) {
            if s.pause_preview_in_game {
                if let Some(g) = games::open_game() {
                    return Err(format!("game:{g}"));
                }
            } else if live != Some(true) && games::playing_now() {
                return Err("game:foreground".into());
            }
        }
        let monitor = monitors::preview_source(
            name.as_deref().unwrap_or(""), id.as_deref().unwrap_or(""),
            &s.monitor_mode, &s.fixed_monitor, &s.fixed_monitor_id,
        )?;
        let window = if live == Some(true) { native::window::selected() } else { None };
        native::preview::frame(monitor, window, s.draw_cursor).map(tauri::ipc::Response::new)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn screen_preview(app: AppHandle) -> Result<tauri::ipc::Response, String> {
    let s = settings_of(&app);
    tauri::async_runtime::spawn_blocking(move || {
        // A game in front, or left within the last 10 minutes and still open. (Not
        // game_running: that counts a game left open in the background for hours,
        // which kept the preview paused with no game being played.)
        if let Some(g) = games::current_game() {
            return Err(format!("game:{g}"));
        }
        let mons = monitors::list();
        let m = monitors::pick(&s.monitor_mode, &s.fixed_monitor, &s.fixed_monitor_id, &mons).ok_or("No screen found")?;
        monitors::preview_png(&m, 960).map(tauri::ipc::Response::new)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// May a clip play in its picture while the mouse is on it: on in Settings, and no game
/// in front. One left open behind Hindsight doesn't count (game_running did, and a League
/// client waiting in the background kept every clip still): you're looking at your clips,
/// it costs a few % of the graphics card, and it stops when the game comes back to the front.
#[tauri::command]
async fn hover_play(app: AppHandle) -> bool {
    settings_of(&app).hover_play && !games::playing_now()
}

/// Cameras that can be drawn into clips.
#[tauri::command]
async fn list_cameras() -> Vec<camera::CameraInfo> {
    tauri::async_runtime::spawn_blocking(camera::list).await.unwrap_or_default()
}

/// The background effect getting ready (its download) or why it can't run.
#[tauri::command]
fn camera_note() -> Option<String> {
    camera::note()
}

/// The camera box as it will look in Live and Settings. "starting" while it opens.
#[tauri::command]
async fn camera_preview() -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(|| camera::preview_frame().map(tauri::ipc::Response::new))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn list_audio_inputs() -> Vec<String> {
    audio::input_devices()
}

#[tauri::command]
async fn save_clip(app: AppHandle, seconds: Option<u32>) -> Result<String, String> {
    blocking(move || save_now(&app, seconds)).await
}

#[tauri::command]
async fn toggle_recording(app: AppHandle) -> Result<Option<String>, String> {
    blocking(move || toggle_record_now(&app)).await
}

#[tauri::command]
async fn list_clips(app: AppHandle) -> Result<Vec<library::ClipFile>, String> {
    let s = settings_of(&app);
    blocking(move || {
        let nas = nas::listing(&s.nas_dir);
        let linked = linked_roots(&s);
        Ok(library::scan_all(PathBuf::from(&s.clips_dir).as_path(), &s.external_files, &nas, &linked, &s.nas_dir))
    })
    .await
}

/// Shift held as Hindsight started: open without the custom theme this time.
static SAFE_START: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
fn shift_held() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    (unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } as u16) & 0x8000 != 0
}
#[cfg(not(windows))]
fn shift_held() -> bool {
    false
}

#[tauri::command]
fn safe_start() -> bool {
    SAFE_START.load(std::sync::atomic::Ordering::Relaxed)
}

/// Settings › Look › Import: a theme file's CSS (a .css file, 200 KB at most).
#[tauri::command]
async fn read_theme(path: String) -> Result<String, String> {
    blocking(move || {
        let p = PathBuf::from(&path);
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")) {
            return Err("Pick a .css file.".into());
        }
        if std::fs::metadata(&p).map_err(|e| e.to_string())?.len() > 200_000 {
            return Err("That file is too big to be a theme.".into());
        }
        std::fs::read_to_string(&p).map_err(|_| "Couldn't read that file as text.".into())
    })
    .await
}

/// Settings › Look › Export: the theme saved as a .css file where you picked.
#[tauri::command]
async fn export_theme(path: String, css: String) -> Result<(), String> {
    blocking(move || {
        let p = PathBuf::from(&path);
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")) || css.len() > 200_000 {
            return Err("A theme is saved as a .css file.".into());
        }
        std::fs::write(&p, css).map_err(|e| format!("Couldn't save it: {e}"))
    })
    .await
}

/// Which clip each clip continues (file name → file name, lower case keys), for the
/// "Continues …" tag on its card and its Combine button. Not once trims took them apart.
#[tauri::command]
async fn clip_continues(app: AppHandle) -> Result<std::collections::HashMap<String, String>, String> {
    let dir = data_file(&app, "")?;
    blocking(move || {
        let (mut all, ends) = (no_repeat::load(&dir), clip_ends(&app));
        all.retain(|clip, prev| still_close(ends.get(&end_key(prev)), ends.get(&end_key(clip))));
        Ok(all)
    })
    .await
}

/// A clip started where `prev` ended when it was saved: is no more than 10 s missing between
/// them now? Yes if it can't be told (older clips, or cut inside).
fn still_close(prev: Option<&ClipEnd>, next: Option<&ClipEnd>) -> bool {
    let Some(cut) = prev.map_or(Some(0.0), |p| p.cut) else { return true };
    // Trimmed itself (a length is only noted then): from where it starts now.
    let trimmed = next.filter(|n| n.len > 0.0).and_then(|n| Some((n.end_ms? - prev?.end_ms?) as f64 / 1000.0 - n.cut? - n.len));
    cut + trimmed.unwrap_or(0.0).max(0.0) <= 10.0
}

/// MP3s saved from Studio ("Audio only") in the clips folder, for the Clips page.
#[tauri::command]
async fn list_audio(app: AppHandle) -> Result<Vec<library::ClipFile>, String> {
    let s = settings_of(&app);
    blocking(move || Ok(library::scan_audio(PathBuf::from(&s.clips_dir).as_path(), &s.external_files, &nas::audio_listing(&s.nas_dir)))).await
}

/// Linked folders with a label: the recorder's name if it's that recorder's folder.
fn linked_roots(s: &Settings) -> Vec<library::LinkedRoot> {
    if s.linked_folders.is_empty() {
        return Vec::new();
    }
    let known = bench::recorders::clip_folders();
    s.linked_folders
        .iter()
        .map(|p| library::LinkedRoot {
            path: PathBuf::from(p),
            label: known
                .iter()
                .find(|k| k.path.eq_ignore_ascii_case(p.trim_end_matches(['\\', '/'])))
                .map(|k| k.label.clone())
                .unwrap_or_else(|| PathBuf::from(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone())),
        })
        .collect()
}

#[tauri::command]
fn get_nas_state() -> nas::NasState {
    nas::state()
}

#[tauri::command]
fn sync_nas_now() {
    nas::wake();
}

/// Stop (or resume) NAS copying and freeing up, from the status bar.
#[tauri::command]
fn stop_nas_sync(stop: bool) {
    nas::set_stopped(stop);
}

fn linked_root_for(s: &Settings, folder: &str) -> Result<library::LinkedRoot, String> {
    linked_roots(s)
        .into_iter()
        .find(|r| library::same_path(&r.path, std::path::Path::new(folder)))
        .ok_or_else(|| "That folder isn't shown in your library.".to_string())
}

fn moves_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join("moves")).map_err(|e| e.to_string())
}

/// Folders a move must never reach into: Hindsight's own, the NAS, and the linked
/// folders (each root being moved skips only the others).
fn move_avoid(s: &Settings) -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from(&s.clips_dir)];
    if !s.nas_dir.is_empty() {
        v.push(PathBuf::from(&s.nas_dir));
    }
    v.extend(s.linked_folders.iter().map(PathBuf::from));
    v
}

fn move_plan(s: &Settings, folders: &[String]) -> Result<consolidate::Plan, String> {
    let roots = folders.iter().map(|f| linked_root_for(s, f)).collect::<Result<Vec<_>, _>>()?;
    if roots.is_empty() {
        return Err("No folders to move.".into());
    }
    Ok(consolidate::plan_many(&roots, std::path::Path::new(&s.clips_dir), &move_avoid(s)))
}

/// What "Move into Hindsight" would do for one or more linked folders (nothing is touched).
#[tauri::command]
async fn plan_move_into_rewind(app: AppHandle, folders: Vec<String>) -> Result<consolidate::Plan, String> {
    let s = settings_of(&app);
    blocking(move || move_plan(&s, &folders)).await
}

// ---------- A move into Hindsight, in the background ----------

/// What the status bar shows about a move running in the background.
#[derive(serde::Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct MoveStatus {
    running: bool,
    /// "Moving" or "Copying"
    verb: String,
    /// The folders it comes from ("Recordings, Clips")
    label: String,
    done: usize,
    total: usize,
    /// Waiting: a game is running, or a clip is being saved or recorded
    paused: bool,
    /// The game it's waiting for (None: a save or a recording)
    paused_for: Option<String>,
    /// "Move anyway" was pressed: it no longer waits for games
    forced: bool,
    stopping: bool,
    /// When it's over: what happened ("Moved 810 clips", "Stopped: 120 moved…")
    finished: Option<String>,
}
static MOVE_STATUS: Mutex<Option<MoveStatus>> = Mutex::new(None);
static MOVE_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// "Move anyway": don't wait for a game (a game left open in the background kept a
/// move waiting with nothing being played).
static MOVE_FORCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Carry on with the background move while a game is open (it still waits for saves).
#[tauri::command]
fn move_anyway(app: AppHandle) {
    MOVE_FORCE.store(true, std::sync::atomic::Ordering::SeqCst);
    move_status_set(&app, |s| s.forced = true);
}

fn move_status_set(app: &AppHandle, f: impl FnOnce(&mut MoveStatus)) {
    let snap = {
        let mut s = MOVE_STATUS.lock().unwrap_or_else(|e| e.into_inner());
        let st = s.get_or_insert_with(MoveStatus::default);
        f(st);
        st.clone()
    };
    let _ = app.emit("move-status", snap);
}

/// Is a move into Hindsight running in the background (the updater waits for it)?
pub(crate) fn move_running() -> bool {
    MOVE_STATUS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.running)
}

#[tauri::command]
fn move_status() -> Option<MoveStatus> {
    MOVE_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Stop the background move after the file it's on.
#[tauri::command]
fn stop_move(app: AppHandle) {
    MOVE_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
    move_status_set(&app, |s| s.stopping = true);
}

/// Run a move plan in the background: progress for the status bar, waiting while
/// a game runs or a clip is saved or recorded (copying hundreds of GB shouldn't
/// cost FPS or slow a save), and Stop.
fn run_in_background(app: &AppHandle, plan: &consolidate::Plan, log: &Path, verb: &str) -> consolidate::Outcome {
    if MOVE_STATUS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.running) {
        let mut out = consolidate::Outcome::default();
        out.failed.push((plan.label.clone(), "another move is still running; try again when it's done".into()));
        return out;
    }
    MOVE_STOP.store(false, std::sync::atomic::Ordering::SeqCst);
    MOVE_FORCE.store(false, std::sync::atomic::Ordering::SeqCst);
    let total = plan.moves.len();
    move_status_set(app, |s| {
        *s = MoveStatus { running: true, verb: verb.into(), label: plan.label.clone(), total, ..Default::default() };
    });
    let (a, h) = (app.clone(), app.clone());
    let out = consolidate::run_held(
        plan,
        log,
        |done, total| move_status_set(&a, |s| {
            s.done = done;
            s.total = total;
        }),
        || {
            if MOVE_STOP.load(std::sync::atomic::Ordering::SeqCst) {
                return consolidate::Hold::Stop;
            }
            let st = h.state::<AppState>();
            let game = if MOVE_FORCE.load(std::sync::atomic::Ordering::SeqCst) { None } else { games::running_game() };
            let busy = game.is_some() || st.engine.is_recording() || engine::saves_in_progress() > 0;
            let (was, was_for) = MOVE_STATUS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| (s.paused, s.paused_for.clone())).unwrap_or_default();
            if busy != was || game != was_for {
                move_status_set(&h, |s| {
                    s.paused = busy;
                    s.paused_for = game.clone();
                });
            }
            if busy { consolidate::Hold::Wait } else { consolidate::Hold::Go }
        },
    );
    let past = if verb == "Copying" { "Copied" } else { "Moved" };
    let summary = if out.stopped > 0 {
        format!("Stopped: {} {} clips, {} left where they were", past.to_lowercase(), out.moved, out.stopped)
    } else if out.failed.is_empty() {
        format!("{past} {} clips into Hindsight", out.moved)
    } else {
        format!("{past} {} clips; {} couldn't be", out.moved, out.failed.len())
    };
    move_status_set(app, |s| {
        s.running = false;
        s.paused = false;
        s.stopping = false;
        s.done = s.total;
        s.finished = Some(summary);
    });
    out
}

#[tauri::command]
async fn move_into_rewind(app: AppHandle, folders: Vec<String>) -> Result<consolidate::Outcome, String> {
    let s = settings_of(&app);
    let dir = moves_dir(&app)?;
    let a = app.clone();
    let out = blocking(move || {
        let plan = move_plan(&s, &folders)?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        // "Medal, NVIDIA" → "Medal+NVIDIA" in the file name (shown again as "Medal, NVIDIA").
        let tag = plan.label.replace(", ", "+").replace(|c: char| !c.is_ascii_alphanumeric() && c != '+', "_");
        let log = dir.join(format!("{stamp}-{tag}.jsonl"));
        Ok(run_in_background(&a, &plan, &log, if plan.copy { "Copying" } else { "Moving" }))
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    nas::wake();
    Ok(out)
}

/// Hindsight's clips folder and the NAS: never offered as an old folder.
fn own_folders(s: &Settings) -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from(&s.clips_dir)];
    if !s.nas_dir.is_empty() {
        v.push(PathBuf::from(&s.nas_dir));
    }
    v
}

/// Recorder folders that "Move into Hindsight" emptied (no clips left in them).
#[tauri::command]
async fn old_folders(app: AppHandle) -> Result<Vec<old_folders::OldFolder>, String> {
    let s = settings_of(&app);
    let logs = moves_dir(&app)?;
    blocking(move || Ok(old_folders::find(&old_folder_candidates(&s), &own_folders(&s), &logs))).await
}

/// Folders that might be emptied recorder folders: linked ones and the recorders' own.
fn old_folder_candidates(s: &Settings) -> Vec<String> {
    let mut v = s.linked_folders.clone();
    v.extend(bench::recorders::clip_folders().into_iter().filter(|f| f.exists).map(|f| f.path));
    v
}

/// Send an emptied recorder folder to the Recycle Bin and stop showing it.
#[tauri::command]
async fn remove_old_folder(app: AppHandle, path: String) -> Result<(), String> {
    let s = settings_of(&app);
    let logs = moves_dir(&app)?;
    let (p, linked, keep) = (path.clone(), old_folder_candidates(&s), own_folders(&s));
    let (nas_dir, server) = (s.nas_dir.clone(), s.nas_server.clone());
    blocking(move || old_folders::remove(&p, &linked, &keep, &logs, (&nas_dir, &server))).await?;
    let mut s = settings_of(&app);
    s.linked_folders.retain(|f| !library::same_path(std::path::Path::new(f), std::path::Path::new(&path)));
    set_settings(app.clone(), s)?;
    let _ = app.emit("clips-changed", ());
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UndoInfo {
    label: String,
    count: usize,
    /// ms since 1970
    when: i64,
}

fn latest_move_log(app: &AppHandle) -> Option<PathBuf> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(moves_dir(app).ok()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    logs.sort();
    logs.pop()
}

/// The most recent move that can still be undone, if any.
#[tauri::command]
fn last_move(app: AppHandle) -> Option<UndoInfo> {
    let log = latest_move_log(&app)?;
    let count = consolidate::read_log(&log).len();
    if count == 0 {
        return None;
    }
    let name = log.file_stem()?.to_string_lossy().into_owned();
    let label = name.splitn(3, '-').nth(2).unwrap_or("folder").replace('_', " ").replace('+', ", ");
    let when = std::fs::metadata(&log)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Some(UndoInfo { label, count, when })
}

#[tauri::command]
async fn undo_last_move(app: AppHandle) -> Result<consolidate::Outcome, String> {
    let log = latest_move_log(&app).ok_or("Nothing to undo.")?;
    let nas_dir = settings_of(&app).nas_dir;
    let out = blocking(move || {
        let out = consolidate::undo(&log);
        nas::refresh_listing(&nas_dir);
        Ok(out)
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    Ok(out)
}

/// Cleanup's Shrink: compress to about 40% of the size, replace the original (it goes to the
/// Recycle Bin), and keep the clip's date so it stays where it was in the library.
/// Cleanup: remove this PC's copy of a clip that's safely (byte-identical) on the NAS.
#[tauri::command]
async fn free_local_copy(app: AppHandle, path: String) -> Result<(), String> {
    let s = settings_of(&app);
    blocking(move || nas::free_local(&s, std::path::Path::new(&path))).await?;
    let _ = app.emit("clips-changed", ());
    Ok(())
}

#[tauri::command]
async fn shrink_clip(app: AppHandle, path: String) -> Result<String, String> {
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    let when = meta.modified().ok();
    let target_mb = ((meta.len() as f64 / 1_048_576.0) * 0.4).round().max(8.0) as u32;
    if (target_mb as u64) * 1_048_576 >= meta.len() {
        return Err("It's already small; shrinking wouldn't save anything.".into());
    }
    let secs = duration_of(&path);
    let out = edit(app.clone(), path, true, secs, move |p| library::compress(p, target_mb, &Default::default(), None)).await?;
    if let Some(t) = when {
        let _ = std::fs::File::options().write(true).open(&out).and_then(|f| f.set_modified(t));
    }
    let _ = app.emit("clips-changed", ());
    Ok(out)
}

// ---------- Clips on other drives (an external HDD, an old Medal folder) ----------

/// Look through every drive for folders with clips. Read only; can take a few seconds.
#[tauri::command]
async fn find_clip_folders(app: AppHandle) -> Result<Vec<drives::FoundFolder>, String> {
    let s = settings_of(&app);
    blocking(move || {
        let mut avoid = vec![PathBuf::from(&s.clips_dir)];
        if !s.nas_dir.is_empty() {
            avoid.push(PathBuf::from(&s.nas_dir));
        }
        let shown: Vec<PathBuf> = s.linked_folders.iter().map(PathBuf::from).collect();
        Ok(drives::find(&drives::drive_roots(), &avoid, &shown))
    })
    .await
}

fn import_plan(s: &Settings, path: &str, copy: bool) -> Result<consolidate::Plan, String> {
    let p = PathBuf::from(path);
    if !p.is_dir() {
        return Err("That folder isn't there anymore (is the drive still connected?).".into());
    }
    let root = library::LinkedRoot { label: drives::label_for(&p), path: p };
    let avoid: Vec<PathBuf> = move_avoid(s).into_iter().filter(|a| !library::same_path(a, &root.path)).collect();
    let plan = consolidate::plan_many(std::slice::from_ref(&root), std::path::Path::new(&s.clips_dir), &avoid);
    Ok(if copy { consolidate::as_copy(plan) } else { plan })
}

/// What importing a folder would do: how many clips, how big, where they land. Nothing is touched.
#[tauri::command]
async fn plan_import(app: AppHandle, path: String, copy: bool) -> Result<consolidate::Plan, String> {
    let s = settings_of(&app);
    blocking(move || import_plan(&s, &path, copy)).await
}

/// Copy (originals stay) or move a folder's clips into Hindsight's game folders. Undo with "Undo last move".
#[tauri::command]
async fn import_folder(app: AppHandle, path: String, copy: bool) -> Result<consolidate::Outcome, String> {
    let s = settings_of(&app);
    let dir = moves_dir(&app)?;
    let a = app.clone();
    let out = blocking(move || {
        let plan = import_plan(&s, &path, copy)?;
        // Keep 10 GB free: new clips are saved on that drive too.
        if copy
            && let Some(free) = ffmpeg::free_bytes(Path::new(&s.clips_dir))
            && free < plan.bytes + 10_000_000_000
        {
            return Err(format!("{} wasn't copied: it needs {:.0} GB and the clips drive has {:.0} GB free.", plan.label, plan.bytes as f64 / 1e9, free as f64 / 1e9));
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let tag = format!("{}{}", plan.label, if copy { "+copied" } else { "" })
            .replace(|c: char| !c.is_ascii_alphanumeric() && c != '+', "_");
        let log = dir.join(format!("{stamp}-{tag}.jsonl"));
        Ok(run_in_background(&a, &plan, &log, if copy { "Copying" } else { "Moving" }))
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    nas::wake();
    Ok(out)
}

// ---------- Game folders under different spellings ----------

/// "Find the game" on one of your own folders: the game finder looks through its clips
/// too, and its suggestions come up in Notifications like the rest.
#[tauri::command]
fn find_game_in_folder(app: AppHandle, folder: String) -> Result<(), String> {
    change_settings(&app, |s| {
        if !s.detect_folders.iter().any(|f| f.eq_ignore_ascii_case(&folder)) {
            s.detect_folders.push(folder.clone());
        }
        s.game_detect = true;
    })?;
    let _ = app.emit("detect-changed", ());
    Ok(())
}

/// Is Windows' ransomware protection stopping (or about to stop) clips saving?
#[tauri::command]
fn cfa_status(app: AppHandle) -> cfa::Status {
    let s = settings_of(&app);
    cfa::status(&s.clips_dir, &s.cfa_allowed)
}

/// Allow Hindsight and ffmpeg through it (Windows asks for an admin OK).
#[tauri::command]
async fn allow_cfa(app: AppHandle) -> Result<cfa::Status, String> {
    blocking(move || {
        let allowed = cfa::allow()?;
        change_settings(&app, |s| s.cfa_allowed = allowed)?;
        let s = settings_of(&app);
        Ok(cfa::status(&s.clips_dir, &s.cfa_allowed))
    })
    .await
}

/// Change saved settings from the backend (same path as the Settings page).
fn change_settings(app: &AppHandle, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut s = st.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    f(&mut s);
    let s = s.sanitized();
    settings::save(&st.settings_path, &s)?;
    *st.settings.lock().unwrap_or_else(|e| e.into_inner()) = s.clone();
    let _ = app.emit("settings-changed", &s);
    Ok(())
}

/// Games saved under more than one folder spelling, on this PC and the NAS.
/// The NAS side comes from the last sync's listing, so this never waits on the network.
#[tauri::command]
async fn similar_game_folders(app: AppHandle) -> Result<Vec<folder_merge::Similar>, String> {
    let s = settings_of(&app);
    blocking(move || {
        let here = folder_merge::folder_counts(std::path::Path::new(&s.clips_dir));
        let mut nas: Vec<(String, usize)> = Vec::new();
        for f in nas::listing(&s.nas_dir) {
            match nas.iter_mut().find(|(n, _)| *n == f.folder) {
                Some((_, k)) => *k += 1,
                None => nas.push((f.folder.clone(), 1)),
            }
        }
        nas.retain(|(n, _)| n != "Other");
        Ok(folder_merge::find_similar(&here, &nas, &s.similar_dismissed))
    })
    .await
}

/// Put every spelling of one game under `target`, here and on the NAS. Undo with "Undo last move".
#[tauri::command]
async fn merge_game_folders(app: AppHandle, key: String, target: String) -> Result<consolidate::Outcome, String> {
    let s = settings_of(&app);
    let target = consolidate::safe_name(&target);
    if folder_merge::folder_key(&target) != key {
        return Err("That name is for a different game.".into());
    }
    let mut roots = vec![PathBuf::from(&s.clips_dir)];
    if !s.nas_dir.is_empty() {
        if nas::state().copying.is_some() {
            return Err("A clip is copying to the NAS right now. Try again once it's done.".into());
        }
        let nas_root = PathBuf::from(&s.nas_dir);
        let reachable = { let p = nas_root.clone(); blocking(move || Ok(p.is_dir())).await? };
        if !reachable {
            return Err("Can't reach the NAS right now. Merge once it's back, so both sides match.".into());
        }
        roots.push(nas_root);
    }
    let dir = moves_dir(&app)?;
    nas::hold(true);
    let (k, t) = (key.clone(), target.clone());
    let (h, nas_dir) = (app.clone(), s.nas_dir.clone());
    let result = blocking(move || {
        let plan = folder_merge::plan(&roots, &k, &t)?;
        if plan.moves.is_empty() {
            return Ok((consolidate::Outcome::default(), Vec::new()));
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let tag = plan.label.replace(", ", "+").replace(|c: char| !c.is_ascii_alphanumeric() && c != '+', "_");
        let log = dir.join(format!("{stamp}-{tag}.jsonl"));
        // How far it is, for the dialog (a few times a second at most).
        let mut last = Instant::now() - Duration::from_secs(1);
        let out = consolidate::run(&plan, &log, |done, total| {
            if last.elapsed() >= Duration::from_millis(150) {
                last = Instant::now();
                let _ = h.emit("merge-progress", (done, total));
            }
        });
        nas::listing_moved(&nas_dir, &consolidate::read_log(&log).into_iter().map(|m| (m.from, m.to)).collect::<Vec<_>>());
        folder_merge::remove_empty(&roots, &k, &t);
        let renamed: Vec<String> = plan.label.split(", ").map(str::to_string).collect();
        Ok((out, renamed))
    })
    .await;
    if let Ok((_, renamed)) = &result {
        for from in renamed {
            nas::folder_renamed(from, &target);
        }
    }
    nas::hold(false);
    let (out, _) = result?;
    change_settings(&app, |s| {
        s.folder_names.insert(key.clone(), target.clone());
        s.similar_dismissed.retain(|d| *d != key);
    })?;
    let _ = app.emit("clips-changed", ());
    Ok(out)
}

/// "Keep separate": stop asking about this game (or, with `ask_again`, ask about all again).
#[tauri::command]
fn keep_folders_separate(app: AppHandle, key: Option<String>) -> Result<(), String> {
    change_settings(&app, |s| match key {
        Some(k) => s.similar_dismissed.push(k),
        None => s.similar_dismissed.clear(),
    })
}

// ---------- Sharing (uploads) ----------

fn data_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join(name)).map_err(|e| e.to_string())
}

/// Settings → Detailed log: everything `log!` prints also goes to logs\hindsight.log.
fn apply_log(app: &AppHandle, s: &Settings) {
    let dir = data_file(app, "logs").ok().filter(|_| s.detailed_log);
    diag::set_log_file(dir.as_deref());
}

/// A message from the interface (an error it showed, a crash) for the detailed log.
#[tauri::command]
fn log_ui(text: String) {
    let text: String = text.chars().take(2000).collect();
    crate::log!("[ui] {text}");
}

/// Open the folder with the detailed log in Explorer.
#[tauri::command]
fn open_log_folder(app: AppHandle) -> Result<(), String> {
    let dir = data_file(&app, "logs")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_folder(&dir)
}

/// Show a folder in the system's file manager: Explorer, Finder, or the Linux desktop's.
fn open_folder(dir: &std::path::Path) -> Result<(), String> {
    let app = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(app).arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Clips being uploaded right now (so one clip isn't sent twice at once).
static UPLOADING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Trims and other saves running now, and whether an update is installing. An update
/// never installs while one runs, and none starts once the update has begun.
static EDITS: Mutex<(usize, bool)> = Mutex::new((0, false));
/// Marks a trim (or other save) as running until it's dropped.
pub(crate) struct Editing;
impl Editing {
    pub(crate) fn start() -> Result<Self, String> {
        let mut e = EDITS.lock().unwrap_or_else(|e| e.into_inner());
        if e.1 {
            return Err("Hindsight is restarting to update. Try again once it's back.".into());
        }
        e.0 += 1;
        Ok(Editing)
    }
}
impl Drop for Editing {
    fn drop(&mut self) {
        let mut e = EDITS.lock().unwrap_or_else(|e| e.into_inner());
        e.0 = e.0.saturating_sub(1);
    }
}
/// The window has a save going (a trim on its way to the backend, or between steps).
static UI_SAVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn edits_running() -> usize {
    EDITS.lock().unwrap_or_else(|e| e.into_inner()).0 + UI_SAVING.load(std::sync::atomic::Ordering::SeqCst) as usize
}
/// The window says whether any of its saves are running: an update waits for them too.
#[tauri::command]
fn hold_updates(on: bool) {
    UI_SAVING.store(on, std::sync::atomic::Ordering::SeqCst);
}
/// The update may install: no trim running, and none may start now. False while one runs.
pub(crate) fn begin_update_install() -> bool {
    let mut e = EDITS.lock().unwrap_or_else(|e| e.into_inner());
    if e.0 > 0 || UI_SAVING.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    e.1 = true;
    true
}
/// The install didn't happen after all: trims may start again.
pub(crate) fn update_install_failed() {
    EDITS.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
}

/// Clips being saved over right now (an edit with "Replace the original", or a heal).
/// An upload of one waits for the new file: read mid-swap it was missing, or a
/// half-read clip went up as a broken link.
static REPLACING: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn path_key(p: &str) -> String {
    p.replace('/', "\\").to_lowercase()
}
/// Marks a clip as being saved over until it's dropped.
pub(crate) struct Replacing(String);
impl Replacing {
    pub(crate) fn start(path: &str) -> Self {
        let k = path_key(path);
        REPLACING.lock().unwrap_or_else(|e| e.into_inner()).push(k.clone());
        Replacing(k)
    }
}
impl Drop for Replacing {
    fn drop(&mut self) {
        let mut v = REPLACING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = v.iter().position(|p| *p == self.0) {
            v.remove(i);
        }
    }
}
fn being_replaced(path: &str) -> bool {
    let k = path_key(path);
    REPLACING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|p| *p == k)
}

/// A clip's size and date, to tell whether it changed.
fn stamp(path: &str) -> Option<(u64, Option<std::time::SystemTime>)> {
    std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok()))
}

/// Wait until a clip can be read whole: not being saved over, there, and the same size
/// and date half a second apart (a NAS can hold a just-swapped file for a few seconds).
fn wait_until_settled(path: &str) -> Result<(u64, Option<std::time::SystemTime>), String> {
    let saving_until = Instant::now() + Duration::from_secs(15 * 60);
    while being_replaced(path) {
        if Instant::now() > saving_until {
            return Err("The clip is still being saved. Try again once it's done.".into());
        }
        thread::sleep(Duration::from_millis(250));
    }
    let until = Instant::now() + Duration::from_secs(20);
    let mut last = None;
    loop {
        let now = stamp(path).filter(|s| s.0 > 0);
        if now.is_some() && now == last {
            return Ok(now.unwrap());
        }
        if Instant::now() > until {
            return match (now, std::fs::metadata(path)) {
                (Some(s), _) => Ok(s),
                (None, Err(e)) => Err(e.to_string()),
                (None, Ok(_)) => Err("The clip is empty: it may still be being written. Try again in a moment.".into()),
            };
        }
        last = now;
        thread::sleep(Duration::from_millis(500));
    }
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct UploadProgress {
    path: String,
    host: String,
    /// "preparing" | "uploading" | "done" | "error"
    stage: &'static str,
    sent: u64,
    total: u64,
    url: Option<String>,
    error: Option<String>,
    /// e.g. "your network blocks files.catbox.moe"
    warning: Option<String>,
    /// Sent to Litterbox because Catbox failed: why, e.g. "Catbox came back empty"
    fell_back: Option<String>,
    /// Only the clip's sound, as an MP3
    sound: bool,
}

/// Prepare, upload, copy the link, remember it. Progress goes out as "upload-progress".
/// `sound`: only its sound, whose link isn't remembered: it's not the clip's (Studio, your Discord status).
fn upload_now(app: &AppHandle, path: &str, host: Option<&str>, sound: bool) -> Result<upload::Upload, String> {
    let s = settings_of(app);
    let host = upload::Host::parse(host.unwrap_or(&s.upload_host)).ok_or("Unknown upload service.")?;
    {
        let mut busy = UPLOADING.lock().unwrap_or_else(|e| e.into_inner());
        if busy.iter().any(|p| p == path) {
            return Err("That clip is already uploading.".into());
        }
        busy.push(path.to_string());
    }
    let name = serde_json::to_value(host).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let emit = |stage, sent, total, url: Option<String>, error: Option<String>, warning: Option<String>| {
        let _ = app.emit("upload-progress", UploadProgress { path: path.to_string(), host: name.clone(), stage, sent, total, url, error, warning, fell_back: None, sound });
    };
    // Set when Catbox failed and the clip went to Litterbox instead.
    let mut fell_back: Option<&'static str> = None;
    let result = (|| -> Result<upload::Upload, String> {
        emit("preparing", 0, 0, None, None, None);
        let work = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("uploads");
        let started = std::time::Instant::now();
        // Saved over while it was being read (a trim with "Replace the original"):
        // start again from the new file rather than send a broken one.
        let mut file = None;
        for _ in 0..2 {
            let before = wait_until_settled(path)?;
            let made = if sound { upload::sound(path, host, &work)? } else { upload::prepare(path, host, &work, settings_of(&app).catbox_shrink)? };
            if stamp(path) == Some(before) {
                file = Some(made);
                break;
            }
            crate::log!("[upload] {path} changed while it was being prepared; starting again");
            if made != std::path::Path::new(path) {
                let _ = std::fs::remove_file(&made);
            }
        }
        let mut file = file.ok_or("The clip kept changing while it was being prepared. Try again in a moment.")?;
        crate::log!(
            "[upload] {} to {}: {} MB → {} MB ({}) in {:.1}s",
            path,
            host.label(),
            fs_len(std::path::Path::new(path)) / 1_000_000,
            fs_len(&file) / 1_000_000,
            if file == std::path::Path::new(path) { "sent as it is" } else if sound { "made an MP3" } else { "made an MP4" },
            started.elapsed().as_secs_f64()
        );
        let secrets_file = data_file(app, "secrets.json")?;
        let folder = std::path::Path::new(path).parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let cfg = upload::Config {
            litterbox_time: s.litterbox_time.clone(),
            discord_webhook: secrets::get(&secrets_file, "discord_webhook"),
            streamable_email: s.streamable_email.clone(),
            streamable_password: secrets::get(&secrets_file, "streamable_password"),
            post_link_to_discord: s.post_link_to_discord,
            message: if folder.is_empty() || folder == "Desktop" { "Clip".into() } else { format!("{folder} clip") },
            // The clip itself decides (the file sent may be a smaller copy with another name).
            spoiler: s.is_spoiler(path),
        };
        let mut bytes = fs_len(&file);
        let report = || -> Box<dyn FnMut(u64, u64) + Send> {
            let (a, p, h) = (app.clone(), path.to_string(), name.clone());
            Box::new(move |sent: u64, total: u64| {
                let _ = a.emit("upload-progress", UploadProgress { path: p.clone(), host: h.clone(), stage: "uploading", sent, total, url: None, error: None, warning: None, fell_back: None, sound });
            })
        };
        // Sent, checked, and to Litterbox instead if Catbox fails and the setting says so.
        let (host, mut sent, why) = upload::send_checked(host, &file, &cfg, &upload::Endpoints::default(), s.catbox_fallback, Duration::from_secs(2), report);
        fell_back = why;
        // (That makes a video. The sound is under 10 MB already.)
        if let Some(small) = sent.as_ref().err().filter(|_| !sound).and_then(|e| upload::smaller_for_discord(e, path, bytes, &work)) {
            if file != std::path::Path::new(path) {
                let _ = std::fs::remove_file(&file);
            }
            file = small?;
            bytes = fs_len(&file);
            sent = upload::send(host, &file, &cfg, &upload::Endpoints::default(), report());
        }
        if file != std::path::Path::new(path) {
            let _ = std::fs::remove_file(&file);
        }
        let url = sent?;
        let _ = upload::copy_to_clipboard(&url);
        let now = chrono::Local::now().timestamp_millis();
        let expires = match host {
            upload::Host::Litterbox => Some(upload::litterbox_expiry(&s.litterbox_time, now)),
            upload::Host::Discord => upload::discord_link_expiry(&url),
            _ => None,
        };
        let u = upload::Upload { host, url, at: now, bytes, expires };
        if !sound {
            upload::remember(&data_file(app, "uploads.json")?, path, u.clone());
        }
        Ok(u)
    })();
    UPLOADING.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p != path);
    match &result {
        Ok(u) => {
            crate::log!("[upload] done: {} ({} MB)", u.url, u.bytes / 1_000_000);
            // Under the host it really went to (Litterbox, after a Catbox failure).
            let host = serde_json::to_value(u.host).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| name.clone());
            let _ = app.emit(
                "upload-progress",
                UploadProgress { path: path.to_string(), host, stage: "done", sent: u.bytes, total: u.bytes, url: Some(u.url.clone()), error: None, warning: upload::link_warning(&u.url), fell_back: fell_back.map(str::to_string), sound },
            );
        }
        Err(e) => {
            crate::log!("[upload] {path} failed: {e}");
            emit("error", 0, 0, None, Some(e.clone()), None)
        }
    }
    result
}

fn fs_len(p: &std::path::Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

#[tauri::command]
async fn upload_clip(app: AppHandle, path: String, host: Option<String>, sound: Option<bool>) -> Result<upload::Upload, String> {
    blocking(move || upload_now(&app, &path, host.as_deref(), sound.unwrap_or(false))).await
}

/// The clip linked on the Discord status in a game, as chosen in Settings (none until then).
fn discord_clip(app: &AppHandle) -> Option<discord_rpc::Clip> {
    let s = settings_of(app);
    if s.discord_clip == "none" {
        return None;
    }
    let all = upload::history(&data_file(app, "uploads.json").ok()?);
    pick_discord_clip(&all, &s, chrono::Utc::now().timestamp_millis())
}

/// Your favorite, or the newest link you shared. Only a link that still works and anyone can
/// open: not Discord's (those are for its own channels, and expire), a spoiler's, or one
/// about to expire. A favorite that's gone links nothing: never another clip in its place.
fn pick_discord_clip(all: &std::collections::BTreeMap<String, Vec<upload::Upload>>, s: &Settings, now: i64) -> Option<discord_rpc::Clip> {
    let soon = now + 3_600_000;
    let favorite = s.discord_clip == "favorite";
    all.iter()
        .filter(|(path, _)| !s.is_spoiler(path))
        .flat_map(|(_, list)| list.iter())
        .filter(|u| u.host != upload::Host::Discord && u.url.starts_with("https://") && u.url.len() <= 512 && u.expires.is_none_or(|e| e > soon))
        .filter(|u| if favorite { u.url == s.discord_clip_url } else { s.discord_clip == "newest" })
        .max_by_key(|u| u.at)
        .map(|u| discord_rpc::Clip { url: u.url.clone(), favorite })
}

#[cfg(test)]
mod discord_clip_tests {
    use super::*;

    #[test]
    fn only_the_clip_you_chose_is_linked() {
        let up = |host, url: &str, at, expires| upload::Upload { host, url: url.into(), at, bytes: 1, expires };
        let now = 1_000_000_000_000;
        let mut all = std::collections::BTreeMap::new();
        all.insert(r"C:\c\ace.mp4".to_string(), vec![up(upload::Host::Catbox, "https://files.catbox.moe/ace.mp4", 1, None)]);
        all.insert(r"C:\c\new.mp4".to_string(), vec![up(upload::Host::Catbox, "https://files.catbox.moe/new.mp4", 5, None)]);
        all.insert(r"C:\c\old.mp4".to_string(), vec![up(upload::Host::Litterbox, "https://litter.catbox.moe/old.mp4", 3, Some(now - 1))]);
        let get = |mode: &str, url: &str, spoilers: &[&str]| {
            let s = Settings { discord_clip: mode.into(), discord_clip_url: url.into(), spoilers: spoilers.iter().map(|x| x.to_string()).collect(), ..Settings::default() };
            pick_discord_clip(&all, &s, now).map(|c| (c.url, c.favorite))
        };
        let ace = "https://files.catbox.moe/ace.mp4";
        assert_eq!(get("none", ace, &[]), None);
        assert_eq!(get("favorite", ace, &[]), Some((ace.into(), true)), "not the newer one");
        assert_eq!(get("newest", ace, &[]), Some(("https://files.catbox.moe/new.mp4".into(), false)));
        // Not picked yet, run out, forgotten, or marked as a spoiler: nothing, never another clip.
        assert_eq!(get("favorite", "", &[]), None);
        assert_eq!(get("favorite", "https://litter.catbox.moe/old.mp4", &[]), None);
        assert_eq!(get("favorite", "https://files.catbox.moe/gone.mp4", &[]), None);
        assert_eq!(get("favorite", ace, &["ace.mp4"]), None);
    }
}

/// Every clip's links (path → uploads, newest last).
#[tauri::command]
fn upload_history(app: AppHandle) -> Result<std::collections::BTreeMap<String, Vec<upload::Upload>>, String> {
    Ok(upload::history(&data_file(&app, "uploads.json")?))
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    upload::copy_to_clipboard(&text)
}

/// Store a secret (empty removes it). The value never comes back to the interface.
/// A Discord webhook is checked with Discord first, and only saved if it works.
#[tauri::command]
async fn set_secret(app: AppHandle, name: String, value: String) -> Result<Option<upload::WebhookInfo>, String> {
    let value = value.trim().to_string();
    blocking(move || {
        let file = data_file(&app, "secrets.json")?;
        let mut info = None;
        if name == "discord_webhook" {
            let mut s = settings_of(&app);
            if value.is_empty() {
                s.discord_webhook_name.clear();
            } else {
                let i = upload::check_webhook(&value)?;
                s.discord_webhook_name = i.name.clone();
                info = Some(i);
            }
            secrets::set(&file, &name, &value)?;
            set_settings(app.clone(), s)?;
        } else {
            secrets::set(&file, &name, &value)?;
        }
        Ok(info)
    })
    .await
}

/// Can this PC reach each upload service, and open its links? Uploads nothing.
#[tauri::command]
async fn check_sharing(app: AppHandle) -> Result<Vec<(upload::Host, Vec<upload::Reach>)>, String> {
    let hook = secrets::get(&data_file(&app, "secrets.json")?, "discord_webhook");
    blocking(move || {
        let mut out: Vec<(upload::Host, Vec<upload::Reach>)> = [upload::Host::Catbox, upload::Host::Litterbox, upload::Host::Discord, upload::Host::Streamable]
            .into_iter()
            .map(|h| (h, upload::needed_hosts(h).iter().map(|n| upload::reach(n)).collect()))
            .collect();
        // A saved webhook that Discord no longer knows (deleted) shows up here too.
        if let Some(h) = hook
            && let Err(e) = upload::check_webhook(&h)
            && let Some((_, r)) = out.iter_mut().find(|(h, _)| *h == upload::Host::Discord)
        {
            r.push(upload::Reach { host: e, state: "webhook" });
        }
        Ok(out)
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SecretsSet {
    discord_webhook: bool,
    streamable_password: bool,
    stream_key: bool,
    henrik_key: bool,
    twitch: bool,
}

#[tauri::command]
fn secrets_set(app: AppHandle) -> Result<SecretsSet, String> {
    let f = data_file(&app, "secrets.json")?;
    Ok(SecretsSet {
        discord_webhook: secrets::is_set(&f, "discord_webhook"),
        streamable_password: secrets::is_set(&f, "streamable_password"),
        stream_key: secrets::is_set(&f, "stream_key"),
        henrik_key: secrets::is_set(&f, "henrik_key"),
        twitch: secrets::is_set(&f, "twitch_tokens"),
    })
}

// ---------- Streamers in your matches ----------

/// The Riot ID, region and HenrikDev key, if Streamers is on and set up.
fn streamer_who(app: &AppHandle) -> Result<streamers::Who, String> {
    let s = settings_of(app);
    if !s.streamers {
        return Err("Match stats are off (Settings → Connections).".into());
    }
    // Optional: Valorant's own logs say which account played (and where); the Riot ID is for
    // clips older than those logs.
    let (name, tag) = streamers::split_riot_id(&s.riot_id).unwrap_or_default();
    let key = secrets::get(&data_file(app, "secrets.json")?, "henrik_key").ok_or("Add your HenrikDev API key in Settings → Connections → Match stats.")?;
    Ok(streamers::Who { name, tag, region: s.riot_region, key })
}

/// The streamers in a clip's match (the clip ran from `start_ms` to `end_ms`). With
/// `network`, what isn't known yet is looked up, unless you're playing.
/// A Siege clip (`siege`) finds its match in Siege's replays on this PC instead, and a
/// League clip (`league`) in the games noted while League ran.
#[tauri::command]
async fn streamers_for_clip(app: AppHandle, start_ms: i64, end_ms: i64, network: bool, siege: Option<bool>, league: Option<bool>) -> Result<Option<streamers::Found>, String> {
    // Lookups wait while you play (they'd cost FPS). Nothing known yet then isn't "no
    // match": say so, and the Studio asks again.
    let waiting = if network { blocking(|| Ok(streamers::waiting_for())).await? } else { None };
    let got = streamers_lookup(app, start_ms, end_ms, network, siege, league).await;
    match (got, waiting) {
        (Ok(None), Some(game)) => Err(streamers::waiting_text(&game)),
        (got, _) => got,
    }
}

async fn streamers_lookup(app: AppHandle, start_ms: i64, end_ms: i64, network: bool, siege: Option<bool>, league: Option<bool>) -> Result<Option<streamers::Found>, String> {
    streamers::set_kick(settings_of(&app).kick_streamers);
    if league == Some(true) {
        if !settings_of(&app).streamers {
            return Err("Match stats are off (Settings → Connections).".into());
        }
        let dir = data_file(&app, "")?;
        let secrets_file = data_file(&app, "secrets.json")?;
        return blocking(move || streamers::league_for_clip(&dir, &secrets_file, start_ms, end_ms, network)).await;
    }
    if siege == Some(true) {
        if !settings_of(&app).streamers {
            return Err("Match stats are off (Settings → Connections).".into());
        }
        let dir = data_file(&app, "")?;
        let secrets_file = data_file(&app, "secrets.json")?;
        return blocking(move || {
            let replays = siege_replay::saved(&siege_replay::replay_dirs());
            if replays.is_empty() {
                return Err("No Siege replays on this PC: turn on Match Replay in Siege (Options → Gameplay).".into());
            }
            streamers::siege_for_clip(&dir, &secrets_file, &replays, start_ms, end_ms, network)
        })
        .await;
    }
    let who = streamer_who(&app)?;
    let dir = data_file(&app, "")?;
    let secrets_file = data_file(&app, "secrets.json")?;
    blocking(move || streamers::for_clip(&dir, &secrets_file, &who, start_ms, end_ms, network)).await
}

/// A Deadlock clip's match, if looking them up is on (see deadlock.rs).
#[tauri::command]
async fn deadlock_for_clip(app: AppHandle, start_ms: i64, end_ms: i64, network: bool) -> Result<Option<streamers::Found>, String> {
    if !settings_of(&app).deadlock_matches {
        return Err("Deadlock matches are off (Settings → Connections).".into());
    }
    let dir = data_file(&app, "")?;
    blocking(move || {
        let waiting = if network { streamers::waiting_for() } else { None };
        match (deadlock::for_clip(&dir, start_ms, end_ms, network), waiting) {
            (Ok(None), Some(game)) => Err(streamers::waiting_text(&game)),
            (got, _) => got,
        }
    })
    .await
}

/// Your Valorant matches for the Stats page. No network.
#[tauri::command]
async fn valorant_stats(app: AppHandle) -> Result<Vec<streamers::Stat>, String> {
    let who = stats_who(&app);
    let dir = data_file(&app, "")?;
    blocking(move || Ok(streamers::stats(&dir, &who))).await
}

fn stats_who(app: &AppHandle) -> streamers::Who {
    let s = settings_of(app);
    let (name, tag) = streamers::split_riot_id(&s.riot_id).unwrap_or_default();
    streamers::Who { name, tag, region: s.riot_region, key: String::new() }
}

/// One match of the Stats page, opened: both teams and the rounds. No network.
#[tauri::command]
async fn match_board(app: AppHandle, game: String, id: String) -> Result<Option<serde_json::Value>, String> {
    let who = stats_who(&app);
    let dir = data_file(&app, "")?;
    blocking(move || Ok(streamers::board(&dir, &who, &game, &id))).await
}

/// Your Siege or League matches for the Stats page. No network.
#[tauri::command]
async fn match_stats(app: AppHandle, game: String) -> Result<Vec<stats::Row>, String> {
    let dir = data_file(&app, "")?;
    blocking(move || Ok(match game.as_str() {
        "siege" => stats::siege(&dir),
        "cs2" => stats::ended(&dir, stats::CS2_FILE),
        "tft" => stats::ended(&dir, stats::TFT_FILE),
        _ => stats::league(&dir),
    }))
    .await
}

/// For clip cards: the streamers known per clip (path, start, end). No network.
#[tauri::command]
async fn streamer_badges(
    app: AppHandle,
    clips: Vec<(String, i64, i64)>,
    siege_clips: Option<Vec<(String, i64, i64)>>,
    league_clips: Option<Vec<(String, i64, i64)>>,
) -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    streamers::set_kick(settings_of(&app).kick_streamers);
    let who = streamer_who(&app).ok();
    let siege_clips = siege_clips.filter(|c| !c.is_empty() && settings_of(&app).streamers).unwrap_or_default();
    let league_clips = league_clips.filter(|c| !c.is_empty() && settings_of(&app).streamers).unwrap_or_default();
    let dir = data_file(&app, "")?;
    blocking(move || {
        let mut out = who.map(|w| streamers::badges(&dir, &w, &clips)).unwrap_or_default();
        if !siege_clips.is_empty() {
            out.extend(streamers::siege_badges(&dir, &siege_replay::saved(&siege_replay::replay_dirs()), &siege_clips));
        }
        if !league_clips.is_empty() {
            out.extend(streamers::league_badges(&dir, &league_clips));
        }
        Ok(out)
    })
    .await
}

/// Check recent clips (start, end) for streamers, for the clip lists' badges.
#[tauri::command]
async fn streamers_refresh(app: AppHandle, clips: Vec<(i64, i64)>, siege_clips: Option<Vec<(i64, i64)>>, league_clips: Option<Vec<(i64, i64)>>) -> Result<(), String> {
    streamers::set_kick(settings_of(&app).kick_streamers);
    let who = streamer_who(&app).ok();
    let siege_clips = siege_clips.filter(|c| !c.is_empty() && settings_of(&app).streamers).unwrap_or_default();
    let league_clips = league_clips.filter(|c| !c.is_empty() && settings_of(&app).streamers).unwrap_or_default();
    let dir = data_file(&app, "")?;
    let secrets_file = data_file(&app, "secrets.json")?;
    blocking(move || {
        let valorant = match who {
            Some(w) => streamers::refresh(&dir, &secrets_file, &w, &clips),
            None => Ok(()),
        };
        let siege = if siege_clips.is_empty() { Ok(()) } else { streamers::siege_refresh(&dir, &secrets_file, &siege_replay::saved(&siege_replay::replay_dirs()), &siege_clips) };
        let league = if league_clips.is_empty() { Ok(()) } else { streamers::league_refresh(&dir, &secrets_file, &league_clips) };
        valorant.and(siege).and(league)
    })
    .await
}

/// The lobby's agent (Valorant) or operator (Siege) icons: name → file, downloaded once
/// and kept here. Nothing is downloaded while you play.
#[tauri::command]
async fn agent_icons(app: AppHandle, game: String, names: Vec<String>) -> Result<std::collections::BTreeMap<String, String>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("agent_icons");
    blocking(move || {
        // A match's every round can bring 40 or so operators: all of them, not just the first 30.
        let names: Vec<String> = names.into_iter().take(120).collect();
        let got = agent_icons::icons(&dir, &game, &names, streamers::waiting_for().is_none());
        Ok(got.into_iter().map(|(k, v)| (k, v.to_string_lossy().into_owned())).collect())
    })
    .await
}

/// Link a player (their key from the panel) to a Twitch channel; "" removes the link.
#[tauri::command]
async fn streamer_link(app: AppHandle, player: String, login: String) -> Result<(), String> {
    let dir = data_file(&app, "")?;
    blocking(move || streamers::link(&dir, &player, &login)).await
}

/// "Not them": a guessed channel isn't shown for that player again.
#[tauri::command]
async fn streamer_dismiss(app: AppHandle, player: String, login: String) -> Result<(), String> {
    let dir = data_file(&app, "")?;
    blocking(move || streamers::dismiss(&dir, &player, &login)).await
}

/// The players you linked, for Settings → Streamers.
#[tauri::command]
async fn streamer_links(app: AppHandle) -> Result<std::collections::BTreeMap<String, String>, String> {
    let dir = data_file(&app, "")?;
    blocking(move || Ok(streamers::load_links(&dir).links)).await
}

/// Settings → Streamers: where Siege's replays are and how many matches are saved there.
#[derive(serde::Serialize)]
struct SiegeReplays {
    folder: Option<String>,
    matches: usize,
}

/// Settings → Streamers: how many League games were noted while League ran.
#[tauri::command]
async fn league_games(app: AppHandle) -> Result<usize, String> {
    let dir = data_file(&app, "")?;
    blocking(move || Ok(league_live::saved(&dir).len())).await
}

#[tauri::command]
async fn siege_replays() -> Result<SiegeReplays, String> {
    blocking(|| {
        let dirs = siege_replay::replay_dirs();
        Ok(SiegeReplays { folder: dirs.first().map(|d| d.to_string_lossy().into_owned()), matches: siege_replay::saved(&dirs).len() })
    })
    .await
}

/// What the window shows, for your Discord status: the Studio (true), another page
/// (false), or nothing (None: hidden or minimized).
#[tauri::command]
fn discord_window(studio: Option<bool>) {
    discord_rpc::window(studio);
}

/// Whether this build can show a Discord status (it has Hindsight's Discord app).
#[tauri::command]
fn discord_presence_available() -> bool {
    !discord_rpc::DISCORD_APP_ID.is_empty()
}

#[tauri::command]
async fn twitch_sign_in() -> Result<streamers::SignIn, String> {
    blocking(streamers::sign_in_start).await
}

/// "pending" until the code is entered on twitch.tv, then "done".
#[tauri::command]
async fn twitch_sign_in_poll(app: AppHandle) -> Result<String, String> {
    let f = data_file(&app, "secrets.json")?;
    blocking(move || streamers::sign_in_poll(&f).map(String::from)).await
}

// ---------- Medal ----------

/// medal.tv's cookies from Hindsight's own web profile, which its Medal sign-in
/// window shares. Read off the main thread: on Windows reading cookies on it deadlocks.
fn medal_cookies(app: &AppHandle) -> Result<Vec<(String, String)>, String> {
    let w = app.get_webview_window("main").ok_or("Hindsight's window isn't ready yet")?;
    let url = medal::SITE.parse::<tauri::Url>().map_err(|e| e.to_string())?;
    let cookies = w.cookies_for_url(url).map_err(|e| e.to_string())?;
    Ok(cookies.into_iter().map(|c| (c.name().to_string(), c.value().to_string())).collect())
}

/// Opens Medal's own sign-in page in a Hindsight window. It has no access to
/// Hindsight (it isn't in any capability); only its cookies are read afterwards.
#[tauri::command]
async fn medal_sign_in(app: AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("medal") {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let url = medal::SIGN_IN_URL.parse::<tauri::Url>().map_err(|e| e.to_string())?;
    let mut b = tauri::WebviewWindowBuilder::new(&app, "medal", tauri::WebviewUrl::External(url))
        .title("Sign in to Medal")
        .inner_size(520.0, 780.0)
        .center()
        .on_navigation(|u| u.scheme() == "https");
    // The same flags as the main window, or WebView2 won't open it (see BROWSER_ARGS).
    if let Some(Some(args)) = BROWSER_ARGS.get() {
        b = b.additional_browser_args(args);
    }
    b.build().map_err(|e| e.to_string())?;
    Ok(())
}

/// The Medal account Hindsight is signed in to, if any. Closes the sign-in window
/// once you're in.
#[tauri::command]
async fn medal_account(app: AppHandle) -> Result<Option<medal::Account>, String> {
    let a = app.clone();
    let got = blocking(move || {
        let (cookie, user) = medal::session(&medal_cookies(&a)?);
        match user {
            None => Ok(None),
            Some(u) => medal::account(&cookie, &u).map(Some),
        }
    })
    .await?;
    if got.is_some() {
        if let Some(w) = app.get_webview_window("medal") {
            let _ = w.close();
        }
    }
    Ok(got)
}

/// Signs Hindsight out of Medal: removes medal.tv's cookies from its web profile.
#[tauri::command]
async fn medal_sign_out(app: AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("medal") {
        let _ = w.close();
    }
    let a = app.clone();
    blocking(move || {
        let w = a.get_webview_window("main").ok_or("Hindsight's window isn't ready yet")?;
        let url = medal::SITE.parse::<tauri::Url>().map_err(|e| e.to_string())?;
        for c in w.cookies_for_url(url).map_err(|e| e.to_string())? {
            w.delete_cookie(c).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
}

/// Your clips on Medal, newest first, each marked if it's already been imported.
#[tauri::command]
async fn medal_clips(app: AppHandle) -> Result<Vec<medal::Clip>, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let a = app.clone();
    blocking(move || {
        let (cookie, user) = medal::session(&medal_cookies(&a)?);
        let user = user.ok_or("Sign in to Medal first.")?;
        let mut clips = medal::list(&cookie, &user)?;
        medal::mark_have(&mut clips, &data);
        Ok(clips)
    })
    .await
}

/// Imports these of your Medal clips into the clips folder, one at a time, in the
/// background. Progress comes as "medal-import" events.
#[tauri::command]
async fn medal_import(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    if medal::running() {
        return Err("An import from Medal is already running.".into());
    }
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let s = settings_of(&app);
    let a = app.clone();
    let (cookie, user) = blocking(move || Ok(medal::session(&medal_cookies(&a)?))).await?;
    let user = user.ok_or("Sign in to Medal first.")?;
    std::thread::spawn(move || {
        let relist = || medal::list(&cookie, &user);
        let all = match relist() {
            Ok(all) => all,
            Err(e) => {
                let _ = app.emit("medal-import", medal::Progress { failed: vec![(String::new(), e)], finished: true, ..Default::default() });
                return;
            }
        };
        // Only ids that are really yours on Medal, in the order you see them.
        let clips: Vec<medal::Clip> = all.into_iter().filter(|c| ids.contains(&c.id)).collect();
        let pc = nas::pc_suffix().trim_start_matches(" - ").to_string();
        let job = medal::Job {
            clips,
            clips_dir: PathBuf::from(&s.clips_dir),
            folder_names: s.folder_names.clone(),
            template: s.file_name_template.clone(),
            pc,
            data,
            relist: &relist,
        };
        let out = medal::import(
            job,
            |p| {
                let _ = app.emit("medal-import", p.clone());
            },
            |file, title| {
                // Medal's title becomes the clip's title in Hindsight; the file keeps its name.
                if let Some(t) = title {
                    let mut s = settings_of(&app);
                    s.clip_titles.insert(settings::spoiler_key(&file.to_string_lossy()), t);
                    let _ = set_settings(app.clone(), s);
                }
                let _ = app.emit("clips-changed", ());
            },
        );
        crate::log!("[medal] imported {} of {} clips, {} failed{}", out.imported, out.total, out.failed.len(), if out.stopped { ", stopped" } else { "" });
    });
    Ok(())
}

#[tauri::command]
fn medal_stop() {
    medal::stop();
}

/// The clips an import cut short (Hindsight closed or crashed) still had to do.
#[tauri::command]
fn medal_pending(app: AppHandle) -> Result<Vec<String>, String> {
    Ok(medal::pending(&app.path().app_data_dir().map_err(|e| e.to_string())?))
}

/// Forgets an import that was cut short, and the half-downloaded clip it left.
#[tauri::command]
fn medal_clear_pending(app: AppHandle) -> Result<(), String> {
    medal::clear_pending(&app.path().app_data_dir().map_err(|e| e.to_string())?);
    Ok(())
}

// ---------- Clip health ----------

/// Health results for these clips (only ones already checked and unchanged).
/// Off the main thread: it reads every checked clip's size and date (over the network
/// for NAS clips), and on the main thread that held up every other request, so the
/// library's cards waited for their thumbnails and details.
#[tauri::command]
async fn clip_health(app: AppHandle, paths: Vec<String>) -> Result<std::collections::BTreeMap<String, health::Health>, String> {
    let file = data_file(&app, "health.json")?;
    blocking(move || Ok(health::results(&file, &paths))).await
}

#[tauri::command]
fn health_progress() -> health::Progress {
    health::progress()
}

/// How far the trim check and the one for the same clip by its pictures got (done, to do).
static TRIMS_AT: Mutex<Option<(usize, usize)>> = Mutex::new(None);
static ALIKE_AT: Mutex<Option<(usize, usize)>> = Mutex::new(None);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ChecksState {
    /// Nobody is using the PC: whole clips may be read
    away: bool,
    /// A game or a recording is running: nothing is read
    paused: bool,
    /// You asked for these, and they're not done yet
    health: bool,
    trims: bool,
    alike: bool,
    trims_at: Option<(usize, usize)>,
    alike_at: Option<(usize, usize)>,
    health_at: health::Progress,
}

fn checks_paused(app: &AppHandle) -> bool {
    games::game_running() || app.state::<AppState>().engine.is_recording() || engine::saves_in_progress() > 0 || bench::run::is_running()
}

#[tauri::command]
async fn checks_state(app: AppHandle) -> Result<ChecksState, String> {
    blocking(move || {
        Ok(ChecksState {
            away: background::away(),
            paused: checks_paused(&app),
            health: background::wanted(background::HEALTH),
            trims: background::wanted(background::TRIMS),
            alike: background::wanted(background::ALIKE),
            trims_at: *TRIMS_AT.lock().unwrap_or_else(|e| e.into_inner()),
            alike_at: *ALIKE_AT.lock().unwrap_or_else(|e| e.into_inner()),
            health_at: health::progress(),
        })
    })
    .await
}

/// Check every clip now instead of when the PC isn't used: for damage, for trims, and for
/// the same clip under another name. The app asks for the last two itself (match_trims
/// and find_duplicates).
#[tauri::command]
fn start_checks() {
    background::start_checks(background::HEALTH | background::TRIMS | background::ALIKE);
}

#[tauri::command]
fn stop_checks() {
    background::stop_checks();
}

/// Save the longest undamaged part of a damaged clip as "<name> (rescued)", copied untouched.
#[tauri::command]
async fn rescue_clip(app: AppHandle, path: String) -> Result<String, String> {
    let cache = data_file(&app, "health.json")?;
    let out = blocking(move || {
        let h = health::results(&cache, std::slice::from_ref(&path)).remove(&path).ok_or("Check the clip first.")?;
        let (a, b) = h.best.ok_or("There's no undamaged part long enough to keep.")?;
        health::rescue(&path, a, b)
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    Ok(out)
}

/// Try to recover a damaged clip at full length into "<name> (repaired)"; the original stays.
#[tauri::command]
async fn repair_clip(app: AppHandle, path: String) -> Result<String, String> {
    let report = progress_to(&app, &path, duration_of(&path));
    let out = blocking(move || ffmpeg::with_progress(report, || health::repair(&path))).await?;
    let _ = app.emit("clips-changed", ());
    Ok(out)
}

/// Replace a damaged clip with its longest good part (original to the Recycle Bin).
#[tauri::command]
async fn heal_clip(app: AppHandle, path: String) -> Result<String, String> {
    let _editing = Editing::start()?;
    let cache = data_file(&app, "health.json")?;
    let app2 = app.clone();
    let report = progress_to(&app, &path, duration_of(&path));
    let out = blocking(move || {
        let h = health::results(&cache, std::slice::from_ref(&path)).remove(&path).ok_or("Check the clip first.")?;
        let best = h.best.ok_or("There's no undamaged part long enough to keep.")?;
        let tail = tail_of(&app2, &path, &[best]);
        let healed = ffmpeg::with_progress(report, || health::heal(&path, best))?;
        remember_end(&app2, &healed, tail);
        nas::edited(&settings_of(&app2), std::path::Path::new(&path), std::path::Path::new(&healed));
        // The healed file gets checked again in the background like any new clip.
        health::forget(&cache, &path);
        Ok(healed)
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    Ok(out)
}

/// Medal / OBS / NVIDIA clip folders found on this PC.
#[tauri::command]
async fn recorder_clip_folders() -> Result<Vec<bench::recorders::ClipFolder>, String> {
    blocking(|| Ok(bench::recorders::clip_folders())).await
}

/// Lengths already known for these clips ((path, size, modified) each), 0 where not:
/// one quick call, nothing read from the files.
#[tauri::command]
fn known_lengths(clips: Vec<(String, u64, i64)>) -> Vec<f64> {
    prepare::known_lengths(&clips)
}

#[tauri::command]
async fn probe_file(path: String) -> Result<library::Probe, String> {
    blocking(move || prepare::probe(&path)).await
}

#[tauri::command]
async fn thumbnail(app: AppHandle, path: String) -> Result<String, String> {
    let dir = app.state::<AppState>().thumbs_dir.clone();
    blocking(move || library::thumbnail(&path, &dir)).await
}

/// A sharper (960 px) thumbnail, for a card too big for the usual one.
#[tauri::command]
async fn thumbnail_sharp(app: AppHandle, path: String) -> Result<String, String> {
    let dir = app.state::<AppState>().thumbs_dir.clone();
    blocking(move || library::thumbnail_sharp(&path, &dir)).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewAudio {
    first_title: String,
    extra: Vec<library::PreviewTrack>,
    /// A track that's the others already mixed (Medal's "All Audio"): heard twice if played with them.
    mix: Option<usize>,
}

/// Audio tracks Studio has to play next to the video (the video plays track 1 itself).
#[tauri::command]
async fn preview_audio(app: AppHandle, path: String) -> Result<PreviewAudio, String> {
    let cache = app.state::<AppState>().thumbs_dir.with_file_name("preview");
    blocking(move || {
        let mix = library::mix_copy(&library::track_titles(&path));
        Ok(PreviewAudio { first_title: library::first_track_title(&path), extra: library::preview_tracks(&path, &cache)?, mix })
    })
    .await
}

/// A track without its background noise, to hear and see in Studio before saving.
#[derive(serde::Serialize)]
struct CleanTrack {
    path: String,
    wave: audio_edit::Waveform,
}

#[tauri::command]
async fn clean_track(app: AppHandle, path: String, track: u32) -> Result<CleanTrack, String> {
    let cache = app.state::<AppState>().thumbs_dir.with_file_name("preview");
    blocking(move || {
        let file = library::clean_track(&path, track, &cache)?.to_string_lossy().into_owned();
        Ok(CleanTrack { wave: audio_edit::decode(&file, 0)?, path: file })
    })
    .await
}

#[tauri::command]
async fn remux_mp4(app: AppHandle, path: String, replace: bool) -> Result<String, String> {
    let secs = duration_of(&path);
    edit(app, path, replace, secs, library::remux_mp4).await
}

/// Report an ffmpeg job's progress on `path` to the page, as "edit-progress"
/// { path, pct } (Studio, Cleanup and the repair review show it). `total`: seconds of output.
fn progress_to(app: &AppHandle, path: &str, total: Option<f64>) -> impl Fn(f64) + 'static {
    let (a, which, total) = (app.clone(), path.to_string(), total.filter(|t| *t > 0.0));
    move |secs| {
        if let Some(t) = total {
            // ffmpeg's part is 0-90: the rest is putting the file in place (checking it,
            // swapping it in, the NAS), which the page counts on through to 99 by itself.
            let pct = (secs / t * 90.0).clamp(0.0, 90.0).round() as u32;
            let _ = a.emit("edit-progress", serde_json::json!({ "path": which, "pct": pct }));
        }
    }
}

/// The copy Studio plays for smooth scrubbing (scrub.rs), or None when the clip
/// scrubs fine as it is. Made on first use, with "scrub-progress" { path, pct }.
/// `picture`: the player showed no picture for the clip (a codec it can't decode).
#[tauri::command]
async fn smooth_copy(app: AppHandle, path: String, picture: Option<bool>) -> Result<Option<String>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("scrub");
    let total = library::probe(&path).ok().map(|p| p.duration).filter(|d| *d > 0.0);
    let (a, which) = (app.clone(), path.clone());
    let report = move |secs: f64| {
        if let Some(t) = total {
            let pct = (secs / t * 100.0).clamp(0.0, 99.0).round() as u32;
            let _ = a.emit("scrub-progress", serde_json::json!({ "path": which, "pct": pct }));
        }
    };
    blocking(move || scrub::smooth_copy(&dir, &path, picture.unwrap_or(false), report).map(|o| o.map(|p| p.to_string_lossy().into_owned()))).await
}

/// A clip's frames for Studio's timeline (scrub.rs). Not while you play: it then shows
/// the video itself, as it does until these are ready.
#[tauri::command]
async fn timeline_frames(app: AppHandle, path: String) -> Result<Option<scrub::Frames>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("frames");
    blocking(move || if games::playing_now() { Ok(None) } else { scrub::frames(&dir, &path) }).await
}

/// Run an edit; if `replace`, swap the checked result in for the original.
async fn edit(
    app: AppHandle,
    path: String,
    replace: bool,
    expected_secs: Option<f64>,
    f: impl FnOnce(&str) -> Result<String, String> + Send + 'static,
) -> Result<String, String> {
    // An update waits for this to finish.
    let _editing = Editing::start()?;
    let original = path.clone();
    // An upload of this clip waits until the edit is in place.
    let _replacing = replace.then(|| Replacing::start(&original));
    // A network folder has no Recycle Bin. A clip in your NAS folder is replaced by
    // setting the original aside there (kept 30 days); other network folders can't be.
    let (nas_dir, nas_server) = { let s = settings_of(&app); (s.nas_dir, s.nas_server) };
    let on_nas = nas::rel_on_nas(&nas_dir, &path).is_some();
    if replace && health::on_network(&path) && !on_nas {
        return Err("This clip is on a network folder, which has no Recycle Bin, so it can't be replaced. Turn off \"Replace the original\" to save your edit as a new file.".into());
    }
    // Edits keep the clip's date: a trim stays where the clip was, not under today.
    let dates = library::dates_of(std::path::Path::new(&original));
    // Progress for Studio: seconds written so far, out of the edit's length.
    let whole_secs = duration_of(&path);
    let report = progress_to(&app, &original, expected_secs.or(whole_secs));
    // Only an edit that cut something takes the clip off To trim: a shrink, a convert,
    // or a change to the sound alone leaves it as long as the save it was.
    let cut = cut_something(expected_secs, whole_secs);
    let timed = if cut { None } else { clip_ends(&app).remove(&end_key(&path)) };
    let unknown = !cut && timed.is_none() && is_edited(&app, &path);
    let out = blocking(move || ffmpeg::with_progress(report, || f(&path))).await?;
    if !replace {
        if is_mp3(&out) {
            nas::audio_saved(&settings_of(&app).nas_dir, &out);
        }
        if let Some(d) = dates {
            keep_dates(&out, d).await;
        }
        if cut {
            remember_edited(&app, &out);
        } else if let Some(e) = timed {
            // As long as the clip it's made from: the same time.
            change_ends(&app, |ends| {
                ends.insert(end_key(&out), e);
            });
        } else if unknown {
            remember_end(&app, &out, None);
        }
        // A copy of a spoiler is one too.
        let mut s = settings_of(&app);
        if s.is_spoiler(&original) && !s.is_spoiler(&out) {
            s.spoilers.push(settings::spoiler_key(&out));
            let _ = set_settings(app.clone(), s);
        }
        return Ok(out);
    }
    // The edit gets the clip's dates before it goes in place, so even if that fails
    // (left as "… (trim)"), it stays where the clip was in the library, not under today.
    if let Some(d) = dates {
        library::set_dates(std::path::Path::new(&out), d);
    }
    let o = original.clone();
    let swap_started = Instant::now();
    let final_path = if on_nas {
        blocking(move || nas::replace_on_nas(&nas_dir, &nas_server, &o, &out, expected_secs)).await?
    } else {
        blocking(move || library::replace_original(&o, &out, expected_secs)).await?
    };
    if let Some(d) = dates {
        keep_dates(&final_path, d).await;
    }
    crate::log!("[rewind] edit put in place in {:.1} s{}", swap_started.elapsed().as_secs_f64(), if on_nas { " (NAS)" } else { "" });
    // Keep the NAS copy in step with the edit.
    nas::edited(&settings_of(&app), std::path::Path::new(&original), std::path::Path::new(&final_path));
    if cut {
        remember_edited(&app, &final_path);
    }
    // An MKV that's now an MP4 keeps its tags, title, collections and the rest.
    if final_path != original {
        follow_rename(&app, &[(original, final_path.clone())]);
    }
    Ok(final_path)
}

/// Give a saved edit its clip's dates, waiting up to 20 s if the NAS app is reading it.
async fn keep_dates(path: &str, d: (std::time::SystemTime, Option<std::time::SystemTime>)) {
    let p = PathBuf::from(path);
    let _ = blocking(move || Ok(library::set_dates_patiently(&p, d, Duration::from_secs(20)))).await;
}

fn duration_of(path: &str) -> Option<f64> {
    library::probe(path).ok().map(|p| p.duration).filter(|d| *d > 0.0)
}

#[tauri::command]
async fn trim_clip(
    app: AppHandle,
    path: String,
    start: f64,
    end: f64,
    exact: bool,
    replace: bool,
    audio: Option<audio_edit::AudioEdit>,
    crop: Option<library::Crop>,
) -> Result<String, String> {
    let audio = audio.unwrap_or_default();
    // An MP3: its sound only, saved as an MP3.
    if is_mp3(&path) {
        return edit(app, path, replace, Some(end - start), move |p| library::edit_mp3(p, &[(start, end)], &audio, " (trim)")).await;
    }
    let tail = tail_of(&app, &path, &[(start, end)]);
    let saved_by = app.clone();
    // Muted stretches or volume changes are in the separate tracks; the All audio
    // track other players use is rebuilt from them so it has the change too.
    let changed = !audio.is_empty();
    let from = path.clone();
    let remix = move |out: String| -> Result<String, String> {
        if changed {
            library::refresh_mix_track(&out)?;
        }
        library::keep_notes(&from, &out, &[(start, end)], false);
        Ok(out)
    };
    let out = match crop.filter(|c| !c.is_whole()) {
        Some(c) => edit(app, path, replace, Some(end - start), move |p| library::trim_cropped(p, start, end, &audio, Some(c), &[]).and_then(remix)).await,
        None => edit(app, path, replace, Some(end - start), move |p| library::trim(p, start, end, exact, &audio).and_then(remix)).await,
    }?;
    remember_end(&saved_by, &out, tail);
    Ok(out)
}

/// How a saved edit's end relates to when its clip was saved: an edit keeps the clip's date,
/// so without this a match's kills would show in the wrong place.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct ClipEnd {
    /// Seconds cut off the end in all (None: cut inside too, so no one time fits)
    cut: Option<f64>,
    /// The edit's length: another file by that name (an undone trim) has nothing cut off
    len: f64,
    /// When the last picture of the clip as saved was recorded (Unix ms). Its name only has
    /// whole seconds, and the save goes on a moment after the hotkey.
    #[serde(default)]
    end_ms: Option<i64>,
    /// Cut inside, or combined: when each part of it was recorded, in the order they play.
    #[serde(default)]
    parts: Vec<Part>,
}

/// A stretch of a clip: when it began (Unix ms) and its seconds.
type Part = (i64, f64);

/// An edit's `ClipEnd`, before its length is known.
struct Tail {
    cut: Option<f64>,
    end_ms: Option<i64>,
    parts: Vec<Part>,
}

/// One change to clip-ends.json at a time.
static ENDS: Mutex<()> = Mutex::new(());

fn change_ends(app: &AppHandle, change: impl FnOnce(&mut std::collections::HashMap<String, ClipEnd>)) {
    let _one = ENDS.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(file) = data_file(app, "clip-ends.json") else { return };
    let mut ends = clip_ends(app);
    change(&mut ends);
    let _ = std::fs::write(&file, serde_json::to_string(&ends).unwrap_or_default());
}

/// A clip just saved: when it ended.
fn note_end(app: &AppHandle, clip: &Path, end_ms: Option<i64>) {
    if end_ms.is_some() {
        change_ends(app, |ends| {
            ends.insert(end_key(&clip.to_string_lossy()), ClipEnd { cut: Some(0.0), len: 0.0, end_ms, parts: Vec::new() });
        });
    }
}

/// How long a save waits for the last sound, which the clip runs on for: measured on 21 clips.
const SAVE_WAIT_MS: i64 = 370;

/// When a clip saved before its end was noted ended, by the detailed log (if it's kept): the
/// save began this long before its "took" line.
fn end_in_log(log: &str, stem: &str) -> Option<i64> {
    let mut lines = log.lines();
    let named = format!("{}.mkv\"", stem.to_lowercase());
    lines.rfind(|l| l.contains("clip saved: \"") && l.to_lowercase().contains(&named))?;
    // From the last such line on (rfind left only what's before it).
    let after = &log[lines.map(|l| l.len() + 1).sum::<usize>().min(log.len())..];
    let l = after.lines().take(4).find(|l| l.contains("saving the last "))?;
    let took: f64 = l.rsplit_once(" took ")?.1.strip_suffix(" s")?.parse().ok()?;
    let at = chrono::NaiveDateTime::parse_from_str(l.get(..23)?, "%Y-%m-%d %H:%M:%S%.3f").ok()?.and_local_timezone(chrono::Local).earliest()?;
    Some(at.timestamp_millis() - (took * 1000.0) as i64 + SAVE_WAIT_MS)
}

/// When the clip as saved ended: noted then, or by the log.
fn ended(app: &AppHandle, path: &str) -> Option<i64> {
    let key = end_key(path);
    clip_ends(app).get(&key).and_then(|e| e.end_ms).or_else(|| {
        let log = data_file(app, "logs").ok()?.join("hindsight.log");
        [log.clone(), log.with_file_name("hindsight.old.log")].iter().find_map(|f| end_in_log(&String::from_utf8_lossy(&std::fs::read(f).ok()?).replace("\r\n", "\n"), &key))
    })
}

/// By file name without its extension (it stays the same when a clip is moved or copied to the NAS).
fn clip_ends(app: &AppHandle) -> std::collections::HashMap<String, ClipEnd> {
    data_file(app, "clip-ends.json").ok().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn end_key(path: &str) -> String {
    Path::new(path).file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// `edited`: it was cut in the app at some time. None: where isn't known, so neither are its times.
fn end_in(ends: &std::collections::HashMap<String, ClipEnd>, edited: bool, path: &str, len: f64) -> Option<f64> {
    match ends.get(&end_key(path)).filter(|e| e.len > 0.0) {
        Some(e) if (e.len - len).abs() < 0.5 => e.cut,
        // Longer than the edit: the original, put back. Shorter: cut again since.
        Some(e) => (len > e.len).then_some(0.0),
        None => (!edited).then_some(0.0),
    }
}

fn parts_in(ends: &std::collections::HashMap<String, ClipEnd>, path: &str, len: f64) -> Vec<Part> {
    ends.get(&end_key(path)).filter(|e| (e.len - len).abs() < 0.5).map(|e| e.parts.clone()).unwrap_or_default()
}

fn is_edited(app: &AppHandle, path: &str) -> bool {
    let key = end_key(path);
    edited_clips(app.clone()).iter().any(|p| end_key(p) == key)
}

/// About when a clip ended, as `savedAt` in clipTime.ts: by its name, else the file's date.
fn saved_at(path: &str) -> Option<i64> {
    let file = chrono::DateTime::<chrono::Utc>::from(library::dates_of(Path::new(path))?.0).timestamp_millis();
    let stem = Path::new(path).file_stem()?.to_string_lossy().into_owned();
    let words: Vec<&str> = stem.split_whitespace().collect();
    let named = words.windows(3).find_map(|w| chrono::NaiveDateTime::parse_from_str(&w.join(" "), "%m-%d-%Y %I-%M-%S %p").ok());
    let at = named.and_then(|t| t.and_local_timezone(chrono::Local).earliest()).map(|t| t.timestamp_millis());
    Some(at.filter(|at| (0..30_000).contains(&(file - at))).map_or(file, |at| at + 870))
}

/// When each part of a clip was recorded. None: not known.
fn parts_of(app: &AppHandle, path: &str) -> Option<Vec<Part>> {
    let (len, ends) = (duration_of(path)?, clip_ends(app));
    let parts = parts_in(&ends, path, len);
    if !parts.is_empty() {
        return Some(parts);
    }
    let cut = end_in(&ends, is_edited(app, path), path, len)?;
    let end = ended(app, path).or_else(|| saved_at(path))? - (cut * 1000.0) as i64;
    Some(vec![(end - (len * 1000.0) as i64, len)])
}

/// `parts` of a clip once only `pieces` of it (seconds of the clip) are kept, in that order.
fn cut_parts(parts: &[Part], pieces: &[(f64, f64)]) -> Vec<Part> {
    let mut out = Vec::new();
    for &(a, b) in pieces {
        let mut at = 0.0;
        for &(began, len) in parts {
            let (from, to) = ((a - at).max(0.0), (b - at).min(len));
            if to - from > 0.001 {
                out.push((began + (from * 1000.0).round() as i64, to - from));
            }
            at += len;
        }
    }
    out
}

/// The times of an edit that keeps `pieces` of a clip.
fn tail_of(app: &AppHandle, path: &str, pieces: &[(f64, f64)]) -> Option<Tail> {
    let (len, ends) = (duration_of(path)?, clip_ends(app));
    let end_ms = ended(app, path);
    if let [(_, end)] = pieces
        && parts_in(&ends, path, len).is_empty()
    {
        let cut = end_in(&ends, is_edited(app, path), path, len)? + (len - end).max(0.0);
        return Some(Tail { cut: Some(cut), end_ms, parts: Vec::new() });
    }
    Some(Tail { cut: None, end_ms, parts: cut_parts(&parts_of(app, path)?, pieces) })
}

fn remember_end(app: &AppHandle, out: &str, tail: Option<Tail>) {
    let Some(len) = duration_of(out) else { return };
    change_ends(app, |ends| {
        let Tail { cut, end_ms, parts } = tail.unwrap_or(Tail { cut: None, end_ms: None, parts: Vec::new() });
        ends.insert(end_key(out), ClipEnd { cut, len, end_ms, parts });
    });
}

/// Seconds cut off a clip's end by trims (0: none; null: no one time fits it, or it's unknown),
/// when it ended before them (Unix ms; null: not known exactly), and when each of its parts was
/// recorded, if it was cut inside or combined.
#[tauri::command]
async fn clip_end(app: AppHandle, path: String) -> Result<(Option<f64>, Option<i64>, Vec<Part>), String> {
    blocking(move || {
        let (len, ends) = (duration_of(&path), clip_ends(&app));
        let cut = len.and_then(|len| end_in(&ends, is_edited(&app, &path), &path, len));
        Ok((cut, ended(&app, &path), len.map(|len| parts_in(&ends, &path, len)).unwrap_or_default()))
    })
    .await
}

fn is_mp3(path: &str) -> bool {
    library::ext_of(std::path::Path::new(path)) == "mp3"
}

/// Cut parts out of a clip: `pieces` are the parts kept (seconds of the original).
/// `join`: one clip of them all (it can replace the original, like a trim); else
/// each piece is saved as a clip of its own ("… (part 1)"), next to the original.
/// `hides`: parts covered with a plain screen. Returns the clip(s) made.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn cut_clip(
    app: AppHandle,
    path: String,
    pieces: Vec<(f64, f64)>,
    join: bool,
    replace: bool,
    audio: Option<audio_edit::AudioEdit>,
    crop: Option<library::Crop>,
    ramp: Option<String>,
    fast: Option<Vec<f64>>,
    quiet: Option<Vec<bool>>,
    hides: Option<Vec<library::Hide>>,
) -> Result<Vec<String>, String> {
    let hides = hides.unwrap_or_default();
    let audio = library::silence_hidden(&path, audio.unwrap_or_default(), &hides)?;
    let total: f64 = pieces.iter().map(|(a, b)| (b - a).max(0.0)).sum();
    // An MP3: the pieces joined (no speed changes: there's no picture to speed through),
    // or each saved on its own.
    if is_mp3(&path) {
        if join {
            let out = edit(app, path, replace, Some(total), move |p| library::edit_mp3(p, &pieces, &audio, " (cut)")).await?;
            return Ok(vec![out]);
        }
        let mut made = Vec::new();
        for (i, piece) in pieces.into_iter().enumerate() {
            let a = audio.clone();
            made.push(edit(app.clone(), path.clone(), false, Some(piece.1 - piece.0), move |p| library::edit_mp3(p, &[piece], &a, &format!(" (part {})", i + 1))).await?);
        }
        return Ok(made);
    }
    // Sped through, its times aren't known.
    let app_ends = app.clone();
    let tail = if fast.as_ref().is_none_or(|f| f.iter().all(|f| *f <= 1.0)) { tail_of(&app, &path, &pieces) } else { None };
    // Some parts sped through instead of played normally (with or without ramps at the
    // cuts): each piece's top speed, 0 for normal.
    let fast = fast.unwrap_or_default();
    if join && fast.iter().any(|f| *f > 1.0) && fast.len() == pieces.len() {
        let segs: Vec<(f64, f64, f64)> = pieces.iter().zip(&fast).map(|(&(a, b), &f)| (a, b, f)).collect();
        let shape = ramp.as_deref().and_then(ramp::shape);
        // Sped-through parts played without their sound.
        let quiet = quiet.unwrap_or_default();
        let out = edit(app, path, replace, Some(library::segments_len(&segs, shape)), move |p| library::cut_segments(p, &segs, &quiet, &audio, crop, shape, &hides)).await?;
        remember_end(&app_ends, &out, tail);
        return Ok(vec![out]);
    }
    if join {
        // Joins as speed ramps ("subtle" / "medium" / "strong"): a little shorter than the pieces.
        if let Some(shape) = ramp.as_deref().and_then(ramp::shape)
            && pieces.len() > 1
        {
            let lens: Vec<f64> = pieces.iter().map(|(a, b)| (b - a).max(0.0)).collect();
            let out = edit(app, path, replace, Some(ramp::joined_len(&lens, shape)), move |p| library::cut_ramped(p, &pieces, &audio, crop, shape, &hides)).await?;
            remember_end(&app_ends, &out, None);
            return Ok(vec![out]);
        }
        let out = edit(app, path, replace, Some(total), move |p| {
            let made = library::cut_joined(p, &pieces, &audio, crop, &hides)?;
            library::keep_notes(p, &made, &pieces, hides.iter().any(|h| h.keys.is_some()));
            Ok(made)
        })
        .await?;
        remember_end(&app_ends, &out, tail);
        return Ok(vec![out]);
    }
    // Several new clips: made in one go (progress covers them all), each keeping the clip's date.
    let dates = library::dates_of(std::path::Path::new(&path));
    let report = progress_to(&app, &path, Some(total));
    let tails: Vec<Option<Tail>> = pieces.iter().map(|piece| tail_of(&app, &path, &[*piece])).collect();
    let p = path.clone();
    let made = blocking(move || ffmpeg::with_progress(report, || library::cut_separately(&p, &pieces, &audio, crop, &hides))).await?;
    let mut tails = if made.len() == tails.len() { tails } else { Vec::new() }.into_iter();
    for m in &made {
        if let Some(d) = dates {
            keep_dates(m, d).await;
        }
        remember_edited(&app, m);
        remember_end(&app, m, tails.next().flatten());
    }
    Ok(made)
}

/// Make a Short (short.rs): a 9:16 copy next to the clip, of all of it or of Studio's
/// trim (`pieces`, with `fast` / `quiet` / `ramp` as in cut_clip). `title`: a PNG for
/// the top. Returns the Short.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn make_short(
    app: AppHandle,
    path: String,
    short: short::Opts,
    pieces: Option<Vec<(f64, f64)>>,
    audio: Option<audio_edit::AudioEdit>,
    ramp: Option<String>,
    fast: Option<Vec<f64>>,
    quiet: Option<Vec<bool>>,
    title: Option<Vec<u8>>,
    hides: Option<Vec<library::Hide>>,
) -> Result<String, String> {
    let hides = hides.unwrap_or_default();
    let audio = library::silence_hidden(&path, audio.unwrap_or_default(), &hides)?;
    let fast = fast.unwrap_or_default();
    let quiet = quiet.unwrap_or_default();
    let shape = ramp.as_deref().and_then(ramp::shape);
    let pieces = pieces.filter(|p| !p.is_empty());
    // How long it comes out, for the progress bar.
    let len = match &pieces {
        Some(p) if fast.len() == p.len() && fast.iter().any(|f| *f > 1.0) => {
            let segs: Vec<(f64, f64, f64)> = p.iter().zip(&fast).map(|(&(a, b), &f)| (a, b, f)).collect();
            Some(library::segments_len(&segs, shape))
        }
        Some(p) if shape.is_some() && p.len() > 1 => Some(ramp::joined_len(&p.iter().map(|(a, b)| (b - a).max(0.0)).collect::<Vec<_>>(), shape.unwrap())),
        Some(p) => Some(p.iter().map(|(a, b)| (b - a).max(0.0)).sum()),
        None => None,
    };
    edit(app, path, false, len, move |p| {
        let from = library::ShortFrom { pieces: pieces.as_deref(), fast: &fast, quiet: &quiet, shape, hides: &hides };
        library::make_short(p, &from, &audio, &short, title.as_deref())
    })
    .await
}

/// The keys noted with a clip ("Show keys on clips"): each with when it went down and up.
#[tauri::command]
async fn clip_keys(path: String) -> Result<Vec<keys::Span>, String> {
    blocking(move || {
        let tag = library::format_tag(&path, keys::TAG);
        if tag.is_empty() {
            return Ok(Vec::new());
        }
        Ok(keys::parse(&tag, library::probe(&path)?.duration))
    })
    .await
}

/// The big moments in a clip: its kills (auto clips), by sound, where it was saved and where you marked it
/// (Montage: Find highlights, Make one for me). Uses the waveforms Studio caches.
#[tauri::command]
async fn clip_moments(app: AppHandle, path: String) -> Result<Vec<montage_moments::Moment>, String> {
    let cache = app.state::<AppState>().thumbs_dir.with_file_name("preview");
    blocking(move || {
        let info = prepare::probe(&path)?;
        let n = info.audio_tracks.min(8);
        let waves = audio_edit::waveforms(&path, n, &cache)?;
        let roles = montage_moments::roles(&library::track_titles(&path), waves.len());
        let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let marks = montage_moments::parse_marks(&library::format_tag(&path, MARKS_TAG));
        let kills = autoclip::parse_kills(&library::format_tag(&path, autoclip::KILLS_TAG), info.duration);
        Ok(montage_moments::moments(info.duration, &waves, &roles, montage_moments::is_replay_save(&name), &marks, &kills))
    })
    .await
}

/// Where your kills, and your deaths, are in a clip that has them noted (seconds from the
/// start), for Studio's timeline.
#[tauri::command]
async fn clip_kills(path: String) -> Result<[Vec<f64>; 2], String> {
    blocking(move || {
        let tags = library::format_tags(&path, [autoclip::KILLS_TAG, autoclip::DEATHS_TAG]);
        if tags.iter().all(String::is_empty) {
            return Ok(Default::default());
        }
        let len = library::probe(&path)?.duration;
        Ok(tags.map(|t| autoclip::parse_kills(&t, len)))
    })
    .await
}

/// Your Siege sensitivity, multiplier and scopes, for the Sensitivity page. None: no settings file.
#[tauri::command]
async fn siege_aim(app: AppHandle) -> Result<Option<siege_aim::SiegeAim>, String> {
    let documents = app.path().document_dir().map_err(|e| e.to_string())?;
    blocking(move || Ok(siege_aim::read(&documents))).await
}

/// Plays a saved sound, to hear it before picking it in Settings.
#[tauri::command]
fn preview_save_sound(kind: String) {
    sound::saved(&kind);
}

/// For Upload your own…: a file's length (s) and loudness along it, to pick 2 seconds of.
#[tauri::command]
async fn save_sound_peaks(path: String) -> Result<(f64, Vec<f32>), String> {
    blocking(move || sound::peaks(Path::new(&path))).await
}

/// Hear a part of a file (`start` s, `length` s, 2 at most) at `volume` (0..1).
#[tauri::command]
async fn preview_save_sound_part(path: String, start: f64, length: f64, volume: f64) -> Result<(), String> {
    blocking(move || sound::preview_cut(Path::new(&path), start, length, volume)).await
}

/// Keep a part of a file as your own save sound; its id ("custom:name").
#[tauri::command]
async fn add_save_sound(path: String, start: f64, length: f64, volume: f64) -> Result<String, String> {
    blocking(move || sound::add_own(Path::new(&path), start, length, volume)).await
}

/// Your own save sounds: (id, name).
#[tauri::command]
fn own_save_sounds() -> Vec<(String, String)> {
    sound::own_sounds()
}

/// Delete one of your own save sounds.
#[tauri::command]
fn remove_save_sound(kind: String) -> Result<(), String> {
    sound::remove_own(&kind)
}

/// Loudness over time for each audio track, for Studio's audio lanes.
#[tauri::command]
async fn clip_waveforms(app: AppHandle, path: String) -> Result<Vec<audio_edit::Waveform>, String> {
    let cache = app.state::<AppState>().thumbs_dir.with_file_name("preview");
    blocking(move || {
        let n = prepare::probe(&path)?.audio_tracks.min(8);
        audio_edit::waveforms(&path, n, &cache)
    })
    .await
}

/// A song's steady beat, for Montage's cuts on the beat. None: no beat to find.
#[tauri::command]
async fn song_tempo(path: String) -> Result<Option<tempo::Tempo>, String> {
    blocking(move || tempo::of_file(&path)).await
}

#[tauri::command]
async fn export_h264(app: AppHandle, path: String, replace: bool, audio: Option<audio_edit::AudioEdit>, crop: Option<library::Crop>) -> Result<String, String> {
    let secs = duration_of(&path);
    let audio = audio.unwrap_or_default();
    edit(app, path, replace, secs, move |p| library::export_h264(p, &audio, crop)).await
}

/// Did an edit `expected` seconds long cut anything from a clip `whole` seconds long?
/// (Not known: counted as a cut, as before.)
fn cut_something(expected: Option<f64>, whole: Option<f64>) -> bool {
    match (expected, whole) {
        (Some(e), Some(w)) if w > 0.0 => e < w - 1.0,
        _ => true,
    }
}

/// Clips changed in the app (trimmed, healed, exported in place), for the
/// montage's "edited clips" choice. Kept in app data as a list of paths.
pub(crate) fn remember_edited(app: &AppHandle, path: &str) {
    if let Ok(file) = data_file(app, "edited.json") {
        let mut list: Vec<String> = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if !list.iter().any(|p| p == path) {
            list.push(path.to_string());
            let _ = std::fs::write(&file, serde_json::to_string(&list).unwrap_or_default());
        }
    }
}

/// Clips saved whole from the buffer, for To trim: their file names in lower case (a name
/// has its date and time, and stays the same when a clip is moved or copied to the NAS).
fn remember_save(app: &AppHandle, path: &Path) {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else { return };
    let mut list = whole_saves(app.clone());
    if !list.contains(&name)
        && let Ok(file) = data_file(app, "saves.json")
    {
        list.push(name);
        let _ = std::fs::write(&file, serde_json::to_string(&list).unwrap_or_default());
    }
}

#[tauri::command]
fn whole_saves(app: AppHandle) -> Vec<String> {
    data_file(&app, "saves.json")
        .ok()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Windows' accent colour as "#rrggbb", made light enough to read on a dark
/// background (the way Windows' own dark mode shows it).
#[cfg(windows)]
#[tauri::command]
fn system_accent() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::HSTRING;
    let (mut v, mut len) = (0u32, 4u32);
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(r"Software\Microsoft\Windows\DWM"),
            &HSTRING::from("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut v as *mut u32).cast()),
            Some(&mut len),
        )
        .ok()
        .ok()?;
    }
    // Stored as 0xAABBGGRR.
    let (r, g, b) = ((v & 0xff) as f32, ((v >> 8) & 0xff) as f32, ((v >> 16) & 0xff) as f32);
    Some(lighten_for_dark(r, g, b))
}

/// Linux / macOS: no system accent colour yet; the app's own default is used.
#[cfg(not(windows))]
#[tauri::command]
fn system_accent() -> Option<String> {
    None
}

/// Mix with white until it's bright enough on a dark background.
fn lighten_for_dark(r: f32, g: f32, b: f32) -> String {
    let lum = |r: f32, g: f32, b: f32| 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let mut t = 0.0;
    let mix = |c: f32, t: f32| c + (255.0 - c) * t;
    while lum(mix(r, t), mix(g, t), mix(b, t)) < 150.0 && t < 0.9 {
        t += 0.05;
    }
    format!("#{:02x}{:02x}{:02x}", mix(r, t).round() as u8, mix(g, t).round() as u8, mix(b, t).round() as u8)
}

/// Originals already found trimmed into a separate file (original → the cut), from
/// the last checks: instant, nothing is read.
#[tauri::command]
fn known_trim_matches(app: AppHandle) -> std::collections::HashMap<String, String> {
    data_file(&app, "trim-matches.json").map(|f| trim_match::known(&f)).unwrap_or_default()
}

/// Where a trim starts in its full-length original (seconds), for Cleanup's bar; None
/// when it can't be told. Reads both files the first time, so not while a game runs.
#[tauri::command]
async fn trim_start(app: AppHandle, original: String, into: String) -> Result<Option<f64>, String> {
    let file = data_file(&app, "trim-starts.json")?;
    blocking(move || {
        Ok(trim_match::start_of(&file, &original, &into, &games::game_running))
    })
    .await
}

/// Names of saved clips whose picture froze in a game.
#[tauri::command]
async fn frozen_clips() -> Result<Vec<String>, String> {
    blocking(|| Ok(diag::frozen_clips())).await
}

/// Where `replay` (a recording of the match's replay) has the moment of the frozen `clip`, by
/// their sound; None: another moment. "waiting" while you're in a match.
#[tauri::command]
async fn replay_match(clip: String, replay: String) -> Result<Option<replay_fix::Match>, String> {
    // One pair at a time.
    static ONE: Mutex<()> = Mutex::new(());
    blocking(move || {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if streamers::waiting_for().is_some() {
            return Err("waiting".into());
        }
        replay_fix::find(&clip, &replay)
    })
    .await
}

/// The replay's picture with the frozen clip's sound: a new clip next to the replay, or with
/// `preview` a copy to play first. Both originals stay.
#[tauri::command]
async fn replay_combine(app: AppHandle, clip: String, replay: String, at: replay_fix::Match, later: f64, preview: bool) -> Result<String, String> {
    let dir = app.state::<AppState>().thumbs_dir.with_file_name("replay-fix");
    // One at a time: moving the sound again asks for the next copy while one is being made.
    static ONE: Mutex<()> = Mutex::new(());
    let out = blocking(move || {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let ext = library::ext_of(Path::new(&replay));
        // Copies played before (one still open in the player goes next time).
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(f.path());
        }
        let out = if preview {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            library::unique(&dir.join("preview"), "", &ext)
        } else {
            // Named after the frozen clip, beside the replay (the clip may only be on the NAS).
            let name = Path::new(&clip).file_name().unwrap_or_default();
            library::unique(&Path::new(&replay).with_file_name(name), " (fixed)", &ext)
        };
        replay_fix::combine(&clip, &replay, at, later.clamp(-1.0, 1.0), &out)
    })
    .await?;
    if !preview {
        let _ = app.emit("clips-changed", ());
    }
    Ok(out)
}

/// Two clips that share footage as one new clip, dated like the second; `second` starts
/// `lead` seconds into `first`. Both originals stay.
#[tauri::command]
async fn join_overlap(app: AppHandle, first: String, second: String, lead: f64) -> Result<String, String> {
    let (a, f, s) = (app.clone(), first.clone(), second.clone());
    let (total, parts) = blocking(move || {
        let (one, two) = (duration_of(&f), duration_of(&s));
        let parts = (|| Some([parts_of(&a, &f)?, cut_parts(&parts_of(&a, &s)?, &[(one? - lead, two?)])].concat()))();
        Ok((two.map(|d| lead + d), parts))
    })
    .await?;
    let made = edit(app.clone(), second, false, total, move |p| library::join_overlap(&first, p, lead)).await?;
    remember_end(&app, &made, parts.map(|parts| Tail { cut: None, end_ms: None, parts }));
    let _ = app.emit("clips-changed", ());
    Ok(made)
}

/// Whole clips as one new clip, in the order given. It's named and dated like `dated` (the
/// newest of them). The originals stay.
#[tauri::command]
async fn combine_clips(app: AppHandle, paths: Vec<String>, dated: String) -> Result<String, String> {
    let (a, p) = (app.clone(), paths.clone());
    // When each was recorded: the match's kills are placed by it.
    let (total, times) = blocking(move || {
        let times: Option<Vec<Vec<Part>>> = p.iter().map(|p| parts_of(&a, p)).collect();
        Ok((p.iter().map(|p| duration_of(p)).sum::<Option<f64>>(), times))
    })
    .await?;
    let from = paths.clone();
    // How much of each is in it (what two of them both show is in it once).
    let kept = Arc::new(Mutex::new(Vec::new()));
    let keep = kept.clone();
    let made = edit(app.clone(), dated.clone(), false, total, move |_| {
        let (made, kept) = library::join_clips(&paths, &dated)?;
        *keep.lock().unwrap_or_else(|e| e.into_inner()) = kept;
        Ok(made)
    })
    .await?;
    let (a, m) = (app.clone(), made.clone());
    blocking(move || {
        let kept = kept.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let parts = times.map(|t| t.iter().zip(kept).flat_map(|(t, to)| cut_parts(t, &[(0.0, to)])).collect());
        remember_end(&a, &m, parts.map(|parts| Tail { cut: None, end_ms: None, parts }));
        if let Err(e) = data_file(&a, "").and_then(|dir| no_repeat::joined(&dir, &from.iter().map(PathBuf::from).collect::<Vec<_>>(), Path::new(&m))) {
            log!("[rewind] couldn't note which clip the combined one continues: {e}");
        }
        Ok(())
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    Ok(made)
}

/// Which of these weren't recorded with the first one's settings, so can't be combined with it.
#[tauri::command]
async fn cant_combine(paths: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || Ok(paths.iter().skip(1).filter(|p| !library::can_combine(&paths[0], p)).cloned().collect())).await
}

static MATCHING_TRIMS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Which To trim clips were already trimmed into one of their candidates (a shorter
/// copy saved by another app, or as a new file), by their pictures. Reads the
/// originals, so never while a game runs ("game": try later) and only while nobody uses
/// the PC or you asked for it; stops when that changes (checks_state says how far it got).
/// "trim-match-progress" (done, total) and "trim-matched" { original, into } as it goes.
#[tauri::command]
async fn match_trims(app: AppHandle, list: Vec<trim_match::Candidate>) -> Result<std::collections::HashMap<String, String>, String> {
    use std::sync::atomic::Ordering;
    if games::game_running() {
        return Err("game".into());
    }
    if MATCHING_TRIMS.swap(true, Ordering::SeqCst) {
        return Err("busy".into());
    }
    let file = data_file(&app, "trim-matches.json");
    let r = match file {
        Ok(file) => {
            let a = app.clone();
            blocking(move || {
                let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
                let (b, c) = (a.clone(), a.clone());
                let r = trim_match::check(
                    &file,
                    &list,
                    &mut |done, total| {
                        *TRIMS_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((done, total));
                        if done == total || last.elapsed() >= std::time::Duration::from_millis(250) {
                            last = std::time::Instant::now();
                            let _ = a.emit("trim-match-progress", (done, total));
                        }
                    },
                    &mut |original, into| {
                        let _ = b.emit("trim-matched", serde_json::json!({ "original": original, "into": into }));
                    },
                    &|| checks_paused(&c) || !background::heavy_allowed(),
                );
                if TRIMS_AT.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|(done, total)| done == total) {
                    background::finished(background::TRIMS);
                }
                Ok(r)
            })
            .await
            // Stopped because a game started: the app asks again later, from where it got to.
            .and_then(|m| if games::game_running() { Err("game".into()) } else { Ok(m) })
        }
        Err(e) => Err(e),
    };
    MATCHING_TRIMS.store(false, Ordering::SeqCst);
    r
}

#[tauri::command]
fn edited_clips(app: AppHandle) -> Vec<String> {
    data_file(&app, "edited.json")
        .ok()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Render a montage into <clips>/Montages; "montage-progress" events carry 0..1.
#[tauri::command]
async fn render_montage(app: AppHandle, montage: montage::Montage) -> Result<String, String> {
    let _editing = Editing::start()?;
    let s = settings_of(&app);
    let out = montage::out_path(std::path::Path::new(&s.clips_dir));
    let a = app.clone();
    let path = blocking(move || {
        let mut last = -1.0;
        montage::render(&montage, &out, |p| {
            if p - last >= 0.005 || p >= 1.0 {
                last = p;
                let _ = a.emit("montage-progress", p);
            }
        })
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    Ok(path)
}

#[tauri::command]
fn cancel_montage() {
    montage::cancel();
}

/// Linked folders and other recorders' folders for diagnostics: where each came
/// from, how many clips it has and the newest, and the ones that overlap (the
/// same folder written twice, or one holding the clips folder).
fn diag_folders(s: &Settings) -> String {
    let known = bench::recorders::clip_folders();
    let clips_dir = PathBuf::from(&s.clips_dir);
    let label_of = |p: &str| known.iter().find(|k| library::same_path(Path::new(&k.path), Path::new(p))).map(|k| k.label.clone());
    let summary = |p: &str| {
        let root = library::LinkedRoot { path: PathBuf::from(p), label: String::new() };
        let mut found = Vec::new();
        library::scan_linked(&root, &[clips_dir.clone()], &mut found);
        let newest = found.iter().map(|c| c.modified).max().and_then(chrono::DateTime::from_timestamp_millis);
        format!(
            "{} clip{}{}",
            found.len(),
            if found.len() == 1 { "" } else { "s" },
            newest.map(|t| format!(", newest {}", t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M"))).unwrap_or_default()
        )
    };
    let mut lines = Vec::new();
    if s.linked_folders.is_empty() {
        lines.push("Linked: none".to_string());
    }
    for (i, f) in s.linked_folders.iter().enumerate() {
        let p = Path::new(f);
        let mut notes = Vec::new();
        if let Some(l) = label_of(f) {
            notes.push(format!("{l}'s folder"));
        }
        if !p.is_dir() {
            notes.push("missing".into());
        } else {
            notes.push(summary(f));
        }
        if clips_dir.starts_with(p) && !library::same_path(&clips_dir, p) {
            notes.push("holds the clips folder (skipped there)".into());
        }
        if s.linked_folders[..i].iter().any(|o| library::same_path(Path::new(o), p)) {
            notes.push("same folder as an earlier entry".into());
        }
        lines.push(format!("Linked: {f} ({})", notes.join(", ")));
    }
    for k in known.iter().filter(|k| k.exists && !s.linked_folders.iter().any(|f| library::same_path(Path::new(f), Path::new(&k.path)))) {
        lines.push(format!("Not linked: {} folder {} ({})", k.label, k.path, summary(&k.path)));
    }
    lines.join("\n")
}

/// Make a diagnostics report (optionally about one clip), save it in
/// Downloads and return its path. See diag.rs for what's in it.
#[tauri::command]
async fn run_diagnostics(app: AppHandle, clip: Option<String>) -> Result<String, String> {
    let s = settings_of(&app);
    let status = app.state::<AppState>().engine.status();
    let version = app.package_info().version.to_string();
    let updates = updater::state(&app);
    let grabber = app.state::<AppState>().engine.grabber();
    #[cfg(windows)]
    let sound = app.state::<AppState>().engine.audio_now();
    #[cfg(not(windows))]
    let sound: Vec<String> = Vec::new();
    blocking(move || {
        let nas = nas::state();
        let extra = vec![
            ("Recorder", serde_json::to_string_pretty(&status).unwrap_or_default()),
            ("Recorded sound right now", if sound.is_empty() { "nothing to show (not recording, or compatibility capture)".into() } else { sound.join("\n") }),
            ("Compatibility capture", format!("Grabs the screen with: {grabber} (in use only when the recorder above says engine ffmpeg)")),
            ("Hotkeys", format!("{:?}", HOTKEY_PROBLEMS.lock().unwrap_or_else(|e| e.into_inner()))),
            (
                "Updates",
                format!("stage: {}, newer version: {}, blocked by Windows: {}, error: {}", updates.stage, updates.version.as_deref().unwrap_or("none"), updates.blocked, updates.error.as_deref().unwrap_or("none")),
            ),
            ("Settings", diag::settings_json(&s)),
            (
                "Storage",
                format!(
                    "Clips folder: {} ({}; {})\nPrepared clip details: {}",
                    s.clips_dir,
                    diag::free_space_line(&s.clips_dir),
                    diag::write_test(&s.clips_dir),
                    if s.prepare_thumbnails { "on" } else { "off" }
                ),
            ),
            (
                "NAS",
                if s.nas_dir.is_empty() {
                    "off".to_string()
                } else {
                    // The NAS's own name stays private: only how it's doing.
                    format!(
                        "on, reachable: {}, paused: {}, pending: {} ({} bytes), copied this run: {}, last error: {}",
                        nas.reachable,
                        nas.paused,
                        nas.pending,
                        nas.pending_bytes,
                        nas.copied,
                        nas.last_error.unwrap_or_default().replace(&s.nas_dir, "<NAS>")
                    )
                },
            ),
            ("Health check", serde_json::to_string(&health::progress()).unwrap_or_default()),
            ("Folders", diag_folders(&s)),
        ];
        // Older logs can hold the webhook's address, from uploads that failed.
        let mut text = upload::hide_webhooks(&diag::report(&version, &extra, clip.as_deref()));
        if !s.nas_dir.is_empty() {
            // The settings JSON spells it with doubled backslashes.
            text = text.replace(&s.nas_dir, "<NAS>").replace(&s.nas_dir.replace('\\', "\\\\"), "<NAS>");
        }
        diag::save(&text).map(|p| p.to_string_lossy().into_owned())
    })
    .await
}

// ---------- Finding the game from the picture (see game_detect.rs) ----------

#[tauri::command]
fn detect_status() -> game_detect::Status {
    game_detect::status()
}

/// Download the image model and runtime once (about 106 MB); "detect-progress"
/// carries the stage and bytes (downloading, checking, installing, ready).
#[tauri::command]
async fn detect_install(app: AppHandle) -> Result<(), String> {
    let a = app.clone();
    let out = blocking(move || {
        let mut last: (&str, u64) = ("", 0);
        game_detect::install(|step| {
            // At most every ~1 MB while downloading, and every change of stage.
            if step.stage != last.0 || step.done >= last.1 + (1 << 20) || step.done == step.total {
                last = (step.stage, step.done);
                let _ = a.emit("detect-progress", step);
            }
        })
    })
    .await;
    let _ = app.emit("detect-changed", ());
    out
}

/// The library the game finder works on: this PC, linked folders and, when it can be
/// reached, the NAS (a missing NAS would otherwise cost a network timeout per clip).
fn detect_library(s: &Settings) -> Vec<library::ClipFile> {
    let nas = if !s.nas_dir.is_empty() && Path::new(&s.nas_dir).is_dir() { nas::listing(&s.nas_dir) } else { Vec::new() };
    library::scan_all(PathBuf::from(&s.clips_dir).as_path(), &s.external_files, &nas, &linked_roots(s), &s.nas_dir)
}

#[tauri::command]
async fn game_suggestions(app: AppHandle) -> Result<Vec<game_detect::Suggestion>, String> {
    let s = settings_of(&app);
    blocking(move || {
        let all = detect_library(&s);
        Ok(still_there(&s, game_detect::suggestions(&all, &s.detect_dismissed, &s.detect_folders, &s.not_game_folders)))
    })
    .await
}

/// A clip looked at earlier may since have been freed up (only on the NAS now) or
/// moved: point at its NAS copy, or leave it out. A suggestion for a file that
/// isn't there showed no picture, and Show in folder and Move did nothing.
fn still_there(s: &Settings, list: Vec<game_detect::Suggestion>) -> Vec<game_detect::Suggestion> {
    let clips_dir = PathBuf::from(&s.clips_dir);
    list.into_iter()
        .filter_map(|mut g| {
            if Path::new(&g.path).is_file() {
                return Some(g);
            }
            let rel = Path::new(&g.path).strip_prefix(&clips_dir).ok()?;
            let on_nas = Path::new(&s.nas_dir).join(rel);
            (!s.nas_dir.is_empty() && on_nas.is_file()).then(|| {
                g.path = on_nas.to_string_lossy().into_owned();
                g
            })
        })
        .collect()
}

/// A game's folder: which of its clips look like another game, from what the game
/// finder has already looked at (instant). Nothing is saved.
#[tauri::command]
async fn check_game_folder(app: AppHandle, folder: String) -> Result<game_detect::FolderCheck, String> {
    let s = settings_of(&app);
    blocking(move || {
        let all = detect_library(&s);
        let mut c = game_detect::check_folder(&all, &folder, &s.detect_dismissed, &s.not_game_folders);
        c.suggestions = still_there(&s, c.suggestions);
        Ok(c)
    })
    .await
}

static FOLDER_SCAN_CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The same, after looking at every clip in the folder now ("folder-scan-progress"
/// (done, total) as it goes). The folder isn't added to the ones looked at for good.
#[tauri::command]
async fn scan_game_folder(app: AppHandle, folder: String) -> Result<game_detect::FolderCheck, String> {
    let s = settings_of(&app);
    FOLDER_SCAN_CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    let a = app.clone();
    blocking(move || {
        let all = detect_library(&s);
        let mut c = game_detect::scan_folder(&all, &folder, &s.detect_dismissed, &s.not_game_folders, &FOLDER_SCAN_CANCEL, |done, total| {
            let _ = a.emit("folder-scan-progress", (done, total));
        })?;
        c.suggestions = still_there(&s, c.suggestions);
        Ok(c)
    })
    .await
}

#[tauri::command]
fn cancel_folder_scan() {
    FOLDER_SCAN_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Move the chosen clips into their game's folder, on this PC and the NAS together
/// (logged, so Undo works like other moves).
#[tauri::command]
async fn apply_game_sort(app: AppHandle, picks: Vec<(String, String)>) -> Result<consolidate::Outcome, String> {
    move_into_folders(app, picks, "Sorted by game").await
}

/// Selected clips → one folder (an existing one or a new one), on this PC and the
/// NAS together, undoable like any other move.
#[tauri::command]
async fn move_to_folder(app: AppHandle, paths: Vec<String>, folder: String) -> Result<consolidate::Outcome, String> {
    let name = consolidate::safe_name(&folder);
    if name.trim().is_empty() {
        return Err("Give the folder a name.".into());
    }
    let label = format!("Moved to {name}");
    move_into_folders(app, paths.into_iter().map(|p| (p, name.clone())).collect(), &label).await
}

async fn move_into_folders(app: AppHandle, picks: Vec<(String, String)>, label: &str) -> Result<consolidate::Outcome, String> {
    let label = label.to_string();
    run_sort_plan(app, label.clone(), move |s| {
        let mut sorted = game_detect::plan(Path::new(&s.clips_dir), Path::new(&s.nas_dir), &picks);
        sorted.plan.label = label;
        Ok(sorted)
    })
    .await
}

/// Rename a clip (on this PC and its NAS copy together), from the title in Studio.
/// `name` is the new name without the extension. Returns the clip's new path; Undo
/// in Settings → Library puts the old name back like any other move.
#[tauri::command]
async fn rename_clip(app: AppHandle, path: String, name: String) -> Result<String, String> {
    let stem = name.trim().to_string();
    if stem.is_empty() {
        return Err("Type a name.".into());
    }
    let (p, st) = (path.clone(), stem.clone());
    let new_paths = std::sync::Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let seen = new_paths.clone();
    let out = run_sort_plan(app.clone(), "Renamed".into(), move |s| {
        let plan = game_detect::rename_plan(Path::new(&s.clips_dir), Path::new(&s.nas_dir), &p, &st)?;
        *seen.lock().unwrap_or_else(|e| e.into_inner()) = plan.plan.moves.iter().map(|m| (m.from.to_string_lossy().into_owned(), m.to.to_string_lossy().into_owned())).collect();
        Ok(plan)
    })
    .await?;
    if let Some((_, why)) = out.failed.first() {
        return Err(format!("Couldn't rename it: {why}"));
    }
    let renamed = new_paths.lock().unwrap_or_else(|e| e.into_inner()).clone();
    follow_rename(&app, &renamed);
    renamed.iter().find(|(from, _)| from.eq_ignore_ascii_case(&path)).map(|(_, to)| to.clone()).ok_or_else(|| "Couldn't rename it.".into())
}

/// Everything kept about a clip by its path or file name follows it to its new one.
fn follow_rename(app: &AppHandle, renamed: &[(String, String)]) {
    // Lists that remember clips by path follow the new name.
    let mut s = settings_of(app);
    let mut changed = false;
    for (from, to) in renamed {
        for list in [&mut s.external_files, &mut s.keep_whole, &mut s.detect_dismissed] {
            for p in list.iter_mut().filter(|p| p.eq_ignore_ascii_case(from)) {
                *p = to.clone();
                changed = true;
            }
        }
        if let Some(size) = s.cleanup_kept.remove(from) {
            s.cleanup_kept.insert(to.clone(), size);
            changed = true;
        }
        for p in s.dupes_kept.iter_mut().flatten().filter(|p| p.eq_ignore_ascii_case(from)) {
            *p = to.clone();
            changed = true;
        }
    }
    if changed {
        let _ = set_settings(app.clone(), s);
    }
    // Its share links, "edited" and spoiler marks follow it too.
    {
        let mut s = settings_of(app);
        let mut changed = false;
        for (from, to) in renamed {
            let (old, new) = (settings::spoiler_key(from), settings::spoiler_key(to));
            if old != new {
                if let Some(t) = s.clip_tags.remove(&old) {
                    s.clip_tags.insert(new.clone(), t);
                    changed = true;
                }
                if let Some(t) = s.clip_titles.remove(&old) {
                    s.clip_titles.insert(new.clone(), t);
                    changed = true;
                }
                // And its place in your collections.
                for c in s.collections.iter_mut() {
                    for k in c.clips.iter_mut().filter(|k| **k == old) {
                        *k = new.clone();
                        changed = true;
                    }
                }
            }
            if old != new && s.spoilers.contains(&old) {
                s.spoilers.retain(|k| *k != old);
                if !s.spoilers.contains(&new) {
                    s.spoilers.push(new);
                }
                changed = true;
            }
        }
        if changed {
            let _ = set_settings(app.clone(), s);
        }
    }
    for (from, to) in renamed {
        if let Ok(f) = data_file(app, "uploads.json") {
            upload::renamed(&f, from, to);
        }
        if let Ok(f) = data_file(app, "edited.json") {
            let mut list: Vec<String> = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            if let Some(p) = list.iter_mut().find(|p| p.eq_ignore_ascii_case(from)) {
                *p = to.clone();
                let _ = std::fs::write(&f, serde_json::to_string(&list).unwrap_or_default());
            }
        }
        // The old name stays: harmless, and an undo needs it.
        if end_key(from) != end_key(to) {
            change_ends(app, |ends| {
                if let Some(e) = ends.get(&end_key(from)).cloned() {
                    ends.insert(end_key(to), e);
                }
            });
        }
        if Path::new(from).file_name().is_some_and(|n| whole_saves(app.clone()).contains(&n.to_string_lossy().to_lowercase())) {
            remember_save(app, Path::new(to));
        }
    }
    let _ = app.emit("uploads-changed", ());
}

/// Run a move plan (sorting into game folders, Move to…, a rename): never while
/// another move or a NAS copy is running, both copies together, logged for Undo.
async fn run_sort_plan(
    app: AppHandle,
    label: String,
    make: impl FnOnce(&Settings) -> Result<game_detect::SortPlan, String> + Send + 'static,
) -> Result<consolidate::Outcome, String> {
    let s = settings_of(&app);
    if move_running() {
        return Err("Another move is still running. Try again when it's done.".into());
    }
    if !s.nas_dir.is_empty() {
        if nas::state().copying.is_some() {
            return Err("A clip is copying to the NAS right now. Try again once it's done.".into());
        }
        let root = PathBuf::from(&s.nas_dir);
        if !blocking(move || Ok(root.is_dir())).await? {
            return Err("Can't reach the NAS right now. Try again once it's back, so both copies move together.".into());
        }
    }
    let dir = moves_dir(&app)?;
    let a = app.clone();
    nas::hold(true);
    let out = blocking(move || {
        let sorted = make(&s)?;
        let _ = std::fs::create_dir_all(&dir);
        let file_label: String = label.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let log = dir.join(format!("{}-{file_label}.jsonl", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        let mut out = consolidate::run(&sorted.plan, &log, |done, total| {
            let _ = a.emit("move-progress", (done, total));
        });
        // Count clips, not files: a clip on both sides is one clip.
        out.moved = 0;
        for clip in &sorted.clips {
            if clip.from.iter().all(|p| !out.failed.iter().any(|(f, _)| *f == p.to_string_lossy())) {
                out.moved += 1;
                if let Some(old) = &clip.old_rel {
                    nas::clip_renamed(old, &clip.new_rel);
                }
            }
        }
        nas::refresh_listing(&s.nas_dir);
        Ok(out)
    })
    .await;
    nas::hold(false);
    let _ = app.emit("clips-changed", ());
    out
}

/// Don't suggest a game for these clips again.
#[tauri::command]
fn dismiss_game_suggestions(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    let mut s = settings_of(&app);
    for p in paths {
        if !s.detect_dismissed.contains(&p) {
            s.detect_dismissed.push(p);
        }
    }
    set_settings(app, s)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DupeSet {
    paths: Vec<String>,
    /// "copy": byte for byte the same. "remux": the same recording in another format
    /// (OBS keeps the MKV next to the MP4 it remuxes to). "smaller": the same recording
    /// re-encoded smaller (an export next to its original). "lookalike": the same clip
    /// by its pictures under another name or in another folder (lookalike.rs).
    /// "overlap": two clips that share some footage, the one that starts first first
    /// (overlap.rs).
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    overlap: Option<Overlap>,
}

#[derive(serde::Serialize)]
struct Overlap {
    /// Seconds into the first clip that the second one starts
    lead: f64,
    /// Both lengths, in seconds
    lens: (f64, f64),
    /// They can be joined into one clip
    joins: bool,
}

/// Sets of library paths that hold the same clip: copies (checked byte for byte),
/// remuxes (same name and recording, another format), and the same clip by its
/// pictures whatever it's called. A clip is in one set at most.
#[tauri::command]
async fn find_duplicates(app: AppHandle, full: Option<bool>) -> Result<Vec<DupeSet>, String> {
    // Without `full`, clips are only compared by the pictures already read.
    let full = full.unwrap_or(false);
    let s = settings_of(&app);
    let look_file = data_file(&app, "lookalikes.json")?;
    let overlap_file = data_file(&app, "overlaps.json")?;
    // It reads and probes every clip: never while you play (Cleanup says so and tries later).
    if games::game_running() {
        return Err("game".into());
    }
    blocking(move || {
        let linked = linked_roots(&s);
        // Byte-for-byte copies: only files on this PC. A clip and its NAS copy are the
        // same clip on purpose (same name and format), and NAS files aren't read in full.
        let all = library::scan_all(PathBuf::from(&s.clips_dir).as_path(), &s.external_files, &nas::listing(&s.nas_dir), &linked, &s.nas_dir);
        let list: Vec<(String, u64)> = all
            .iter()
            .filter(|c| c.location != "nas" && !c.path.starts_with(r"\\") && !health::on_network(&c.path))
            .map(|c| (c.path.clone(), c.size))
            .collect();
        // Remuxes and smaller copies: clips only on the NAS too (OBS's MKV and MP4 often
        // end up there after freeing up space). They only compare names and details.
        let named: Vec<(String, u64)> = list
            .iter()
            .cloned()
            .chain(all.iter().filter(|c| c.location == "nas").map(|c| (c.path.clone(), c.size)))
            .collect();
        // Progress for Cleanup: files checked so far (the slow part is reading them).
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let copies = duplicates::find_with(&list, &mut |done, total| {
            if done == total || last.elapsed() >= std::time::Duration::from_millis(150) {
                last = std::time::Instant::now();
                let _ = app.emit("dupes-progress", (done, total));
            }
        });
        // A remux copies the streams untouched: nearly the same size (only the container
        // differs), length, picture and tracks. A re-encode of the same recording (an
        // export at a third of the size, say) isn't one: removing its original would lose quality.
        let sizes: std::collections::HashMap<&str, u64> = named.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        let size = |p: &str| sizes.get(p).copied().unwrap_or(0);
        let same = |a: &str, b: &str| match (prepare::probe(a), prepare::probe(b)) {
            (Ok(x), Ok(y)) => duplicates::same_streams((&x, size(a)), (&y, size(b))),
            _ => false,
        };
        // The length of every clip on this PC is needed from here on: read gently first.
        let paths: Vec<String> = list.iter().map(|(p, _)| p.clone()).collect();
        if !prepare::probe_all(&paths, &games::game_running) {
            return Err("game".into());
        }
        let in_copies: std::collections::HashSet<&String> = copies.iter().flatten().collect();
        let remuxes: Vec<Vec<String>> = duplicates::remuxes(&named, same).into_iter().filter(|s| !s.iter().all(|p| in_copies.contains(p))).collect();
        // The same recording re-encoded smaller (an export next to its original):
        // offered too, keeping the original by default so no quality is lost.
        let in_remuxes: std::collections::HashSet<&String> = remuxes.iter().flatten().collect();
        let recording = |a: &str, b: &str| match (prepare::probe(a), prepare::probe(b)) {
            (Ok(x), Ok(y)) => duplicates::same_recording(&x, &y),
            _ => false,
        };
        let smaller: Vec<Vec<String>> = duplicates::remuxes(&named, recording)
            .into_iter()
            .filter(|s| !s.iter().any(|p| in_copies.contains(p) || in_remuxes.contains(p)))
            .collect();
        // The same clip under another name or in another folder, by its pictures (clips
        // on this PC, of the same length). Clips already in a set above stay out, so each
        // clip is in one set and removing the extras never takes every copy.
        let taken: std::collections::HashSet<String> = copies.iter().chain(&remuxes).chain(&smaller).flatten().map(|p| p.to_lowercase()).collect();
        let lens: Vec<(String, f64)> = list
            .iter()
            .filter(|(p, _)| !taken.contains(&p.to_lowercase()))
            .filter_map(|(p, _)| Some((p.clone(), prepare::probe(p).ok()?.duration)))
            .collect();
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        // Clips that share footage, on the NAS too: by date first, which reads nothing.
        let details: Vec<(String, u64, i64)> = all.iter().map(|c| (c.path.clone(), c.size, c.modified)).collect();
        let timed: Vec<(library::ClipFile, f64)> = all.iter().cloned().zip(prepare::known_lengths(&details)).collect();
        let pairs = overlap::candidates(&timed);
        let lookalikes = lookalike::find(
            &look_file,
            &lens,
            &|_, _| false,
            &mut |done, total| {
                *ALIKE_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((done, total));
                if done == total || last.elapsed() >= std::time::Duration::from_millis(150) {
                    last = std::time::Instant::now();
                    let _ = app.emit("dupes-progress", (done, total));
                }
            },
            &|| !full || checks_paused(&app) || !background::heavy_allowed(),
        );
        let clip_lens: std::collections::HashMap<&str, f64> = timed.iter().map(|(c, l)| (c.path.as_str(), *l)).collect();
        let before = ALIKE_AT.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default();
        let overlaps = overlap::find(
            &overlap_file,
            pairs,
            &clip_lens,
            &mut |done, total| *ALIKE_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((before.0 + done, before.1 + total)),
            &|| !full || checks_paused(&app) || !background::heavy_allowed(),
        );
        // A short clip you trimmed yourself is inside its original on purpose.
        let edited: std::collections::HashSet<String> = edited_clips(app.clone()).into_iter().map(|p| p.to_lowercase()).collect();
        let overlaps: Vec<DupeSet> = overlaps
            .into_iter()
            .filter_map(|(p, s)| {
                let (first, second) = if s.in_order { (p.a, p.b) } else { (p.b, p.a) };
                let lens = (clip_lens[first.path.as_str()], clip_lens[second.path.as_str()]);
                let short = if lens.0 < lens.1 { first } else { second };
                let inside = s.lead + lens.1 <= lens.0 + 1.0 || (s.lead < 1.0 && lens.0 <= lens.1);
                (!inside || !edited.contains(&short.path.to_lowercase()))
                    .then(|| DupeSet { paths: vec![first.path.clone(), second.path.clone()], kind: "overlap", overlap: Some(Overlap { lead: s.lead, lens, joins: s.joins }) })
            })
            .collect();
        if full && ALIKE_AT.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|(done, total)| done == total) {
            background::finished(background::ALIKE);
        }
        // Clips on the NAS: the NAS app looks for them itself (no video over the network)
        // and says what it found last; asked to look again if that was a while ago.
        let mut lookalikes = lookalikes;
        if !s.nas_server.trim().is_empty() {
            if let Ok(st) = nas::app_get(&s.nas_server, "/api/lookalikes") {
                let running = st["running"].as_bool().unwrap_or(false);
                let at = st["checkedAt"].as_f64().unwrap_or(0.0);
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0);
                if !running && now - at > 10.0 * 60.0 * 1000.0 {
                    let _ = nas::ask_app(&s.nas_server, "/api/lookalikes", serde_json::json!({}));
                }
                // The NAS's paths (in its clips folder) as the library has them: the NAS
                // copy, or this PC's copy of the same clip.
                let nas_dir = PathBuf::from(&s.nas_dir);
                let clips_dir = PathBuf::from(&s.clips_dir);
                let by_rel: std::collections::HashMap<String, String> = all
                    .iter()
                    .filter_map(|c| {
                        let rel = if c.location == "nas" { library::rel_in(&nas_dir, &c.path) } else { library::rel_in(&clips_dir, &c.path) }?;
                        Some((rel.to_lowercase(), c.path.clone()))
                    })
                    .collect();
                let mut used: std::collections::HashSet<String> = taken.clone();
                used.extend(lookalikes.iter().flatten().map(|p| p.to_lowercase()));
                for set in st["sets"].as_array().into_iter().flatten() {
                    let paths: Vec<String> = set
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|r| by_rel.get(&r.as_str()?.to_lowercase()).cloned())
                        .filter(|p| !used.contains(&p.to_lowercase()))
                        .collect();
                    if paths.len() > 1 {
                        used.extend(paths.iter().map(|p| p.to_lowercase()));
                        lookalikes.push(paths);
                    }
                }
            }
        }
        Ok(copies
            .into_iter()
            .map(|paths| DupeSet { paths, kind: "copy", overlap: None })
            .chain(remuxes.into_iter().map(|paths| DupeSet { paths, kind: "remux", overlap: None }))
            .chain(smaller.into_iter().map(|paths| DupeSet { paths, kind: "smaller", overlap: None }))
            .chain(lookalikes.into_iter().map(|paths| DupeSet { paths, kind: "lookalike", overlap: None }))
            .chain(overlaps)
            .collect())
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MixRun {
    /// Clips on this PC that got the All audio track (their NAS copies follow)
    added_here: usize,
    failed_here: Vec<(String, String)>,
    /// The NAS app started on the clips only on the NAS
    nas_started: bool,
    nas_error: Option<String>,
}

/// Give older clips the All audio track: the ones on this PC here (their NAS copies
/// are updated by the sync, old versions kept in the NAS app's Trash), the ones only on
/// the NAS by the NAS app itself (no copying over the network). Only Hindsight's own
/// clips (library::needs_mix_track); Medal and OBS files are never touched.
#[tauri::command]
async fn add_mix_tracks(app: AppHandle) -> Result<MixRun, String> {
    if games::game_running() {
        return Err("Not while a game is running: try again after.".into());
    }
    let s = settings_of(&app);
    let a = app.clone();
    blocking(move || {
        let clips_dir = PathBuf::from(&s.clips_dir);
        let here: Vec<String> = library::scan_all(&clips_dir, &[], &[], &[], &s.nas_dir)
            .into_iter()
            .filter(|c| c.location == "local")
            .map(|c| c.path)
            .collect();
        let (mut added_here, mut failed_here) = (0, Vec::new());
        for (i, p) in here.iter().enumerate() {
            match library::add_mix_track(p) {
                Ok(true) => {
                    added_here += 1;
                    nas::edited(&s, std::path::Path::new(p), std::path::Path::new(p));
                }
                Ok(false) => {}
                Err(e) => failed_here.push((p.clone(), e)),
            }
            let _ = a.emit("mix-progress", (i + 1, here.len()));
        }
        // The NAS app does the rest, skipping the clips this PC just did (their copies come from here).
        let skip: Vec<String> = here.iter().filter_map(|p| library::rel_in(&clips_dir, p)).collect();
        let (nas_started, nas_error) = if s.nas_dir.is_empty() || s.nas_server.is_empty() {
            (false, None)
        } else {
            match nas::ask_app(&s.nas_server, "/api/mix-tracks", serde_json::json!({ "skip": skip })) {
                Ok(_) => (true, None),
                Err(e) => (false, Some(e)),
            }
        };
        let _ = a.emit("clips-changed", ());
        Ok(MixRun { added_here, failed_here, nas_started, nas_error })
    })
    .await
}

/// How far the NAS app has got adding All audio tracks (None if it can't be asked).
#[tauri::command]
async fn mix_tracks_status(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    let server = settings_of(&app).nas_server;
    blocking(move || Ok(nas::app_get(&server, "/api/mix-tracks").ok())).await
}

/// Where the app's player loads clips from (a local server that streams only
/// the bytes it asks for), or None to use the file protocol.
#[tauri::command]
fn media_base() -> Option<String> {
    media_server::base()
}

/// Use a picture as a game's logo, or `None` to go back to the automatic one.
#[tauri::command]
async fn set_game_logo(app: AppHandle, name: String, picture: Option<String>) -> Result<(), String> {
    blocking(move || game_icons::set_logo(&name, picture.as_deref().map(std::path::Path::new))).await?;
    let _ = app.emit("icons-changed", ());
    Ok(())
}

/// A game's logo (a picture you chose, Steam's, or its program's icon) as a file path, or None for a letter tile.
#[tauri::command]
async fn game_icon(app: AppHandle, name: String) -> Result<Option<String>, String> {
    let online = settings_of(&app).online_game_logos;
    blocking(move || Ok(game_icons::icon(&name, online).map(|p| p.to_string_lossy().into_owned()))).await
}

/// Steam games named like `term`, for naming a new game folder. Nothing is sent
/// unless Online game logos is on (the same setting that lets game names go to Steam).
#[tauri::command]
async fn search_games(app: AppHandle, term: String) -> Result<Vec<String>, String> {
    if !settings_of(&app).online_game_logos {
        return Ok(Vec::new());
    }
    blocking(move || game_icons::search_steam(&term)).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct GpuEncoders {
    gpu: String,
    /// "NVIDIA NVENC", "AMD AMF", "Intel Quick Sync", "Windows Media Foundation", "OpenH264 (CPU)"
    encoder: &'static str,
    /// Only NVIDIA has the native capture engine
    native: bool,
    /// "av1" | "hevc" | "h264" this GPU can encode
    supported: Vec<&'static str>,
    /// What "auto" records with
    auto: &'static str,
}

/// Which encoders this PC's GPU has (for the Encoder setting): NVIDIA, AMD, Intel or Windows'.
#[tauri::command]
async fn gpu_encoders() -> Result<GpuEncoders, String> {
    blocking(|| {
        let f = encoders::found();
        Ok(GpuEncoders {
            gpu: f.gpu.clone(),
            encoder: f.kind.label(),
            native: f.kind == encoders::Kind::Nvenc,
            supported: f.codecs.clone(),
            auto: encoders::effective("auto"),
        })
    })
    .await
}

#[tauri::command]
async fn export_audio(
    app: AppHandle,
    path: String,
    start: f64,
    end: f64,
    track: Option<usize>,
    label: String,
    audio: Option<audio_edit::AudioEdit>,
) -> Result<String, String> {
    let _editing = Editing::start()?;
    let audio = audio.unwrap_or_default();
    let out = blocking(move || library::export_audio(&path, start, end, track, &label, &audio)).await?;
    nas::audio_saved(&settings_of(&app).nas_dir, &out);
    // The Clips page lists MP3s too: it looks again.
    let _ = app.emit("clips-changed", ());
    Ok(out)
}

#[tauri::command]
async fn compress_clip(
    app: AppHandle,
    path: String,
    target_mb: u32,
    replace: bool,
    audio: Option<audio_edit::AudioEdit>,
    crop: Option<library::Crop>,
) -> Result<String, String> {
    let secs = duration_of(&path);
    let audio = audio.unwrap_or_default();
    edit(app, path, replace, secs, move |p| library::compress(p, target_mb, &audio, crop)).await
}

/// Open Explorer with the file selected (or the folder itself, for a folder).
#[cfg(windows)]
#[tauri::command]
fn reveal_file(path: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err("That file isn't there anymore.".into());
    }
    let mut cmd = std::process::Command::new("explorer");
    // Explorer wants exactly: /select,"C:\path with spaces\file.mkv"
    // (Rust's normal quoting wraps the whole thing, which Explorer ignores.)
    if p.is_dir() {
        cmd.raw_arg(format!("\"{path}\""));
    } else {
        cmd.raw_arg(format!("/select,\"{path}\""));
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Linux / macOS: Finder shows the file selected; on Linux its folder opens.
#[cfg(not(windows))]
#[tauri::command]
fn reveal_file(path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err("That file isn't there anymore.".into());
    }
    if cfg!(target_os = "macos") && !p.is_dir() {
        return std::process::Command::new("open").arg("-R").arg(p).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    open_folder(if p.is_dir() { p } else { p.parent().unwrap_or(p) })
}

/// A collection as a folder with only its clips, made or brought up to date.
#[tauri::command]
async fn collection_folder(app: AppHandle, id: String, name: String, keep: Vec<String>, paths: Vec<String>) -> Result<collection_folder::Opened, String> {
    let s = settings_of(&app);
    blocking(move || collection_folder::open(&s.clips_dir, &s.nas_dir, &id, &name, &keep, &paths)).await
}

/// Move clips to the Recycle Bin. Imported files stay listed so Undo brings them back.
#[tauri::command]
async fn delete_clips(app: AppHandle, paths: Vec<String>) -> Result<library::DeleteResult, String> {
    let s = settings_of(&app);
    let a = app.clone();
    let res = blocking(move || {
        // A clip in the NAS folder (only on the NAS) is deleted there; the rest go
        // to the Recycle Bin, and their NAS copies (same game folder and name) go too.
        // In batches of 20, with "delete-progress" (done, total) after each.
        let total = paths.len();
        let mut done = 0;
        let progress = |done: usize| {
            let _ = a.emit("delete-progress", (done, total));
        };
        progress(0);
        let (on_nas, here): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| nas::rel_on_nas(&s.nas_dir, p).is_some());
        let clips_dir = PathBuf::from(&s.clips_dir);
        let mut res = library::DeleteResult::default();
        for batch in here.chunks(20) {
            let part = library::delete_clips(batch, &clips_dir, &s.external_files, &s.linked_folders, &s.nas_dir);
            for p in &part.deleted {
                if let Some(rel) = library::rel_in(&clips_dir, p)
                    && let Err(e) = nas::delete_on_nas(&s.nas_dir, &s.nas_server, &rel)
                {
                    res.failed.push((p.clone(), format!("Deleted from this PC, but {e}")));
                }
            }
            res.deleted.extend(part.deleted);
            res.failed.extend(part.failed);
            done += batch.len();
            progress(done);
        }
        for p in on_nas {
            let rel = nas::rel_on_nas(&s.nas_dir, &p).unwrap_or_default();
            match nas::delete_on_nas(&s.nas_dir, &s.nas_server, &rel) {
                Ok(_) => res.deleted.push(p),
                Err(e) => res.failed.push((p, e)),
            }
            done += 1;
            progress(done);
        }
        for root in [&s.clips_dir, &s.nas_dir].into_iter().filter(|r| !r.is_empty() && !res.deleted.is_empty()) {
            collection_folder::forget(Path::new(root), &res.deleted);
        }
        // A game folder in the clips folder left with nothing in it goes too (the
        // dialog said so when every clip in it was picked).
        let mut dirs: Vec<PathBuf> = res.deleted.iter().filter_map(|p| Path::new(p).parent().map(Path::to_path_buf)).collect();
        dirs.sort();
        dirs.dedup();
        for d in dirs {
            if d.starts_with(&clips_dir) && !library::same_path(&d, &clips_dir) {
                let _ = std::fs::remove_dir(&d); // only succeeds when empty
            }
        }
        Ok(res)
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    Ok(res)
}

#[tauri::command]
async fn restore_clips(app: AppHandle, paths: Vec<String>) -> Result<usize, String> {
    let s = settings_of(&app);
    let n = blocking(move || {
        let (on_nas, here): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| nas::rel_on_nas(&s.nas_dir, p).is_some());
        let mut n = if here.is_empty() { 0 } else { library::restore_clips(&here)? };
        // Their NAS copies come back too.
        let clips_dir = PathBuf::from(&s.clips_dir);
        for p in &here {
            if let Some(rel) = library::rel_in(&clips_dir, p) {
                let _ = nas::undelete_on_nas(&s.nas_dir, &s.nas_server, &rel);
            }
        }
        for p in &on_nas {
            if nas::undelete_on_nas(&s.nas_dir, &s.nas_server, &nas::rel_on_nas(&s.nas_dir, p).unwrap_or_default())? {
                n += 1;
            }
        }
        Ok(n)
    })
    .await?;
    let _ = app.emit("clips-changed", ());
    Ok(n)
}

#[tauri::command]
fn add_external_files(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    let mut s = settings_of(&app);
    for p in paths {
        if !s.external_files.contains(&p) {
            s.external_files.push(p);
        }
    }
    set_settings(app, s)
}

#[tauri::command]
fn remove_external_file(app: AppHandle, path: String) -> Result<(), String> {
    let mut s = settings_of(&app);
    s.external_files.retain(|p| p != &path);
    set_settings(app, s)
}

#[tauri::command]
fn open_in_studio(app: AppHandle, path: String) {
    show_main(&app);
    let _ = app.emit_to("main", "open-in-studio", path);
    if let Some(f) = app.get_webview_window("flyout") {
        let _ = f.hide();
    }
}

/// Play the start-up animation? Yes only once, and only when this launch opens the window.
#[tauri::command]
fn take_intro() -> bool {
    INTRO.swap(false, std::sync::atomic::Ordering::SeqCst)
}

#[tauri::command]
fn show_main_window(app: AppHandle) {
    show_main(&app);
}

/// The page has drawn your clips: open the window if it's still waiting to (launch only).
#[tauri::command]
fn main_ready(app: AppHandle) {
    if MAIN_WAITING.swap(false, std::sync::atomic::Ordering::SeqCst) {
        show_main(&app);
    }
}


#[tauri::command]
fn get_update_state(app: AppHandle) -> updater::UpdateState {
    updater::state(&app)
}

#[tauri::command]
async fn check_for_updates(app: AppHandle) -> Result<Option<String>, String> {
    let auto = settings_of(&app).auto_update;
    updater::check(&app, auto).await
}

/// The blocked update's installer, shown selected in Explorer to run by hand.
#[tauri::command]
fn show_update_installer(app: AppHandle) -> Result<(), String> {
    let exe = updater::installer_copy(&app)?;
    crate::log!("[rewind] showing the update's installer to run by hand: {}", exe.display());
    reveal_file(exe.to_string_lossy().into_owned())
}

/// Download (if needed) and install now. Hindsight restarts on the new version.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    if !updater::has_ready_update(&app) {
        updater::check(&app, true).await?;
    }
    // A trim is saving: restart once it's done (and any that start meanwhile).
    loop {
        match updater::install(&app) {
            Err(e) if e == updater::TRIM_RUNNING => blocking(|| Ok(thread::sleep(Duration::from_millis(500)))).await?,
            r => return r,
        }
    }
}

#[tauri::command]
fn start_bench(app: AppHandle, options: bench::run::Options) -> Result<(), String> {
    bench::run::start(app, options)
}

#[tauri::command]
fn cancel_bench() {
    bench::run::cancel();
}

#[tauri::command]
fn bench_state() -> (bool, Option<bench::run::Report>, Vec<&'static str>) {
    (bench::run::is_running(), bench::run::last_report(), bench::run::installed())
}

/// The tray panel's page says how tall it needs to be (for its width).
#[tauri::command]
fn fit_flyout(app: AppHandle, ratio: f64) {
    if !ratio.is_finite() || !(0.2..=6.0).contains(&ratio) {
        return;
    }
    FLY.lock().unwrap_or_else(|e| e.into_inner()).ratio = ratio;
    if let Some(f) = app.get_webview_window("flyout") {
        // Hidden, it's laid out when it opens.
        if f.is_visible().unwrap_or(false) {
            lay_flyout(&f);
        }
    }
}

#[tauri::command]
fn hide_flyout(app: AppHandle) {
    if let Some(f) = app.get_webview_window("flyout") {
        let _ = f.hide();
    }
}

#[cfg(test)]
mod flyout_tests {
    use super::fly_place;

    #[test]
    fn the_tray_panel_stays_whole_on_the_screen() {
        // 1920x1080 with a 48 px taskbar along the bottom.
        let work = (0.0, 0.0, 1920.0, 1032.0);
        let (x, y, h) = fly_place((1700.0, 1060.0), (380.0, 480.0), work);
        assert_eq!((x, y, h), (1344.0, 544.0, 480.0), "above the taskbar");
        // Taller contents grow upwards: the bottom edge stays where it was.
        let (_, y2, h2) = fly_place((1700.0, 1060.0), (380.0, 520.0), work);
        assert_eq!(y2 + h2, y + h);
        // From the icons' pop-up, above the taskbar: above the click.
        assert_eq!(fly_place((1700.0, 950.0), (380.0, 480.0), work).1, 454.0);
        // A taskbar on top: below it.
        assert_eq!(fly_place((1700.0, 20.0), (380.0, 480.0), (0.0, 48.0, 1920.0, 1032.0)).1, 56.0);
        // A screen left of the main one, and one too short for it.
        assert_eq!(fly_place((-1900.0, 1060.0), (380.0, 480.0), (-1920.0, 0.0, 1920.0, 1032.0)).0, -1912.0);
        assert_eq!(fly_place((700.0, 390.0), (380.0, 480.0), (0.0, 0.0, 800.0, 360.0)), (344.0, 8.0, 344.0));
    }
}

#[cfg(test)]
mod upload_wait_tests {
    use super::*;

    #[test]
    fn an_upload_waits_for_a_save_over_the_clip_then_reads_the_new_file() {
        let d = std::env::temp_dir().join(format!("hs-upwait-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let clip = d.join("Clip.mp4");
        std::fs::write(&clip, vec![1u8; 1000]).unwrap();
        let path = clip.to_string_lossy().into_owned();

        // A settled clip goes straight through (after one half-second look).
        let t = Instant::now();
        assert_eq!(wait_until_settled(&path).unwrap().0, 1000);
        assert!(t.elapsed() < Duration::from_secs(3));

        // Being saved over: gone for a moment, then the new (smaller) file is there.
        // Marked with other slashes and case: still the same clip.
        let saving = Replacing::start(&path.replace('\\', "/").to_uppercase());
        assert!(being_replaced(&path));
        let (c, p2) = (clip.clone(), path.clone());
        let saver = thread::spawn(move || {
            std::fs::remove_file(&c).unwrap();
            thread::sleep(Duration::from_millis(600));
            std::fs::write(&c, vec![2u8; 400]).unwrap();
            drop(saving);
            p2
        });
        let got = wait_until_settled(&path).unwrap();
        saver.join().unwrap();
        assert_eq!(got.0, 400, "read the new file, not the old one or nothing");
        assert!(!being_replaced(&path));

        std::fs::remove_file(&clip).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    /// Every key Settings lets you pick on its own (BARE_KEY in SettingsView.tsx) is one
    /// the hotkey library understands, as Settings writes it.
    #[test]
    fn single_key_hotkeys_are_understood() {
        for k in ["Home", "End", "Insert", "PageUp", "PageDown", "Pause", "ScrollLock", "PrintScreen", "F8", "F13", "Ctrl+Home", "Alt+Shift+PageDown"] {
            assert!(tauri_plugin_global_shortcut::Shortcut::from_str(k).is_ok(), "{k}");
        }
    }

    #[test]
    fn clips_trimmed_apart_are_not_suggested_together() {
        let end = |cut, len, at: i64| super::ClipEnd { cut, len, end_ms: Some(at * 1000), parts: Vec::new() };
        let close = |a: &super::ClipEnd, b: &super::ClipEnd| super::still_close(Some(a), Some(b));
        let whole = end(Some(0.0), 0.0, 100);
        assert!(close(&whole, &end(Some(0.0), 0.0, 220)), "both as saved, however long the second is");
        assert!(close(&end(Some(5.0), 60.0, 100), &end(Some(0.0), 0.0, 220)));
        assert!(!close(&end(Some(40.0), 60.0, 100), &end(Some(0.0), 0.0, 220)), "the first one's end was cut");
        assert!(!close(&whole, &end(Some(0.0), 30.0, 220)), "the second one's start was cut");
        assert!(close(&whole, &end(Some(70.0), 45.0, 220)), "only its end was cut");
        assert!(super::still_close(None, None) && close(&end(None, 30.0, 100), &whole), "can't tell");
    }

    #[test]
    fn every_part_of_an_edit_keeps_its_time() {
        // A minute, then 20 s recorded five minutes later: combined, then cut across the join.
        let joined = [(1_000_000, 60.0), (1_360_000, 20.0)];
        assert_eq!(super::cut_parts(&joined, &[(50.0, 65.0)]), [(1_050_000, 10.0), (1_360_000, 5.0)]);
        assert_eq!(super::cut_parts(&joined, &[(70.0, 90.0), (0.0, 5.0)]), [(1_370_000, 10.0), (1_000_000, 5.0)], "in the order they're kept");
        assert_eq!(super::cut_parts(&joined, &[(60.0, 80.0)]), [(1_360_000, 20.0)]);
    }

    #[test]
    fn marks_go_with_the_clip_that_covers_them() {
        use std::time::{Duration, Instant};
        let asked = Instant::now() + Duration::from_secs(200);
        let at = |ago: u64| asked - Duration::from_secs(ago);
        let mut marks = vec![at(500), at(90), at(10), asked + Duration::from_secs(1)];
        let taken = super::take_marks(&mut marks, asked, 120);
        // 90 s and 10 s before the save (plus the second the save takes in after the key).
        assert_eq!(taken, vec![91.0, 11.0]);
        // Too old for any clip: gone. Pressed after the save started: kept for the next.
        assert_eq!(marks, vec![asked + Duration::from_secs(1)]);
    }

    /// Renders the tray icon with its live dot so it can be looked at.
    /// Input/output: raw 64x64 RGBA in %TEMP%.
    #[test]
    #[ignore]
    fn tray_dot_preview() {
        let dir = std::env::temp_dir();
        let px = std::fs::read(dir.join("rewind_icon.rgba")).unwrap();
        let base = tauri::image::Image::new_owned(px, 64, 64);
        let live = super::tray_icon(&base, true);
        std::fs::write(dir.join("rewind_icon_live.rgba"), live.rgba()).unwrap();
        let idle = super::tray_icon(&base, false);
        assert_eq!(idle.rgba(), base.rgba(), "no dot when idle");
    }
}

// ---------- app ----------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// The mouse wheel glides, as in Chrome, even when Windows has its animations off:
/// WebView2 follows that switch and otherwise jumps a whole notch in one frame. Not
/// when Animations is Off in Settings. Read at start, so a change there takes a
/// restart. Both windows share one WebView2, so they get the same flags.
/// The flags the windows were started with. Any window opened later (Medal sign-in)
/// must use the very same ones: WebView2 refuses a second window on the same web
/// profile with different flags ("The group or resource is not in the correct state").
static BROWSER_ARGS: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

fn smooth_scrolling(context: &mut tauri::Context<tauri::Wry>) {
    let file = std::env::var_os("APPDATA").map(|d| Path::new(&d).join(&context.config().identifier).join("settings.json"));
    // Read loosely (not settings::load, which backs up a file it can't parse).
    let saved = file
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let off = saved.is_some_and(|v| match v.get("animations").and_then(|a| a.as_str()).unwrap_or("") {
        "" => v.get("reduceMotion").and_then(|r| r.as_bool()).unwrap_or(false),
        a => a == "off",
    });
    if off {
        let _ = BROWSER_ARGS.set(None);
        return;
    }
    // Giving any flags drops Tauri's own (wry's defaults), so they come along.
    let args = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --enable-smooth-scrolling";
    let _ = BROWSER_ARGS.set(Some(args.to_string()));
    for w in &mut context.config_mut().app.windows {
        w.additional_browser_args = Some(args.to_string());
    }
}

pub fn run() {
    // Logged before anything else, so a start that fails (at sign-in especially) leaves a trace.
    startup::begin();
    // Release notes and other network requests can start as soon as the UI loads.
    // Install the TLS provider before any of them creates an HTTP client.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut context = tauri::generate_context!();
    smooth_scrolling(&mut context);
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A retry of a start at sign-in that found Hindsight running after all: nothing to do.
            if args.iter().any(|a| a.starts_with("--startup-retry=")) {
                return;
            }
            // `Rewind.exe --save-clip` etc. control the running copy; a plain launch shows it.
            if !control::handle_args(app, &args) {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    // The hotkey test is listening, or a key handed on came back.
                    if hotkey_check::swallow(shortcut) {
                        return;
                    }
                    let s = settings_of(app);
                    if !s.mark_hotkey.is_empty() && Shortcut::from_str(&s.mark_hotkey).ok().as_ref() == Some(shortcut) {
                        mark_now(app);
                    } else if s.recording_enabled && Shortcut::from_str(&s.record_hotkey).ok().as_ref() == Some(shortcut) {
                        in_background(app, |a| toggle_record_now(a).map(|_| ()));
                    } else if s.live_enabled && !s.stream_hotkey.is_empty() && Shortcut::from_str(&s.stream_hotkey).ok().as_ref() == Some(shortcut) {
                        in_background(app, toggle_stream_now);
                    } else {
                        in_background(app, |a| save_now(a, None).map(|_| ()));
                    }
                    // A key on its own (Home, F8…) still reaches the app you're in.
                    hotkey_check::hand_on(app, *shortcut);
                })
                .build(),
        )
        .setup(|app| {
            SAFE_START.store(shift_held(), std::sync::atomic::Ordering::Relaxed);
            let handle = app.handle().clone();
            ffmpeg::init(app.path().resource_dir().ok());
            if let Ok(d) = app.path().app_data_dir() {
                sound::set_dir(d.join("sounds"));
            }

            let cfg_dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&cfg_dir)?;
            let settings_path = cfg_dir.join("settings.json");
            encoders::init_playback(cfg_dir.join("playback.json"));
            let mut s = settings::load(&settings_path);
            apply_log(&handle, &s);
            pin_monitor(&mut s, None);
            audio::set_mic_gain_db(s.mic_gain_db);
            audio::set_mic_clean(&s.mic_clean);
            keys::set_on(s.extra(s.show_keys));
            native::window::set_game_only(s.record_game_only);
            native::away::set_on(s.hide_when_away);
            if s.clips_dir.is_empty() {
                let videos = app.path().video_dir().unwrap_or_else(|_| cfg_dir.clone());
                s.clips_dir = videos.join("Hindsight").to_string_lossy().into_owned();
            }
            let _ = std::fs::create_dir_all(&s.clips_dir);
            let _ = settings::save(&settings_path, &s);

            let local = app.path().app_local_data_dir()?;
            // Preview audio is cheap to rebuild; start each session clean.
            let _ = std::fs::remove_dir_all(local.join("preview"));
            let scratch_dir = local.join("scratch");
            let _ = std::fs::create_dir_all(&scratch_dir);
            let shared = Arc::new(Mutex::new(s.clone()));
            let engine = engine::Engine::start(shared.clone(), local.join("buffer"));
            app.manage(AppState {
                settings: shared,
                settings_path,
                engine,
                thumbs_dir: local.join("thumbs"),
                flyout_hidden_at: Mutex::new(Instant::now() - Duration::from_secs(5)),
                #[cfg(windows)]
                ai_gate: Mutex::new(montage_ai_job::Gate::new()),
            });

            // A recording interrupted by a crash or power cut is rebuilt from its pieces.
            {
                let (h, clips, scratch) = (handle.clone(), PathBuf::from(&s.clips_dir), scratch_dir);
                thread::spawn(move || {
                    for f in native::pipeline::recover_saves(&clips).into_iter().chain(engine::recover_recordings(&clips, &scratch)) {
                        let auto = Path::new(&f).parent().and_then(|d| d.file_name()).is_some_and(|d| d == autoclip::DIR);
                        let _ = if auto { h.emit("auto-clips-changed", ()) } else { h.emit("clip-saved", &f) };
                    }
                });
            }

            app.manage(updater::Updates::default());
            updater::start(handle.clone());
            nas::start(handle.clone());
            // Your Discord status (Settings → Sharing), counting the clips saved.
            {
                use tauri::Listener;
                handle.listen_any("clip-saved", |_| discord_rpc::clip_saved());
                let h = handle.clone();
                let h2 = h.clone();
                let h3 = h.clone();
                let h4 = h.clone();
                let h5 = h.clone();
                let h6 = h.clone();
                discord_rpc::start(move || settings_of(&h).discord_presence, move || Some(settings_of(&h4)).filter(|s| s.discord_listening).map(|s| discord_rpc::Pictures { online: s.discord_listening_covers, own: s.discord_listening_covers && s.discord_listening_own_covers }), move || settings_of(&h2).online_game_logos, move || discord_clip(&h3), move || {
                    let s = settings_of(&h5);
                    s.extra(s.discord_match_on)
                }, move || settings_of(&h6).discord_project);
            }
            // Remember the game you're playing, so a clip saved while tabbed out still goes to it.
            thread::spawn(|| loop {
                games::observe();
                thread::sleep(Duration::from_secs(2));
            });
            game_icons::init(handle.state::<AppState>().thumbs_dir.with_file_name("icons"));
            // Finding the game from the picture: only with the setting on and the model downloaded.
            if let Ok(ai) = handle.path().app_data_dir().map(|d| d.join("ai")) {
                game_detect::init(ai);
                let (d1, d2, d3, d4) = (handle.clone(), handle.clone(), handle.clone(), handle.clone());
                game_detect::start(
                    move || {
                        let s = settings_of(&d1);
                        (detect_library(&s), s.detect_folders.clone(), s.not_game_folders.clone())
                    },
                    move || settings_of(&d2).game_detect,
                    move || {
                        let st = d3.state::<AppState>();
                        games::game_running() || st.engine.is_recording() || engine::saves_in_progress() > 0 || bench::run::is_running()
                    },
                    move || {
                        let _ = d4.emit("detect-changed", ());
                    },
                );
            }
            // Clip details and thumbnails, ready before you scroll to them.
            if let Ok(file) = data_file(&handle, "probes.json") {
                prepare::init(file);
                {
                    let s = settings_of(&handle);
                    library::set_twin(&s.nas_dir, &s.clips_dir);
                    library::set_nas_app(&s.nas_dir, &s.nas_server);
                }
                let thumbs = handle.state::<AppState>().thumbs_dir.clone();
                let preview = thumbs.with_file_name("preview");
                let scrub_dir = handle.path().app_local_data_dir().map(|d| d.join("scrub")).ok();
                let (p1, p2, p3) = (handle.clone(), handle.clone(), handle.clone());
                prepare::start(
                    thumbs,
                    move || {
                        let s = settings_of(&p1);
                        let linked = linked_roots(&s);
                        library::scan_all(PathBuf::from(&s.clips_dir).as_path(), &s.external_files, &nas::listing(&s.nas_dir), &linked, &s.nas_dir)
                            .into_iter()
                            .map(|c| c.path)
                            .collect()
                    },
                    move || settings_of(&p2).prepare_thumbnails,
                    move || {
                        let st = p3.state::<AppState>();
                        games::game_running() || st.engine.is_recording() || engine::saves_in_progress() > 0 || bench::run::is_running()
                    },
                    move |p: &str| {
                        if let Ok(pr) = prepare::probe(p) {
                            let _ = audio_edit::waveforms(p, pr.audio_tracks.min(8), &preview);
                        }
                        let _ = library::preview_tracks(p, &preview);
                        // A clip the player can't show (HEVC without the extension): its H.264
                        // preview copy now, so it opens with its picture straight away.
                        if let Some(d) = &scrub_dir {
                            scrub::prepare_copy(d, p);
                        }
                    },
                );
            }
            // Clip health check: one clip at a time, only while the PC is free.
            if let Ok(cache) = data_file(&handle, "health.json") {
                let (h1, h2, h3, h4) = (handle.clone(), handle.clone(), handle.clone(), handle.clone());
                health::start(
                    cache,
                    move || {
                        let s = settings_of(&h1);
                        let linked = linked_roots(&s);
                        library::scan_all(PathBuf::from(&s.clips_dir).as_path(), &s.external_files, &[], &linked, &s.nas_dir)
                            .into_iter()
                            .map(|c| c.path)
                            .collect()
                    },
                    move || settings_of(&h2).health_check,
                    move || {
                        let st = h3.state::<AppState>();
                        games::foreground_game().is_some() || st.engine.is_recording() || engine::saves_in_progress() > 0 || bench::run::is_running()
                    },
                    move || {
                        let _ = h4.emit("clips-changed", ());
                    },
                );
            }
            control::start(handle.clone());
            media_server::start();
            session_end::start(handle.clone());

            apply_hotkeys(&handle, &s);
            camera::apply(&s);
            apply_autostart(&handle, s.launch_on_startup);

            // Tray icon: left click opens the flyout, right click shows the menu.
            let save = MenuItem::with_id(app, "save", "Save clip", true, None::<&str>)?;
            let record = MenuItem::with_id(app, "record", "Start / stop recording", true, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", "Open Hindsight", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "Pause / resume buffer", true, None::<&str>)?;
            let updates = MenuItem::with_id(app, "updates", "Check for updates", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Hindsight", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&save, &record, &open, &toggle, &sep, &updates, &quit])?;
            app.manage(TrayRecord { menu: menu.clone(), item: record.clone() });
            show_tray_record(&handle, s.recording_enabled);
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("app icon"))
                .tooltip("Hindsight")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "save" => in_background(app, |a| save_now(a, None).map(|_| ())),
                    "record" => in_background(app, |a| toggle_record_now(a).map(|_| ())),
                    "open" => show_main(app),
                    "toggle" => {
                        let mut s = settings_of(app);
                        s.buffer_enabled = !s.buffer_enabled;
                        let _ = set_settings(app.clone(), s);
                    }
                    "updates" => {
                        // Show Settings → App and check there; the result appears on that page.
                        show_main(app);
                        let _ = app.emit("show-view", "updates");
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let auto = settings_of(&app).auto_update;
                            let _ = updater::check(&app, auto).await;
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        position,
                        ..
                    } = e
                    {
                        toggle_flyout(tray.app_handle(), position);
                    }
                })
                .build(app)?;

            // Push engine status to both windows once a second, announce
            // recordings the engine finished on its own (e.g. low disk space),
            // and keep the tray icon's red dot in step with capture.
            let h = handle.clone();
            let base_icon = app.default_window_icon().cloned().expect("app icon").to_owned();
            thread::spawn(move || {
                let mut shown: Option<(bool, bool)> = None;
                loop {
                thread::sleep(Duration::from_secs(1));
                let engine = &h.state::<AppState>().engine;
                let st = engine.status();
                let state = (st.running, st.recording);
                if shown != Some(state) {
                    shown = Some(state);
                    if let Some(tray) = h.tray_by_id("main") {
                        let _ = tray.set_icon(Some(tray_icon(&base_icon, st.running)));
                        let tip = match state {
                            (_, true) => "Hindsight · Recording",
                            (true, false) => "Hindsight · Replay buffer on",
                            _ => "Hindsight · Paused",
                        };
                        let _ = tray.set_tooltip(Some(tip));
                    }
                }
                let (finished, err) = engine.take_finished_recordings();
                for f in finished {
                    let _ = h.emit("clip-saved", &f);
                }
                if let Some(e) = err {
                    let _ = h.emit("clip-error", e);
                    let _ = h.emit("recording-changed", false);
                }
                let _ = h.emit("engine-status", st);
                // Live: the numbers for the Live page and status bar, and any notice
                // (connection dropped, back live, stream ended) as a toast.
                let streamer = stream::streamer();
                for (err, text) in streamer.take_notices() {
                    let _ = h.emit(if err { "clip-error" } else { "stream-notice" }, text);
                }
                // A game the screen capture can't see (exclusive fullscreen).
                for text in native::watch::take_notices() {
                    let _ = h.emit("clip-error", text);
                }
                let _ = h.emit("stream-status", streamer.status());
                }
            });

            // League of Legends: who's in the game, and your kills for auto clips.
            let h = handle.clone();
            thread::spawn(move || {
                thread::sleep(league_live::EVERY);
                follow_league(&h)
            });
            let h = handle.clone();
            thread::spawn(move || follow_tft(&h));
            // Siege results, before Siege clears its old replays away (never while a game runs).
            let h = handle.clone();
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(10 * 60));
                    if settings_of(&h).streamers
                        && streamers::waiting_for().is_none()
                        && let Ok(dir) = data_file(&h, "")
                    {
                        let replays = siege_replay::saved(&siege_replay::replay_dirs());
                        siege_replay::keep_outcomes(&dir, &replays, chrono::Utc::now().timestamp_millis(), || streamers::waiting_for().is_some());
                        streamers::keep_siege_boards(&dir, &replays, || streamers::waiting_for().is_some());
                    }
                }
            });
            let h = handle.clone();
            thread::spawn(move || follow_cs2(&h));
            let h = handle.clone();
            thread::spawn(move || follow_siege(&h));
            let h = handle.clone();
            thread::spawn(move || follow_fortnite(&h));
            let h = handle.clone();
            thread::spawn(move || tidy_auto_clips(&h));

            // Siege: every operator's icon ahead of time (once a week, never during a game),
            // so a clip's lobby shows them straight away instead of letters.
            let h = handle.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(90));
                loop {
                    let wanted = h.state::<AppState>().settings.lock().unwrap_or_else(|e| e.into_inner()).streamers;
                    if wanted
                        && !siege_replay::replay_dirs().is_empty()
                        && let Ok(dir) = h.path().app_local_data_dir().map(|d| d.join("agent_icons"))
                    {
                        let n = agent_icons::preload_siege(&dir);
                        if n > 0 {
                            crate::log!("[rewind] Siege operator icons ready: {n}");
                        }
                    }
                    thread::sleep(Duration::from_secs(600));
                }
            });

            // Launched by a command (e.g. Stream Deck) while not running: start
            // quietly in the tray. There's nothing buffered yet to save.
            let by_command = std::env::args().any(|a| a.starts_with("--") && a != "--minimized" && !a.starts_with("--startup-retry="));
            let minimized = by_command || (std::env::args().any(|a| a == "--minimized") && s.start_minimized);
            if !minimized {
                INTRO.store(true, std::sync::atomic::Ordering::SeqCst);
                MAIN_WAITING.store(true, std::sync::atomic::Ordering::SeqCst);
                let h = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    if MAIN_WAITING.swap(false, std::sync::atomic::Ordering::SeqCst) {
                        show_main(&h);
                    }
                });
            }
            startup::ready();
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                // Closing the window keeps Hindsight running in the tray.
                api.prevent_close();
                let _ = window.emit("main-hidden", ());
                let _ = window.hide();
            }
            ("main", WindowEvent::Resized(_)) => {
                if window.is_minimized().unwrap_or(false) {
                    let _ = window.emit("main-hidden", ());
                }
            }
            ("flyout", WindowEvent::Focused(false)) => {
                let _ = window.hide();
                *window.app_handle().state::<AppState>().flyout_hidden_at.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            cfa_status,
            clip_moments,
            clip_kills,
            siege_aim,
            clip_keys,
            preview_save_sound,
            save_sound_peaks,
            preview_save_sound_part,
            add_save_sound,
            own_save_sounds,
            remove_save_sound,
            allow_cfa,
            #[cfg(windows)]
            montage_ai::montage_prompt,
            #[cfg(windows)]
            montage_ai::cancel_montage_prompt,
            #[cfg(windows)]
            montage_ai::montage_ai_ready,
            #[cfg(windows)]
            montage_ai::setup_montage_ai,
            #[cfg(windows)]
            montage_ai::configure_montage_ai,
            #[cfg(windows)]
            montage_highlights::montage_highlights,
            #[cfg(windows)]
            montage_highlights::montage_vision_ready,
            #[cfg(windows)]
            montage_ai::setup_montage_vision,
            find_game_in_folder,
            checks_state,
            start_checks,
            stop_checks,
move_anyway,
move_status,
stop_move,
smooth_copy,
            timeline_frames,
get_settings,
            set_settings,
            screen_preview,
            screen_frame,
            capture_windows,
            capture_window,
            select_capture_window,
            list_cameras,
            camera_preview,
            hover_play,
            camera_note,
            nas_check,
            nas_confirm,
            nas_pair,
            nas_sign_in,
            nas_open_share,
            nas_saved_login,
            nas_forget_login,
            get_status,
            restart_capture,
            report_playback,
            list_monitors,
            list_audio_inputs,
            save_clip,
            auto_clips,
            keep_auto_clip,
            delete_auto_clips,
            toggle_recording,
            hotkey_problems,
            hotkey_check::hotkey_clashes,
            hotkey_check::hotkey_test,
            list_clips,
            probe_file,
            known_lengths,
            whole_saves,
            search_games,
            thumbnail,
            thumbnail_sharp,
            preview_audio,
            clean_track,
            remux_mp4,
            trim_clip,
            cut_clip,
            make_short,
            clip_waveforms,
            song_tempo,
            export_h264,
            export_audio,
            list_audio,
            clip_continues,
            safe_start,
            read_theme,
            export_theme,
            gpu_encoders,
            game_icon,
            set_game_logo,
            media_base,
            old_folders,
            remove_old_folder,
            add_mix_tracks,
            mix_tracks_status,
            find_duplicates,
            detect_status,
            detect_install,
            game_suggestions,
            apply_game_sort,
            check_game_folder,
            scan_game_folder,
            cancel_folder_scan,
            move_to_folder,
            rename_clip,
            preview_file_name,
            dismiss_game_suggestions,
            run_diagnostics,
            free_local_copy,
            render_montage,
            cancel_montage,
            edited_clips,
            clip_end,
            known_trim_matches,
            trim_start,
            frozen_clips,
            replay_match,
            replay_combine,
            join_overlap,
            combine_clips,
            cant_combine,
            match_trims,
            system_accent,
            compress_clip,
            reveal_file,
            collection_folder,
            delete_clips,
            restore_clips,
            add_external_files,
            remove_external_file,
            open_in_studio,
            show_main_window,
            main_ready,
            take_intro,
            hide_flyout,
            fit_flyout,
            get_update_state,
            check_for_updates,
            install_update,
            show_update_installer,
            hold_updates,
            get_nas_state,
            sync_nas_now,
            stop_nas_sync,
            recorder_clip_folders,
            upload_clip,
            log_ui,
            open_log_folder,
            upload_history,
            copy_text,
            set_secret,
            secrets_set,
            streamers_for_clip,
            deadlock_for_clip,
            streamer_badges,
            valorant_stats,
            match_stats,
            match_board,
            streamers_refresh,
            twitch_sign_in,
            siege_replays,
            league_games,
            streamer_link,
            agent_icons,
            streamer_dismiss,
            streamer_links,
            twitch_sign_in_poll,
            medal_sign_in,
            medal_account,
            medal_sign_out,
            medal_clips,
            medal_import,
            medal_stop,
            medal_pending,
            medal_clear_pending,
            discord_window,
            discord_presence_available,
            stream_status,
            stream_start,
            stream_stop,
            stream_set_mic,
            stream_test,
            clipboard_text,
            check_sharing,
            clip_health,
            health_progress,
            rescue_clip,
            heal_clip,
            repair_clip,
            plan_move_into_rewind,
            move_into_rewind,
            last_move,
            undo_last_move,
            similar_game_folders,
            find_clip_folders,
            shrink_clip,
            plan_import,
            import_folder,
            merge_game_folders,
            keep_folders_separate,
            start_bench,
            cancel_bench,
            bench_state,
        ])
        .build(context);
    let app = match built {
        Ok(app) => app,
        Err(e) => {
            startup::note(&format!("couldn't start: {e}"));
            startup::try_again();
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
            if let RunEvent::Exit = event {
                #[cfg(windows)]
                { let _ = app.state::<AppState>().ai_gate.lock().unwrap_or_else(|e| e.into_inner()).finish(); }
                // A downloaded update installs on quit (after the engine stops).
                if !session_end::without_update() && settings_of(app).auto_update && updater::has_ready_update(app) && !updater::ready_is_blocked(app) {
                    let _ = updater::install(app);
                }
                // Ends a live stream cleanly, and finishes an active recording, before quitting.
                stream::streamer().stop();
                app.state::<AppState>().engine.shutdown();
                startup::clean_exit();
            }
        });
}

#[cfg(test)]
mod update_waits_for_trims_tests {
    use super::*;

    #[test]
    fn a_trims_end_is_known_only_for_that_trim() {
        let ends = std::collections::HashMap::from([
            ("a 12-24-2026 (trim)".to_string(), ClipEnd { cut: Some(12.0), len: 30.0, end_ms: None, parts: Vec::new() }),
            ("b".to_string(), ClipEnd { cut: None, len: 20.0, end_ms: None, parts: Vec::new() }),
        ]);
        assert_eq!(end_in(&ends, true, r"C:\x\A 12-24-2026 (trim).mkv", 30.1), Some(12.0));
        assert_eq!(end_in(&ends, true, "//nas/clips/a 12-24-2026 (trim).mp4", 30.0), Some(12.0), "moved or converted");
        assert_eq!(end_in(&ends, true, "a 12-24-2026 (trim).mkv", 120.0), Some(0.0), "the original put back");
        assert_eq!(end_in(&ends, true, "b.mkv", 20.0), None, "cut inside");
        assert_eq!(end_in(&ends, false, "never edited.mkv", 20.0), Some(0.0));
        assert_eq!(end_in(&ends, true, "edited before ends were noted.mkv", 20.0), None, "not guessed");
        assert_eq!(end_in(&ends, true, "a 12-24-2026 (trim).mkv", 10.0), None, "cut again, where isn't known");
    }

    #[test]
    fn an_older_clips_end_is_in_the_log() {
        let log = "2026-12-25 06:00:00.000 [rewind] saving the last 130 s took 9.0 s\n\
            2026-12-25 06:57:33.813 [rewind] clip saved: \"Valorant 12-25-2026 6-57-31 AM.mkv\" (130 s, x)\n\
            2026-12-25 06:57:33.814 [rewind] saving the last 130 s took 2.7 s\n\
            2026-12-25 07:37:17.290 [rewind] clip saved: \"Valorant 12-25-2026 7-37-14 AM.mkv\" (130 s, x)\n";
        let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap().and_hms_milli_opt(6, 57, 31, 114).unwrap().and_local_timezone(chrono::Local).unwrap().timestamp_millis();
        assert_eq!(end_in_log(log, "valorant 12-25-2026 6-57-31 am"), Some(at + SAVE_WAIT_MS));
        assert_eq!(end_in_log(log, "valorant 12-25-2026 7-37-14 am"), None, "the log stops there");
        assert_eq!(end_in_log(log, "valorant 12-25-2026 6-57-31 am (trim)"), None);
    }

    #[test]
    fn an_update_never_installs_mid_trim_and_no_trim_starts_mid_update() {
        let trim = Editing::start().unwrap();
        assert_eq!(edits_running(), 1);
        assert!(!begin_update_install(), "a trim is running");
        drop(trim);
        assert!(begin_update_install(), "nothing running now");
        assert!(Editing::start().is_err(), "no trim starts while the update installs");
        update_install_failed();
        let again = Editing::start();
        assert!(again.is_ok(), "the install didn't happen: trims work again");
        drop(again);
        assert_eq!(edits_running(), 0);
    }
}

#[cfg(test)]
mod cut_something_tests {
    use super::cut_something;

    #[test]
    fn only_an_edit_that_cut_takes_a_clip_off_to_trim() {
        assert!(cut_something(Some(40.0), Some(120.0)), "a trim");
        assert!(!cut_something(Some(120.0), Some(120.0)), "a shrink or convert of the whole clip");
        assert!(!cut_something(Some(119.6), Some(120.0)), "the sound alone, ends rounded");
        assert!(cut_something(Some(60.0), None), "length unknown: as before");
        assert!(cut_something(None, Some(120.0)));
    }
}
