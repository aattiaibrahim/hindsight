//! Clip library: listing files, probing, thumbnails, and per-file tools
//! (remux, trim, export, compress). Originals are never modified.

use crate::ffmpeg::OutputTied;
use crate::audio_edit::AudioEdit;
use crate::ffmpeg;
use serde::Serialize;
use serde_json::Value;
use std::collections::hash_map::DefaultHasher;
use std::ffi::OsString;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const VIDEO_EXT: &[&str] = &["mkv", "mp4", "mov", "webm", "m4v", "avi", "ts", "flv"];

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ClipFile {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub size: u64,
    pub modified: i64,
    pub external: bool,
    /// "local" (this PC), "nas" (only on the NAS) or "linked" (another recorder's folder)
    pub location: &'static str,
    /// A local clip that's also safely on the NAS
    pub on_nas: bool,
    /// Where it came from, for a badge: "" (Hindsight), "NAS", "Medal", "OBS", "NVIDIA" or a folder name
    pub source: String,
}

/// Another recorder's folder shown in the library in place.
pub struct LinkedRoot {
    pub path: PathBuf,
    pub label: String,
}

#[derive(Serialize, serde::Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub duration: f64,
    pub codec: String,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub audio_tracks: u32,
    pub container: String,
    /// Combined from several clips: where each one after the first starts (seconds)
    #[serde(default)]
    pub joins: Vec<f64>,
}

/// Medal can save each clip's sound as extra files next to it:
/// "MedalTVValorant20250914010640_Game.mp4" and "â€¦_Mic.mp4" beside
/// "MedalTVValorant20250914010640.mp4". They're sound only, part of that clip,
/// not clips of their own.
pub(crate) fn is_sidecar(p: &Path) -> bool {
    let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else { return false };
    let Some(main) = ["_Game", "_Mic", "_Desktop", "_Voice"].iter().find_map(|s| stem.strip_suffix(s)) else { return false };
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    p.with_file_name(format!("{main}.{ext}")).is_file()
}

pub(crate) fn is_video(p: &Path) -> bool {
    // ".name.part.mkv": an edit still being written (see `part_of`), not a clip yet.
    if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
        return false;
    }
    let Some(ext) = p.extension().map(|e| e.to_string_lossy().to_lowercase()) else { return false };
    if !VIDEO_EXT.contains(&ext.as_str()) {
        return false;
    }
    // ".ts" is also TypeScript (a code folder like Hindsight's own src looked like 13
    // clips): only a real MPEG transport stream counts.
    ext != "ts" || is_mpeg_ts(p)
}

/// An MPEG transport stream: 188-byte packets, each starting with the sync byte 0x47.
fn is_mpeg_ts(p: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 189];
    fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && b[0] == 0x47 && b[188] == 0x47
}

/// Where an edit is written until it's finished: a hidden ".name.part.ext" next
/// to its final name, so the library never shows a half-written file (it used
/// to appear as a 0:00 clip while saving).
fn part_of(out: &Path) -> PathBuf {
    let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = out.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    out.with_file_name(format!(".{stem}.part.{ext}"))
}

/// Make sure a file's contents are on the disk, not only in Windows' write cache.
/// Done before a file gets its real name: otherwise a power cut a moment after
/// the rename can leave the name pointing at a file that was never fully written
/// (Windows journals the rename, not the data).
pub(crate) fn flush_to_disk(p: &Path) -> Result<(), String> {
    fs::OpenOptions::new().write(true).open(p).and_then(|f| f.sync_all()).map_err(|e| format!("couldn't write it to the disk ({e})"))
}

/// Move a finished edit from its hidden name to its real one.
fn publish(part: &Path, out: &Path) -> Result<String, String> {
    if fs::metadata(part).map(|m| m.len()).unwrap_or(0) == 0 {
        let _ = fs::remove_file(part);
        return Err("The edit came out empty, so nothing was saved.".into());
    }
    if let Err(e) = flush_to_disk(part) {
        let _ = fs::remove_file(part);
        return Err(format!("Couldn't save the edit: {e}"));
    }
    fs::rename(part, out).map_err(|e| {
        let _ = fs::remove_file(part);
        crate::ffmpeg::explain_own_block(format!("Couldn't save the edit: {e}"))
    })?;
    Ok(out.to_string_lossy().into_owned())
}

fn clip_file(p: &Path, folder: String, external: bool) -> Option<ClipFile> {
    let meta = fs::metadata(p).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Some(ClipFile {
        path: p.to_string_lossy().into_owned(),
        name: p.file_stem()?.to_string_lossy().into_owned(),
        folder,
        size: meta.len(),
        modified,
        external,
        location: "local",
        on_nas: false,
        source: String::new(),
    })
}

/// Folders inside another recorder's folder that hold no clips.
fn skip_dir(name: &str) -> bool {
    name.starts_with('.') || name.to_lowercase().contains("thumbnail") || name.eq_ignore_ascii_case("cache")
}

/// Videos up to three folders deep (Medal: Clips/<Game>/; NVIDIA: <Game>/; OBS: flat).
/// The group is the folder a file sits in, or the recorder's name for files at the top.
pub(crate) fn scan_linked(root: &LinkedRoot, avoid: &[PathBuf], out: &mut Vec<ClipFile>) {
    fn walk(dir: &Path, depth: u32, root: &LinkedRoot, avoid: &[PathBuf], out: &mut Vec<ClipFile>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if depth < 3 && !skip_dir(&name) && !avoid.iter().any(|a| same_path(a, &p)) {
                    walk(&p, depth + 1, root, avoid, out);
                }
            } else if is_video(&p) && !is_sidecar(&p) {
                let group = if depth == 0 { root.label.clone() } else { dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() };
                if let Some(mut c) = clip_file(&p, group, true) {
                    c.location = "linked";
                    c.source = root.label.clone();
                    out.push(c);
                }
            }
        }
    }
    walk(&root.path, 0, root, avoid, out);
}

/// A folder path written one way: backslashes, no doubled ones (OBS's settings
/// store `C:\\Users\\...`, which Windows opens fine but which looked like another
/// folder here, so its clips were listed twice), and no slash at the end.
/// A network path keeps its leading `\\`; a drive root keeps its `\`.
pub(crate) fn tidy_path(p: &str) -> String {
    let p = p.trim().replace('/', "\\");
    let unc = p.starts_with("\\\\");
    let mut out = String::with_capacity(p.len());
    for c in p.chars() {
        if c == '\\' && out.ends_with('\\') {
            continue;
        }
        out.push(c);
    }
    if unc {
        out.insert(0, '\\');
    }
    while out.len() > 1 && out.ends_with('\\') && !out.ends_with(":\\") && !(unc && out.len() <= 2) {
        out.pop();
    }
    if out.ends_with(':') {
        out.push('\\');
    }
    out
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| tidy_path(&p.to_string_lossy()).trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// The whole library: this PC's clips, clips only on the NAS (e.g. from other
/// PCs), other recorders' folders, and files opened from elsewhere.
pub fn scan_all(clips_dir: &Path, external: &[String], nas: &[crate::nas::NasFile], linked: &[LinkedRoot], nas_dir: &str) -> Vec<ClipFile> {
    let mut out = scan(clips_dir, external);
    let key = |s: &str| s.replace('\\', "/").to_lowercase();
    let local_rels: std::collections::HashMap<String, usize> = out
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.external)
        .filter_map(|(i, c)| Path::new(&c.path).strip_prefix(clips_dir).ok().map(|r| (key(&r.to_string_lossy()), i)))
        .collect();
    for f in nas {
        match local_rels.get(&key(&f.rel)) {
            Some(&i) => out[i].on_nas = true,
            None => {
                if let Some(mut c) = clip_file(&f.path, f.folder.clone(), false) {
                    c.location = "nas";
                    c.source = "NAS".into();
                    out.push(c);
                }
            }
        }
    }
    let mut avoid = vec![clips_dir.to_path_buf()];
    if !nas_dir.is_empty() {
        avoid.push(PathBuf::from(nas_dir));
    }
    avoid.extend(linked.iter().map(|l| l.path.clone()));
    let key = |p: &str| tidy_path(p).to_lowercase();
    let mut seen: std::collections::HashSet<String> = out.iter().map(|c| key(&c.path)).collect();
    for root in linked {
        let mut found = Vec::new();
        let others: Vec<PathBuf> = avoid.iter().filter(|a| !same_path(a, &root.path)).cloned().collect();
        scan_linked(root, &others, &mut found);
        out.extend(found.into_iter().filter(|c| seen.insert(key(&c.path))));
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

/// An MP3 made with Studio's "Audio only", saved next to its clip (not a hidden
/// ".name.part.mp3" still being written).
pub(crate) fn is_saved_audio(p: &Path) -> bool {
    !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) && ext_of(p) == "mp3"
}

/// The MP3s in the clips folder, found the way `scan` finds clips (game folders up to
/// three deep). Kept apart from the clip list: only the Clips page shows them, so
/// To trim, Cleanup, the NAS copying and the health check never see them.
/// `nas`: the ones saved next to a clip that's only on the NAS.
pub fn scan_audio(clips_dir: &Path, external: &[String], nas: &[crate::nas::NasFile]) -> Vec<ClipFile> {
    fn walk(dir: &Path, folder: &str, depth: u32, out: &mut Vec<ClipFile>) {
        let Ok(inner) = fs::read_dir(dir) else { return };
        for f in inner.flatten() {
            let fp = f.path();
            if f.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if fp.is_dir() {
                if depth < 3 {
                    walk(&fp, folder, depth + 1, out);
                }
            } else if is_saved_audio(&fp) {
                out.extend(clip_file(&fp, folder.to_string(), false));
            }
        }
    }
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(clips_dir) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !name.starts_with('.') {
                walk(&p, &name, 1, &mut out);
            }
        } else if is_saved_audio(&p) {
            out.extend(clip_file(&p, "Other".into(), false));
        }
    }
    for f in nas {
        out.extend(clip_file(&f.path, f.folder.clone(), false).map(|c| ClipFile { location: "nas", source: "NAS".into(), ..c }));
    }
    // MP3s opened from elsewhere ("Open any video…").
    for ext in external {
        let p = Path::new(ext);
        if !p.starts_with(clips_dir) && is_saved_audio(p) {
            out.extend(clip_file(p, "Imported".into(), true));
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

/// Clips folder (and one level of game subfolders) plus files opened from elsewhere.
pub fn scan(clips_dir: &Path, external: &[String]) -> Vec<ClipFile> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(clips_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                let folder = e.file_name().to_string_lossy().into_owned();
                if folder.starts_with('.') {
                    continue; // in-progress recordings and other hidden folders
                }
                // Folders of clips inside a game's folder count as that game's (up to three deep).
                fn walk(dir: &Path, folder: &str, depth: u32, out: &mut Vec<ClipFile>) {
                    let Ok(inner) = fs::read_dir(dir) else { return };
                    for f in inner.flatten() {
                        let fp = f.path();
                        if f.file_name().to_string_lossy().starts_with('.') {
                            continue;
                        }
                        if fp.is_dir() {
                            if depth < 3 {
                                walk(&fp, folder, depth + 1, out);
                            }
                        } else if is_video(&fp) && !is_sidecar(&fp) {
                            out.extend(clip_file(&fp, folder.to_string(), false));
                        }
                    }
                }
                walk(&p, &folder, 1, &mut out);
            } else if is_video(&p) && !is_sidecar(&p) {
                out.extend(clip_file(&p, "Other".into(), false));
            }
        }
    }
    for ext in external {
        let p = Path::new(ext);
        // MP3s you opened are on the audio list (scan_audio), not with the clips.
        if p.starts_with(clips_dir) || is_saved_audio(p) {
            continue;
        }
        out.extend(clip_file(p, "Imported".into(), true));
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

fn parse_rate(r: &str) -> f64 {
    match r.split_once('/') {
        Some((n, d)) => {
            let (n, d) = (n.parse::<f64>().unwrap_or(0.0), d.parse::<f64>().unwrap_or(0.0));
            if d > 0.0 { n / d } else { 0.0 }
        }
        None => r.parse().unwrap_or(0.0),
    }
}

pub fn probe(path: &str) -> Result<Probe, String> {
    let mut args = ffmpeg::args(&[
        "-v",
        "error",
        "-show_entries",
        "format=duration,format_name:format_tags=HINDSIGHT_JOINS:stream=codec_type,codec_name,width,height,avg_frame_rate",
        "-of",
        "json",
    ]);
    args.push(path.into());
    let json: Value = serde_json::from_str(&ffmpeg::run_limited("ffprobe", &args, Some(std::time::Duration::from_secs(45)))?).map_err(|e| e.to_string())?;
    let duration = json["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    let mut p = Probe {
        duration,
        joins: crate::autoclip::parse_kills(json["format"]["tags"][JOINS_TAG].as_str().unwrap_or(""), duration),
        container: json["format"]["format_name"].as_str().unwrap_or("").to_string(),
        ..Default::default()
    };
    for s in json["streams"].as_array().into_iter().flatten() {
        match s["codec_type"].as_str() {
            Some("video") if p.codec.is_empty() => {
                p.codec = s["codec_name"].as_str().unwrap_or("").to_string();
                p.width = s["width"].as_i64().unwrap_or(0);
                p.height = s["height"].as_i64().unwrap_or(0);
                p.fps = parse_rate(s["avg_frame_rate"].as_str().unwrap_or("0"));
            }
            Some("audio") => p.audio_tracks += 1,
            _ => {}
        }
    }
    Ok(p)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTrack {
    /// Audio track number in the file (1 = second track; 0 plays in the video itself)
    pub index: u32,
    pub title: String,
    pub path: String,
}

/// The video player only plays a file's first audio track. Every other track
/// (e.g. the mic) is pulled out into its own small audio file so Studio can
/// play it alongside, in sync. Copied without re-encoding when possible.
pub fn preview_tracks(path: &str, cache: &Path) -> Result<Vec<PreviewTrack>, String> {
    let mut args = ffmpeg::args(&["-v", "error", "-select_streams", "a", "-show_entries", "stream=codec_name:stream_tags=title,name", "-of", "json"]);
    args.push(path.into());
    let json: Value = serde_json::from_str(&ffmpeg::run("ffprobe", &args)?).map_err(|e| e.to_string())?;
    let streams = json["streams"].as_array().cloned().unwrap_or_default();
    let key = preview_key(path)?;
    fs::create_dir_all(cache).map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for (i, s) in streams.iter().enumerate().skip(1) {
        let title = s["tags"]["title"].as_str().or(s["tags"]["name"].as_str()).map(str::to_string).unwrap_or_else(|| {
            if i == 1 { "Microphone".into() } else { format!("Track {}", i + 1) }
        });
        let file = cache.join(format!("{key}_a{i}.m4a"));
        if !file.exists() {
            let codec = s["codec_name"].as_str().unwrap_or("");
            let tmp = cache.join(format!("{key}_a{i}.part.m4a"));
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
            a.push(path.into());
            a.extend(ffmpeg::args(&["-map", &format!("0:a:{i}"), "-vn"]));
            if codec == "aac" {
                a.extend(ffmpeg::args(&["-c:a", "copy"]));
            } else {
                a.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "160k"]));
            }
            a.extend(ffmpeg::args(&["-movflags", "+faststart"]));
            a.push(tmp.clone().into());
            ffmpeg::run("ffmpeg", &a)?;
            flush_to_disk(&tmp)?;
            fs::rename(&tmp, &file).map_err(|e| e.to_string())?;
        }
        out.push(PreviewTrack { index: i as u32, title, path: file.to_string_lossy().into_owned() });
    }
    Ok(out)
}

/// Names a clip's preview files: another file, or a changed one, gets its own.
fn preview_key(path: &str) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    Ok(format!("{:016x}", h.finish()))
}

/// One track without its background noise, for Studio to play: what a save would give it.
pub fn clean_track(path: &str, track: u32, cache: &Path) -> Result<PathBuf, String> {
    let key = preview_key(path)?;
    fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let file = cache.join(format!("{key}_a{track}_clean.m4a"));
    if !file.exists() {
        let tmp = cache.join(format!("{key}_a{track}_clean.part.m4a"));
        let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
        a.push(path.into());
        a.extend(ffmpeg::args(&["-map", &format!("0:a:{track}"), "-vn", "-af", crate::audio_edit::clean_filter(true), "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]));
        a.push(tmp.clone().into());
        ffmpeg::run("ffmpeg", &a)?;
        flush_to_disk(&tmp)?;
        fs::rename(&tmp, &file).map_err(|e| e.to_string())?;
    }
    Ok(file)
}

/// The first audio track's title (what plays inside the video element).
/// Names other recorders give a track that's every other track already mixed
/// together (Medal's "All Audio", OBS-style "Mix"). Mixing it in again with
/// the separate tracks plays the game and mic twice.
const MIX_NAMES: [&str; 10] = ["all audio", "all", "mix", "mixed", "master", "combined", "everything", "full mix", "main mix", "stereo mix"];

/// The name of the first track in Hindsight's clips: every other track mixed, for players
/// that only play the first one. One of MIX_NAMES, so Hindsight leaves it out of its own mixes.
pub const MIX_TITLE: &str = "All audio";

/// Rebuild a clip's mix track from its other tracks, in place (the file is checked
/// before it replaces the old one). For a save that changed the audio (a muted
/// stretch, a track turned down): the separate tracks have the change, and the mix
/// other players hear must too. Nothing to do for a clip without a mix track.
pub fn refresh_mix_track(path: &str) -> Result<(), String> {
    let titles = track_titles(path);
    let Some(mix) = mix_copy(&titles) else { return Ok(()) };
    let others: Vec<usize> = (0..titles.len()).filter(|i| *i != mix).collect();
    write_with_mix(path, &titles, &others).map_err(|e| format!("Saved, but couldn't update the All audio track: {e}"))
}

/// Hindsight's own names for a clip's tracks (only these clips get a mix track added:
/// OBS's unnamed tracks often start with a mix already, and Medal has its own).
const OWN_TRACKS: [&str; 3] = ["desktop audio", "microphone", "discord audio"];

/// Does this clip (by its track names) need an All audio track added?
pub fn needs_mix_track(titles: &[String]) -> bool {
    titles.len() >= 2 && titles.iter().all(|t| OWN_TRACKS.contains(&t.trim().to_lowercase().as_str()))
}

/// Give an older Hindsight clip its All audio track, in place, keeping its date.
/// Ok(false) when it doesn't need one. The video and the separate tracks are copied untouched.
pub fn add_mix_track(path: &str) -> Result<bool, String> {
    let titles = track_titles(path);
    if !needs_mix_track(&titles) {
        return Ok(false);
    }
    let dates = dates_of(Path::new(path));
    let all: Vec<usize> = (0..titles.len()).collect();
    write_with_mix(path, &titles, &all)?;
    if let Some(d) = dates {
        set_dates(Path::new(path), d);
    }
    Ok(true)
}

/// Rewrite `path` as: video, then a mix of `others` (titled All audio), then `others`
/// themselves, copied. Checked (same length, every track there) before it replaces the file.
fn write_with_mix(path: &str, titles: &[String], others: &[usize]) -> Result<(), String> {
    let file = Path::new(path);
    let tmp = file.with_file_name(format!(".{}.mix{}", file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), PART_EXT_SUFFIX));
    let ins: String = others.iter().map(|i| format!("[0:a:{i}]aresample=48000,aformat=channel_layouts=stereo[m{i}];")).collect();
    let refs: String = others.iter().map(|i| format!("[m{i}]")).collect();
    let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
    a.push(path.into());
    a.extend(ffmpeg::args(&[
        "-filter_complex",
        &format!("{ins}{refs}amix=inputs={}:duration=longest:normalize=0[mix]", others.len()),
        "-map", "0:v", "-map", "[mix]",
    ]));
    for i in others {
        a.extend(ffmpeg::args(&["-map", &format!("0:a:{i}")]));
    }
    a.extend(ffmpeg::args(&["-c", "copy", "-c:a:0", "aac", "-b:a:0", "192k", "-metadata:s:a:0", &format!("title={MIX_TITLE}")]));
    for (o, i) in others.iter().enumerate() {
        a.push(format!("-metadata:s:a:{}", o + 1).into());
        a.push(format!("title={}", titles[*i]).into());
    }
    if ext_of(file) == "mp4" {
        a.extend(ffmpeg::args(&["-movflags", "+faststart"]));
    }
    a.extend(ffmpeg::args(&["-f", if ext_of(file) == "mp4" { "mp4" } else { "matroska" }]));
    a.push(tmp.clone().into());
    let done = ffmpeg::run("ffmpeg", &a)
        .and_then(|_| verify_output(&tmp, probe(path).ok().map(|p| p.duration)))
        .and_then(|_| if track_titles(&tmp.to_string_lossy()).len() == others.len() + 1 { Ok(()) } else { Err("a track went missing".into()) });
    if let Err(e) = done.and_then(|_| flush_to_disk(&tmp)) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, file).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}
const PART_EXT_SUFFIX: &str = ".part";

/// Where the clips a combined clip is made of meet: written like KILLS_TAG, so it stops
/// counting once an edit changes the length.
const JOINS_TAG: &str = "HINDSIGHT_JOINS";

/// A file-level tag ("" when it has none), any case: MKV tags come back upper case.
pub fn format_tag(path: &str, key: &str) -> String {
    let [tag] = format_tags(path, [key]);
    tag
}

/// Several file-level tags, read at once.
pub fn format_tags<const N: usize>(path: &str, keys: [&str; N]) -> [String; N] {
    let mut args = ffmpeg::args(&["-v", "error", "-show_entries", "format_tags", "-of", "json"]);
    args.push(path.into());
    let Some(v) = ffmpeg::run("ffprobe", &args).ok().and_then(|j| serde_json::from_str::<Value>(&j).ok()) else { return keys.map(|_| String::new()) };
    keys.map(|key| {
        v["format"]["tags"]
            .as_object()
            .and_then(|t| t.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
            .and_then(|(_, v)| v.as_str())
            .unwrap_or("")
            .to_string()
    })
}

/// Write a file-level tag into a video, in place: copied (no re-encode) with every
/// track and its name, under the hidden ".part" name, then swapped in.
pub fn set_format_tag(path: &Path, key: &str, value: &str) -> Result<(), String> {
    set_format_tags(path, &[(key, value)])
}

/// Several file-level tags at once (one copy of the file).
pub fn set_format_tags(path: &Path, tags: &[(&str, &str)]) -> Result<(), String> {
    let part = part_of(path);
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
    args.push(path.into());
    args.extend(ffmpeg::args(&["-map", "0", "-c", "copy"]));
    if ext_of(path) == "mp4" {
        args.extend(ffmpeg::args(&["-movflags", "+faststart+use_metadata_tags"]));
    }
    for (key, value) in tags {
        args.extend(ffmpeg::args(&["-metadata", &format!("{key}={value}")]));
    }
    args.extend(keep_track_names(&path.to_string_lossy()));
    args.push(part.clone().into());
    if let Err(e) = ffmpeg::run("ffmpeg", &args) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    publish(&part, path).map(|_| ())
}

/// Each audio track's name: its title tag, or the name tag MP4s from Medal use. "" when none.
pub fn track_titles(path: &str) -> Vec<String> {
    let mut args = ffmpeg::args(&["-v", "error", "-select_streams", "a", "-show_entries", "stream_tags=title,name,handler_name", "-of", "json"]);
    args.push(path.into());
    let Some(v) = ffmpeg::run("ffprobe", &args).ok().and_then(|j| serde_json::from_str::<Value>(&j).ok()) else { return Vec::new() };
    v["streams"].as_array().map(|s| s.iter().map(|t| track_name(&t["tags"])).collect()).unwrap_or_default()
}

/// A track's own name from its tags: title, the name tag Medal's MP4s use, or (as
/// some ffmpeg builds save a title in MP4s) the handler name when it isn't a default.
fn track_name(tags: &Value) -> String {
    let own = tags["title"].as_str().or(tags["name"].as_str()).unwrap_or("").trim();
    if !own.is_empty() {
        return own.to_string();
    }
    let handler = tags["handler_name"].as_str().unwrap_or("").trim();
    let generic = ["", "soundhandler", "sound handler", "soundhandle", "sound media handler", "apple sound media handler", "core media audio", "gpac iso audio handler", "l-smash audio handler", "mainconcept mp4 sound media handler"];
    if generic.contains(&handler.to_lowercase().as_str()) || handler.to_lowercase().starts_with("isomedia file produced by") {
        String::new()
    } else {
        handler.to_string()
    }
}

/// `-metadata:s:a:N title=â€¦` for each named track, for saves that keep every track
/// in order. Medal names tracks with a tag ffmpeg doesn't write back, so without
/// this a trimmed clip loses "All Audio" / "Game" / "Mic" (and its mix copy could
/// no longer be told apart, doubling the sound in later exports).
pub fn keep_track_names(path: &str) -> Vec<OsString> {
    let mut out = Vec::new();
    for (i, t) in track_titles(path).iter().enumerate().filter(|(_, t)| !t.is_empty()) {
        out.push(format!("-metadata:s:a:{i}").into());
        out.push(format!("title={t}").into());
    }
    out
}

/// Is this track a microphone (or other voice input) by its name?
fn is_mic_track(title: &str) -> bool {
    let t = title.to_lowercase();
    t.contains("mic") || t.contains("voice")
}

/// Which track is a mix of the others, if exactly one is (and there are others).
/// Only when the others include more than a microphone: Ascent saves "Master" (the
/// game) and "Microphone", and skipping Master as a mix left only the mic to hear.
pub fn mix_copy(titles: &[String]) -> Option<usize> {
    if titles.len() < 2 {
        return None;
    }
    let hits: Vec<usize> = titles.iter().enumerate().filter(|(_, t)| MIX_NAMES.contains(&t.to_lowercase().as_str())).map(|(i, _)| i).collect();
    let [hit] = hits[..] else { return None };
    let only_mics = titles.iter().enumerate().filter(|(i, _)| *i != hit).all(|(_, t)| is_mic_track(t));
    (!only_mics).then_some(hit)
}

/// The tracks to mix when a clip's sound becomes one track: all of them, except a
/// track that's already the others mixed together.
pub fn tracks_to_mix(path: &str, n: usize) -> Vec<usize> {
    let skip = if n >= 2 { mix_copy(&track_titles(path)) } else { None };
    (0..n).filter(|i| Some(*i) != skip).collect()
}

/// A filter graph that mixes `tracks` (each through `chain`) into `[out]`.
fn mix_graph(tracks: &[usize], chain: impl Fn(usize) -> String, out: &str) -> String {
    if let [t] = tracks {
        return format!("{}anull[{out}]", chain(*t));
    }
    let mut parts: Vec<String> = tracks.iter().map(|&i| format!("{}anull[t{i}]", chain(i))).collect();
    let inputs: String = tracks.iter().map(|i| format!("[t{i}]")).collect();
    parts.push(format!("{inputs}amix=inputs={}:duration=longest:normalize=0[{out}]", tracks.len()));
    parts.join(";")
}

pub fn first_track_title(path: &str) -> String {
    let mut args = ffmpeg::args(&["-v", "error", "-select_streams", "a:0", "-show_entries", "stream_tags=title,name", "-of", "json"]);
    args.push(path.into());
    ffmpeg::run("ffprobe", &args)
        .ok()
        .and_then(|j| serde_json::from_str::<Value>(&j).ok())
        .and_then(|v| v["streams"][0]["tags"]["title"].as_str().or(v["streams"][0]["tags"]["name"].as_str()).map(str::to_string))
        .unwrap_or_else(|| "Game".into())
}

fn thumbnail_path(path: &str, cache: &Path) -> Result<PathBuf, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    Ok(thumbnail_key(path, &meta, cache))
}

fn thumbnail_key(path: &str, meta: &fs::Metadata, cache: &Path) -> PathBuf {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    cache.join(format!("{:016x}.jpg", h.finish()))
}

/// The NAS folder and this PC's clips folder, so a clip on the NAS can find
/// what was already worked out for it while it was on this PC.
static TWIN: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

pub fn set_twin(nas_dir: &str, clips_dir: &str) {
    *TWIN.lock().unwrap_or_else(|e| e.into_inner()) = (!nas_dir.is_empty()).then(|| (format!("{}\\", nas_dir.trim_end_matches(['\\', '/']).to_lowercase()), clips_dir.trim_end_matches(['\\', '/']).to_string()));
}

/// For a clip on the NAS: where its copy on this PC is, or was before it was
/// freed up (same game folder and name). Its size and date are the same there,
/// so its thumbnail and details can be reused instead of read over the network.
pub fn local_twin(path: &str) -> Option<String> {
    let t = TWIN.lock().unwrap_or_else(|e| e.into_inner());
    let (nas, local) = t.as_ref()?;
    let p = path.replace('/', "\\");
    let rest = if p.to_lowercase().starts_with(nas.as_str()) { p.get(nas.len()..)? } else { return None };
    Some(format!("{local}\\{rest}"))
}

/// A thumbnail made for this clip's twin on this PC, if there is one.
fn twin_thumbnail(path: &str, cache: &Path) -> Option<PathBuf> {
    let twin = local_twin(path)?;
    let meta = fs::metadata(path).ok()?;
    let old = thumbnail_key(&twin, &meta, cache);
    old.exists().then_some(old)
}

/// Is this clip's thumbnail already made?
pub fn thumbnail_exists(path: &str, cache: &Path) -> bool {
    thumbnail_path(path, cache).is_ok_and(|p| p.exists()) || twin_thumbnail(path, cache).is_some()
}

/// The NAS folder (lowercase, ending in \\) and the paired NAS app's address, so a
/// NAS clip's thumbnail can come ready-made from the NAS app.
static NAS_APP: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

/// When the NAS app last failed to answer (it's skipped for a minute after).
static NAS_APP_DOWN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

pub fn set_nas_app(nas_dir: &str, server: &str) {
    let server = server.trim().trim_end_matches('/');
    *NAS_APP.lock().unwrap_or_else(|e| e.into_inner()) = (!nas_dir.is_empty() && !server.is_empty())
        .then(|| (format!("{}\\", nas_dir.replace('/', "\\").trim_end_matches('\\').to_lowercase()), server.to_string()));
}

/// Percent-encode for a URL query value (UTF-8 bytes; letters, digits and -._~ stay).
pub(crate) fn url_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A NAS clip's thumbnail from the NAS app (about 40 ms, against 150 ms+ for ffmpeg
/// reading the video over the network). False when it isn't a NAS clip, the NAS
/// app isn't paired, or it can't give one: then ffmpeg makes it as before.
fn nas_app_thumbnail(path: &str, out: &Path) -> bool {
    let Some((root, server)) = NAS_APP.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return false };
    let p = path.replace('/', "\\");
    let Some(rest) = p.to_lowercase().starts_with(&root).then(|| p.get(root.len()..)).flatten() else { return false };
    let rel = rest.replace('\\', "/");
    // After the NAS app failed to answer, leave it alone for a minute (ffmpeg makes
    // thumbnails meanwhile) instead of making every card wait for it again.
    if NAS_APP_DOWN.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60)) {
        return false;
    }
    // One client for all requests: no new connection and name lookup per thumbnail.
    static CLIENT: std::sync::OnceLock<Option<reqwest::blocking::Client>> = std::sync::OnceLock::new();
    let Some(client) = CLIENT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(3))
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .ok()
    }) else {
        return false;
    };
    let res = client.get(format!("{server}/api/thumb?rel={}", url_encode(&rel))).send();
    let Ok(res) = res else {
        // Not answering at all (vs. a clip it has no thumbnail for).
        *NAS_APP_DOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
        return false;
    };
    let Some(bytes) = Some(res).filter(|r| r.status().is_success()).and_then(|r| r.bytes().ok()) else {
        return false;
    };
    // A real JPEG, not an error page.
    if bytes.len() < 200 || bytes[..2] != [0xff, 0xd8] {
        return false;
    }
    let tmp = out.with_extension("part");
    fs::write(&tmp, &bytes).is_ok() && fs::rename(&tmp, out).is_ok()
}

pub fn thumbnail(path: &str, cache: &Path) -> Result<String, String> {
    let made = thumbnail_with_bars(path, cache)?;
    Ok(without_bars(Path::new(&made)).to_string_lossy().into_owned())
}

/// Black bars along the sides (a 4:3 game recorded in a 16:9 frame) or top and bottom:
/// the thumbnail cut to the picture, so it fills its card. Made once from the cached
/// thumbnail (nothing is read from the clip again) and kept next to it as "…-c.jpg".
fn without_bars(thumb: &Path) -> PathBuf {
    let stem = thumb.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let out = thumb.with_file_name(format!("{stem}-c.jpg"));
    if out.exists() {
        return out;
    }
    let crop = small_gray(thumb).and_then(|px| bars(&px, BAR_W, BAR_H));
    let tmp = thumb.with_file_name(format!("{stem}-c.part.jpg"));
    let done = match crop {
        Some((x, y, w, h)) => {
            let vf = format!("crop=iw*{w:.4}:ih*{h:.4}:iw*{x:.4}:ih*{y:.4}");
            let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
            args.push(thumb.into());
            args.extend(ffmpeg::args(&["-vf", &vf, "-q:v", "4"]));
            args.push(tmp.clone().into());
            ffmpeg::run_limited("ffmpeg", &args, Some(std::time::Duration::from_secs(10))).is_ok() && fs::rename(&tmp, &out).is_ok()
        }
        // No bars: the same picture under the new name, so it isn't looked at again.
        None => fs::copy(thumb, &tmp).is_ok() && fs::rename(&tmp, &out).is_ok(),
    };
    let _ = fs::remove_file(&tmp);
    if done { out } else { thumb.to_path_buf() }
}

const BAR_W: usize = 160;
const BAR_H: usize = 90;

/// The thumbnail as BAR_W × BAR_H grey pixels, for finding bars.
fn small_gray(thumb: &Path) -> Option<Vec<u8>> {
    let vf = format!("scale={BAR_W}:{BAR_H},format=gray");
    let out = ffmpeg::cmd("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(thumb)
        .args(["-vf", &vf, "-frames:v", "1", "-f", "rawvideo", "-"])
        .output_tied()
        .ok()?;
    (out.status.success() && out.stdout.len() == BAR_W * BAR_H).then_some(out.stdout)
}

/// Black bars in a grey picture (`w` × `h`): the part to keep, as fractions
/// (x, y, width, height), or None if there are none. A bar is a whole column (or row)
/// of near-black pixels at an edge; bars come in matching pairs (both sides, or top
/// and bottom), so a dark scene, or a dark menu down one side, isn't cut.
fn bars(px: &[u8], w: usize, h: usize) -> Option<(f64, f64, f64, f64)> {
    const DARK: u8 = 22;
    // At least 5% of the picture: 4:3 in 16:9 is 12.5% a side, and a thin dark edge
    // of a game's menu isn't a bar.
    let min_w = w / 20;
    let min_h = h / 20;
    // Nearly all of it: a game's little version number or a watermark can sit in a bar.
    let col_dark = |x: usize| (0..h).filter(|&y| px[y * w + x] > DARK).count() <= h / 30;
    let row_dark = |y: usize| (0..w).filter(|&x| px[y * w + x] > DARK).count() <= w / 30;
    let left = (0..w).take_while(|&x| col_dark(x)).count();
    if left == w {
        return None; // all black (a black frame): nothing to show either way
    }
    let right = (0..w).rev().take_while(|&x| col_dark(x)).count();
    let top = (0..h).take_while(|&y| row_dark(y)).count();
    let bottom = (0..h).rev().take_while(|&y| row_dark(y)).count();
    let pair = |a: usize, b: usize, n: usize, min: usize| a.min(b) >= min && a.abs_diff(b) <= n / 40 + 1 && a + b <= n / 2;
    let (l, r) = if pair(left, right, w, min_w) { (left + 1, right + 1) } else { (0, 0) };
    let (t, b) = if pair(top, bottom, h, min_h) { (top + 1, bottom + 1) } else { (0, 0) };
    if l + r == 0 && t + b == 0 {
        return None;
    }
    let (wf, hf) = (w as f64, h as f64);
    Some((l as f64 / wf, t as f64 / hf, (w - l - r) as f64 / wf, (h - t - b) as f64 / hf))
}

fn thumbnail_with_bars(path: &str, cache: &Path) -> Result<String, String> {
    let out = thumbnail_path(path, cache)?;
    if out.exists() {
        return Ok(out.to_string_lossy().into_owned());
    }
    if let Some(old) = twin_thumbnail(path, cache) {
        return Ok(old.to_string_lossy().into_owned());
    }
    fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    // The NAS app's picture shows only the first of a combined clip's clips.
    if !grab_split(path, &out, "scale=480:-2", "4") {
        if nas_app_thumbnail(path, &out) {
            return Ok(out.to_string_lossy().into_owned());
        }
        grab_frame(path, &out, "scale=480:-2", "4")?;
    }
    Ok(out.to_string_lossy().into_owned())
}

/// One frame of the clip (1 s in, or the very start of a shorter one) as a JPEG.
fn grab_frame(path: &str, out: &Path, scale: &str, quality: &str) -> Result<(), String> {
    for seek in ["1", "0"] {
        // Two threads: one per core decoded a dozen more frames than the one wanted.
        let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-threads", "2", "-ss", seek, "-i"]);
        args.push(path.into());
        args.extend(ffmpeg::args(&["-frames:v", "1", "-vf", scale, "-q:v", quality]));
        args.push(out.into());
        // A stuck ffmpeg (a drive that stopped answering) mustn't hold the thumbnail queue.
        if ffmpeg::run_limited("ffmpeg", &args, Some(std::time::Duration::from_secs(20))).is_ok() && out.exists() {
            return Ok(());
        }
    }
    Err("Couldn't make a thumbnail".into())
}

/// A combined clip's picture: one of each clip in it, side by side with a slanted cut
/// between them. False when it isn't a combined clip (or it can't be made).
fn grab_split(path: &str, out: &Path, scale: &str, quality: &str) -> bool {
    // Remembered, and the clip's card needs these details anyway.
    let Ok(info) = crate::prepare::probe(path) else { return false };
    if info.joins.is_empty() {
        return false;
    }
    let mut ends = info.joins.clone();
    ends.push(info.duration);
    // shortcut: the first four clips only, thinner slices show nothing at a card's size
    let n = ends.len().min(4);
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y"]);
    for i in 0..n {
        let from = if i == 0 { 0.0 } else { ends[i - 1] };
        let at = from + 1.0f64.min((ends[i] - from) / 2.0);
        args.extend(ffmpeg::args(&["-threads", "2", "-ss", &format!("{at:.3}"), "-i"]));
        args.push(path.into());
    }
    args.extend(ffmpeg::args(&["-filter_complex", &split_graph(n, scale), "-map", "[out]", "-frames:v", "1", "-q:v", quality]));
    args.push(out.into());
    let made = ffmpeg::run_limited("ffmpeg", &args, Some(std::time::Duration::from_secs(20)));
    if let Err(e) = &made {
        let _ = fs::remove_file(out);
        crate::log!("[rewind] a combined clip's split picture wasn't made: {e}");
    }
    made.is_ok() && out.exists()
}

/// `n` pictures as equal slices of one: each is moved so its middle is in its slice, and
/// cut along a line leaning 5% of the width, with a thin black gap between two.
fn split_graph(n: usize, scale: &str) -> String {
    let mut g: Vec<String> = (0..n).map(|i| format!("[{i}:v:0]trim=end_frame=1,setpts=0,{scale},format=rgba[p{i}]")).collect();
    g.push("[p0]split[q0][b];[b]drawbox=t=fill:color=black[bg]".into());
    let mut under = "bg".to_string();
    for i in 0..n {
        let src = if i == 0 { "q0".to_string() } else { format!("p{i}") };
        let shift = (2 * i + 1) as f64 / (2 * n) as f64 - 0.5;
        // How far a pixel is inside the cut, in pixels: under 0 is outside, and the one on it is half.
        let edge = |k: usize| format!("W*({:.5}+0.05*(1-2*Y/H))", k as f64 / n as f64 - shift);
        let mut alpha = "255".to_string();
        if i > 0 {
            alpha += &format!("*clip(X-{}-0.0035*W+0.5,0,1)", edge(i));
        }
        if i + 1 < n {
            alpha += &format!("*clip({}-0.0035*W-X+0.5,0,1)", edge(i + 1));
        }
        g.push(format!("[{src}]geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='{alpha}'[c{i}]"));
        let to = if i + 1 == n { "out".to_string() } else { format!("u{i}") };
        g.push(format!("[{under}][c{i}]overlay=x='W*{shift:.5}':y=0[{to}]"));
        under = to;
    }
    g.join(";")
}

/// The sharp thumbnail's file: the small one's name with "-l".
fn sharp_of(small: &Path) -> PathBuf {
    let stem = small.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    small.with_file_name(format!("{stem}-l.jpg"))
}

/// A sharper thumbnail, 960 px wide (never wider than the clip), for a card bigger
/// than the usual 480 px one fills sharply (the Large clip size). Only made
/// when such a card asks, always from the clip itself (the NAS app makes only small
/// ones), kept beside the small one as "…-l.jpg", and cut to the picture like it.
pub fn thumbnail_sharp(path: &str, cache: &Path) -> Result<String, String> {
    let out = sharp_of(&thumbnail_path(path, cache)?);
    if !out.exists() {
        // On the NAS now: the one made while it was on this PC.
        if let Some(old) = twin_thumbnail(path, cache).map(|t| sharp_of(&t)).filter(|t| t.exists()) {
            return Ok(without_bars(&old).to_string_lossy().into_owned());
        }
        fs::create_dir_all(cache).map_err(|e| e.to_string())?;
        // Written under another name first: a half-made one is never served.
        let part = out.with_extension("part.jpg");
        const SCALE: &str = "scale='min(960,iw)':-2";
        let grabbed = if grab_split(path, &part, SCALE, "3") { Ok(()) } else { grab_frame(path, &part, SCALE, "3") };
        let made = grabbed.and_then(|_| fs::rename(&part, &out).map_err(|e| e.to_string()));
        if made.is_err() {
            let _ = fs::remove_file(&part);
        }
        made?;
    }
    Ok(without_bars(&out).to_string_lossy().into_owned())
}

/// "<dir>/<stem><suffix>.<ext>", adding (2), (3)â€¦ if it already exists.
pub(crate) fn unique(src: &Path, suffix: &str, ext: &str) -> PathBuf {
    let dir = src.parent().unwrap_or(Path::new("."));
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut p = dir.join(format!("{stem}{suffix}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem}{suffix} ({n}).{ext}"));
        n += 1;
    }
    p
}

pub(crate) fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The video encoder's arguments for this PC: on NVIDIA exactly `nvenc` (after
/// `-c:v <codec>_nvenc`), on AMD / Intel / other GPUs the same quality from their
/// own encoder (see encoders.rs).
fn venc(codec: &str, rate: crate::encoders::Rate, nvenc: &[&str]) -> Vec<OsString> {
    let a: Vec<OsString> = crate::encoders::args(codec, rate, crate::encoders::Speed::Good, nvenc).into_iter().map(OsString::from).collect();
    LAST_VENC.with(|l| *l.borrow_mut() = Some((a.clone(), rate)));
    a
}

thread_local! {
    /// The encoder arguments venc() last gave on this thread, and the quality asked
    /// for: so a GPU encoder that can't take the video can be swapped for the CPU one.
    static LAST_VENC: std::cell::RefCell<Option<(Vec<OsString>, crate::encoders::Rate)>> = const { std::cell::RefCell::new(None) };
}

/// The graphics card's encoder couldn't start: NVENC refuses a video narrower than
/// 145 pixels (a 64×114 clip did nothing but fail), and other GPUs have limits of
/// their own. The same command with the CPU encoder (OpenH264), or None if the GPU
/// wasn't the problem.
fn cpu_instead(args: &[OsString], err: &str) -> Option<Vec<OsString>> {
    use crate::encoders::{video_args, Kind, Rate, Speed};
    let opening = ["Could not open encoder", "Error while opening encoder", "Error initializing output stream", "InitializeEncoder failed", "OpenEncodeSessionEx failed"];
    if !opening.iter().any(|m| err.contains(m)) {
        return None;
    }
    let (block, rate) = LAST_VENC.with(|l| l.borrow().clone())?;
    let name = block.get(1)?.to_string_lossy().into_owned();
    if block.first().map(|a| a != "-c:v").unwrap_or(true) || name == "libopenh264" {
        return None;
    }
    let at = args.windows(block.len()).position(|w| w == block.as_slice())?;
    // A bitrate for the video's size (OpenH264 has no constant quality; the 1080p
    // figures would make a tiny clip huge).
    let input = args.iter().position(|a| a == "-i").and_then(|i| args.get(i + 1));
    let pixels = input.and_then(|i| probe(&i.to_string_lossy()).ok()).map(|p| (p.width * p.height).max(1) as f64).unwrap_or(1920.0 * 1080.0);
    let share = (pixels / (1920.0 * 1080.0)).min(1.0);
    let rate = match rate {
        Rate::Quality(q) => {
            let full = if q <= 18 { 16_000.0 } else if q <= 23 { 10_000.0 } else { 6_000.0 };
            let kbps = (full * share).max(300.0) as u64;
            Rate::Bitrate { kbps, max_kbps: kbps, buf_kbps: kbps * 2 }
        }
        r => r,
    };
    let cpu: Vec<OsString> = video_args(Kind::OpenH264, "h264", rate, Speed::Good).into_iter().map(OsString::from).collect();
    crate::log!("[rewind] {name} couldn't start for this video; using the CPU encoder instead");
    let mut out = args[..at].to_vec();
    out.extend(cpu);
    out.extend_from_slice(&args[at + block.len()..]);
    Some(out)
}

/// Run an ffmpeg edit; if the GPU encoder can't take the video, again on the CPU.
fn run_edit(args: &[OsString], out: &Path) -> Result<String, String> {
    match ffmpeg::run("ffmpeg", args) {
        Err(e) => match cpu_instead(args, &e) {
            Some(cpu) => {
                // The failed try may have left its output behind (ffmpeg won't overwrite it).
                let _ = fs::remove_file(out);
                ffmpeg::run("ffmpeg", &cpu)
            }
            None => Err(e),
        },
        ok => ok,
    }
}

/// Run ffmpeg into `out` (the last argument): written under a hidden name
/// first, and only given its real name once it's finished.
pub(crate) fn finish(mut args: Vec<OsString>, out: PathBuf) -> Result<String, String> {
    let part = part_of(&out);
    if args.last().map(|a| Path::new(a) == out).unwrap_or(false) {
        args.pop();
        args.push(part.clone().into());
        // The hidden file is ours: one left by a failed try (that Hindsight couldn't
        // delete, as with Controlled folder access on) mustn't block the next.
        args.insert(0, "-y".into());
    } else {
        return run_into(args, out);
    }
    match run_edit(&args, &part) {
        Ok(_) => publish(&part, &out),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn run_into(args: Vec<OsString>, out: PathBuf) -> Result<String, String> {
    match run_edit(&args, &out) {
        Ok(_) => Ok(out.to_string_lossy().into_owned()),
        Err(e) => {
            let _ = fs::remove_file(&out);
            Err(e)
        }
    }
}

/// The whole clip with only its audio changed: the video is copied as it is
/// and only the audio is redone, so it takes seconds instead of re-encoding
/// the whole video (which took about a minute for a 3-minute clip).
fn audio_only(path: &str, out: &Path, audio: &AudioEdit) -> Result<String, String> {
    let n = probe(path).map(|p| p.audio_tracks).unwrap_or(0) as usize;
    if n == 0 {
        return Err("This clip has no audio to change.".into());
    }
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
    args.push(path.into());
    let graph: Vec<String> = (0..n).map(|i| format!("{}anull[a{i}]", audio.chain(i, 0.0))).collect();
    args.extend(ffmpeg::args(&["-filter_complex", &graph.join(";"), "-map", "0:v:0"]));
    for i in 0..n {
        args.extend(ffmpeg::args(&["-map", &format!("[a{i}]"), &format!("-map_metadata:s:a:{i}"), &format!("0:s:a:{i}")]));
    }
    args.extend(ffmpeg::args(&["-c:v", "copy", "-c:a", "aac", "-b:a", "192k"]));
    args.extend(keep_track_names(path));
    if ext_of(out) == "mp4" {
        args.extend(ffmpeg::args(&["-movflags", "+faststart"]));
    }
    args.push(out.to_path_buf().into());
    finish(args, out.to_path_buf())
}

/// Same video/audio, new MP4 container. No quality loss, takes a second.
pub fn remux_mp4(path: &str) -> Result<String, String> {
    let src = Path::new(path);
    let out = unique(src, if ext_of(src) == "mp4" { " (remux)" } else { "" }, "mp4");
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-i"]);
    args.push(path.into());
    // use_metadata_tags: an MP4 loses Hindsight's own tags (marked moments, kills) without it.
    args.extend(ffmpeg::args(&["-map", "0", "-c", "copy", "-movflags", "+faststart+use_metadata_tags"]));
    args.extend(keep_track_names(path));
    args.push(out.clone().into());
    finish(args, out)
}

/// Change a clip just saved to an MP4, in place. The MKV only goes once the MP4 is checked;
/// on any trouble it's what stays.
pub fn into_mp4(clip: &Path) -> Result<PathBuf, String> {
    let path = clip.to_string_lossy();
    let was = probe(&path)?;
    let dates = dates_of(clip);
    let out = PathBuf::from(remux_mp4(&path)?);
    let swapped = probe(&out.to_string_lossy()).and_then(|now| {
        if now.codec != was.codec || now.audio_tracks != was.audio_tracks || (now.duration - was.duration).abs() > 1.0 {
            return Err("the MP4 didn't come out the same".into());
        }
        if let Some(d) = dates {
            set_dates(&out, d);
        }
        fs::remove_file(clip).map_err(|e| e.to_string())
    });
    if let Err(e) = swapped {
        let _ = fs::remove_file(&out);
        return Err(e);
    }
    Ok(out)
}

/// Fast = cut on keyframes, no re-encode. Exact = frame-accurate, re-encoded on NVENC.
/// Trim to [start, end] seconds. `exact` is frame-accurate: a "smart cut"
/// that re-encodes only the frames before the first keyframe in the range
/// (under a second for Hindsight's clips) and copies everything after it
/// untouched, so it's nearly as fast as a plain copy and keeps full quality.
/// If the file isn't suited to that, or any check fails, the whole range is
/// re-encoded instead. Without `exact`, the cut snaps to a keyframe.
pub fn trim(path: &str, start: f64, end: f64, exact: bool, audio: &AudioEdit) -> Result<String, String> {
    if end <= start {
        return Err("The end point has to be after the start point.".into());
    }
    let src = Path::new(path);
    let ext = match ext_of(src).as_str() {
        "mkv" | "mp4" | "webm" | "mov" => ext_of(src),
        _ => "mp4".into(),
    };
    let out = unique(src, " (trim)", &ext);
    // Nothing cut, only the sound changed: copy the video, redo the audio.
    let whole = start <= 0.01 && probe(path).map(|p| p.duration > 0.0 && end >= p.duration - 0.05).unwrap_or(false);
    if whole && !audio.is_empty() {
        return audio_only(path, &out, audio);
    }
    let len = end - start;
    if exact {
        let part = part_of(&out);
        // The quick trim fills the bar (it's what nearly every save uses); if it doesn't
        // check out, the bar starts over for the full re-encode.
        match smart_trim(path, start, end, &part, audio) {
            Ok(()) => {
                ffmpeg::report_secs(len);
                return publish(&part, &out);
            }
            Err(e) => {
                crate::log!("[rewind] smart trim not used ({e}); re-encoding the whole range");
                let _ = fs::remove_file(&part);
            }
        }
    }
    let (ss, to) = (format!("{start:.3}"), format!("{end:.3}"));
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-ss", &ss, "-to", &to, "-i"]);
    args.push(path.into());
    // Changed audio has to be re-encoded, so a keyframe cut becomes an exact one.
    let exact = exact || !audio.is_empty();
    args.extend(ffmpeg::args(&["-map", "0:v:0"]));
    if audio.is_empty() {
        args.extend(ffmpeg::args(&["-map", "0:a?"]));
    } else {
        // The input starts at the cut (-ss before -i), so mute times shift by `start`.
        let n = probe(path).map(|p| p.audio_tracks).unwrap_or(0) as usize;
        let graph: Vec<String> = (0..n).map(|i| format!("{}anull[a{i}]", audio.chain(i, start))).collect();
        if n > 0 {
            args.extend(ffmpeg::args(&["-filter_complex", &graph.join(";")]));
        }
        for i in 0..n {
            args.extend(ffmpeg::args(&["-map", &format!("[a{i}]"), &format!("-map_metadata:s:a:{i}"), &format!("0:s:a:{i}")]));
        }
    }
    if exact {
        let p = probe(path).unwrap_or_default();
        let gop = (p.fps.round() as i64).max(1).to_string();
        // Audio is re-encoded too: copied audio can't be cut mid-packet and drifts out of sync.
        // A keyframe every second keeps later trims of this file quick.
        args.extend(venc(&p.codec, crate::encoders::Rate::Quality(20), &["-preset", "p5", "-cq", "20", "-b:v", "0"]));
        args.extend(ffmpeg::args(&["-g", &gop, "-c:a", "aac", "-b:a", "192k"]));
    } else {
        args.extend(ffmpeg::args(&["-c", "copy", "-avoid_negative_ts", "make_zero"]));
    }
    args.extend(keep_track_names(path));
    if ext == "mp4" {
        args.extend(ffmpeg::args(&["-movflags", "+faststart"]));
    }
    args.push(out.clone().into());
    finish(args, out)
}

/// What a smart cut needs to know about the video stream.
struct CutInfo {
    codec: String,
    /// Raw bitstream format for this codec ("obu", "hevc", "h264").
    raw: &'static str,
    fps: f64,
    /// Time of the first video frame (Hindsight's clips start at one frame in).
    first: f64,
    audio: usize,
    /// Codec level as ffprobe reports it (AV1: seq_level_idx, 31 = none; H.264: 41 = 4.1; HEVC: 123 = 4.1)
    level: i64,
    profile: String,
    /// What has to match between the re-encoded start and the copied rest
    /// (otherwise strict players, like Windows' hardware AV1 decoder, refuse the file).
    sig: String,
    /// Frames come at uneven times (a game dropping below the frame rate): cut by each
    /// frame's own time (smart_trim_vfr), not by frame numbers.
    vfr: bool,
}

/// The stream properties a decoder sets itself up from.
fn stream_sig(v: &Value) -> String {
    let s = |k: &str| v[k].as_str().map(str::to_string).or_else(|| v[k].as_i64().map(|n| n.to_string())).unwrap_or_default();
    ["profile", "level", "pix_fmt", "color_range", "color_space", "color_primaries", "color_transfer", "width", "height"]
        .iter()
        .map(|k| {
            let mut val = s(k);
            // Unmarked colour info means the default: limited ("tv") range, unspecified primaries.
            if val == "unknown" || val == "unspecified" || val == "reserved" {
                val.clear();
            }
            if *k == "color_range" && val.is_empty() {
                val = "tv".into();
            }
            format!("{k}={val}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// NVENC options that make a re-encode match the source's profile and level.
fn match_level_args(ci: &CutInfo) -> Vec<String> {
    let mut a = Vec::new();
    match ci.codec.as_str() {
        // av1_nvenc's level numbers are seq_level_idx; 31 means "no level" = NVENC's auto.
        "av1" if (0..24).contains(&ci.level) => a.extend(["-level".to_string(), ci.level.to_string()]),
        "hevc" | "h264" if ci.level > 0 => a.extend(["-level".to_string(), ci.level.to_string()]),
        _ => {}
    }
    if ci.codec == "h264" {
        let p = match ci.profile.to_lowercase().as_str() {
            "main" => "main",
            p if p.contains("baseline") => "baseline",
            _ => "high",
        };
        a.extend(["-profile:v".to_string(), p.to_string()]);
    }
    a
}

/// The raw bitstream format ffmpeg writes a codec in (for joining and muxing).
fn raw_format(codec: &str) -> &'static str {
    match codec {
        "av1" => "obu",
        "hevc" => "hevc",
        _ => "h264",
    }
}

fn cut_info(path: &str) -> Result<CutInfo, String> {
    let mut a = ffmpeg::args(&["-v", "error", "-print_format", "json", "-show_streams", "-i"]);
    a.push(path.into());
    let json: Value = serde_json::from_str(&ffmpeg::run("ffprobe", &a)?).map_err(|e| e.to_string())?;
    let streams = json["streams"].as_array().cloned().unwrap_or_default();
    let v = streams.iter().find(|s| s["codec_type"] == "video").ok_or("no video")?;
    let codec = v["codec_name"].as_str().unwrap_or("").to_string();
    let raw = match codec.as_str() {
        "av1" => "obu",
        "hevc" => "hevc",
        "h264" => "h264",
        _ => return Err(format!("codec {codec}")),
    };
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    if pix != "yuv420p" && pix != "nv12" {
        return Err(format!("pixel format {pix}"));
    }
    let rate = |k: &str| -> f64 {
        let r = v[k].as_str().unwrap_or("0/1");
        let (n, d) = r.split_once('/').unwrap_or((r, "1"));
        n.parse::<f64>().unwrap_or(0.0) / d.parse::<f64>().unwrap_or(1.0).max(1e-9)
    };
    let (fps, avg) = (rate("r_frame_rate"), rate("avg_frame_rate"));
    if fps <= 0.0 {
        return Err("no frame rate".into());
    }
    // Raw streams get their timing back from a fixed frame rate: other files keep
    // each frame's own time instead (smart_trim_vfr).
    let vfr = (avg - fps).abs() > fps * 0.002;
    let first = v["start_time"].as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let audio = streams.iter().filter(|s| s["codec_type"] == "audio").count();
    let level = v["level"].as_i64().unwrap_or(-99);
    let profile = v["profile"].as_str().unwrap_or("").to_string();
    Ok(CutInfo { codec, raw, fps, first, audio, level, profile, sig: stream_sig(v), vfr })
}

/// Frame numbers (from the first frame) of the keyframes between `from` and `to` seconds,
/// and the last frame read (the clip's last, when `to` is near its end).
fn keyframes(path: &str, ci: &CutInfo, from: f64, to: f64) -> Result<(Vec<i64>, Option<i64>), String> {
    // ffprobe starts reading at the keyframe before `from`; read on past `to`
    // so even widely spaced keyframes are found.
    let interval = format!("{:.3}%{:.3}", (from - 1.0).max(0.0), to + 1.0);
    let mut a = ffmpeg::args(&["-v", "error", "-select_streams", "v:0", "-read_intervals", &interval]);
    a.extend(ffmpeg::args(&["-show_entries", "packet=pts_time,flags", "-of", "csv=p=0", "-i"]));
    a.push(path.into());
    let frames: Vec<(i64, bool)> = ffmpeg::run("ffprobe", &a)?
        .lines()
        .filter_map(|l| Some((((l.split(',').next()?.parse::<f64>().ok()? - ci.first) * ci.fps).round() as i64, l.contains(",K"))))
        .collect();
    let last = frames.iter().map(|f| f.0).max();
    Ok((frames.into_iter().filter(|f| f.1).map(|f| f.0).collect(), last))
}

fn smart_trim(path: &str, start: f64, end: f64, out: &Path, audio: &AudioEdit) -> Result<(), String> {
    let ci = cut_info(path)?;
    // Matroska reports a steady rate even with frames missing, so look at the frames too.
    if ci.vfr || frame_times(path, start, end)?.windows(2).any(|w| w[1].0 - w[0].0 > 1.5 / ci.fps) {
        return smart_trim_vfr(path, start, end, out, audio, &ci);
    }
    // Joining re-encoded frames onto copied ones needs an encoder that makes the very
    // same stream (codec, profile, level): NVENC is matched for that. Other GPUs'
    // encoders re-encode the whole range (still frame-exact), so nothing is joined.
    let nvenc = crate::encoders::is_nvenc();
    let codec = if nvenc { ci.codec.as_str() } else { crate::encoders::codec_for(&ci.codec) };
    let raw = if nvenc { ci.raw } else { raw_format(codec) };
    let fps = ci.fps;
    // Work in frame numbers so rounding can't add or drop a frame.
    // The frame on screen at `start` is the first kept; frames before `end` are kept.
    let i_start = (((start - ci.first) * fps) + 1e-3).floor().max(0.0) as i64;
    let (keys, last) = keyframes(path, &ci, start, end)?;
    // A cut to the clip's end: the clip's length is its sound's, which can run a frame or
    // two past the last picture, so there are no frames to keep past that.
    let i_end = ((((end - ci.first) * fps) - 1e-3).ceil() as i64).min(last.map_or(i64::MAX, |l| l + 1));
    if i_end <= i_start {
        return Err("range shorter than a frame".into());
    }
    let key = keys.into_iter().filter(|k| *k >= i_start && *k < i_end).min();
    let i_key = if nvenc { key.unwrap_or(i_end) } else { i_end }; // no keyframe inside: re-encode it all
    let at = |i: i64| format!("{:.6}", ci.first + i as f64 / fps);
    // Half a frame early, so a cut lands cleanly between two frames.
    let before = |i: i64| format!("{:.6}", ci.first + (i as f64 - 0.5) / fps);
    let pre = |i: i64| format!("{:.3}", (ci.first + i as f64 / fps - 2.0).max(0.0));

    let dir = std::env::temp_dir().join(format!("rewind-trim-{}-{}", std::process::id(), chrono::Local::now().format("%H%M%S%f")));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // The steps' own reports jump around (each starts at 0; a copy reports the clip's
    // time): the bar is told set points instead, through `quiet`.
    let quiet = ffmpeg::stage(0.0, 0.0);
    let len = end - start;
    let result = (|| {
        // Audio (all tracks, sample-exact) runs alongside the video steps.
        let audio_path = dir.join("audio.mka");
        let audio_job = (ci.audio > 0).then(|| {
            let mut graph = Vec::new();
            for i in 0..ci.audio {
                // Volume and mutes first, on the original's timeline.
                graph.push(format!("{}atrim=start={}:end={},asetpts=PTS-STARTPTS[a{i}]", audio.chain(i as usize, 0.0), at(i_start), at(i_end)));
            }
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
            a.push(path.into());
            a.extend(ffmpeg::args(&["-filter_complex", &graph.join(";")]));
            for i in 0..ci.audio {
                a.extend(ffmpeg::args(&["-map", &format!("[a{i}]"), &format!("-map_metadata:s:a:{i}"), &format!("0:s:a:{i}")]));
            }
            a.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k", "-f", "matroska"]));
            a.push(audio_path.clone().into());
            ffmpeg::spawn(a)
        });

        // 1. Frames before the first keyframe: re-encoded, near-lossless.
        let head = dir.join("head.raw");
        if i_key > i_start {
            let gop = (fps.round() as i64).max(1).to_string();
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-copyts", "-ss", &pre(i_start), "-i"]);
            a.push(path.into());
            a.extend(ffmpeg::args(&["-map", "0:v:0", "-an", "-vf", &format!("trim=start={}:end={}", before(i_start), before(i_key))]));
            if nvenc {
                a.extend(ffmpeg::args(&[
                    "-c:v", &crate::encoders::name(crate::encoders::Kind::Nvenc, &ci.codec), "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", "16", "-b:v", "0", "-bf", "0", "-g", &gop,
                    "-pix_fmt", "yuv420p",
                ]));
                // Same level and profile as the original, so the stream doesn't change halfway.
                a.extend(match_level_args(&ci).into_iter().map(OsString::from));
            } else {
                a.extend(venc(codec, crate::encoders::Rate::Quality(16), &[]));
                a.extend(ffmpeg::args(&["-bf", "0", "-g", &gop]));
            }
            a.extend(ffmpeg::args(&["-f", raw]));
            a.push(head.clone().into());
            ffmpeg::run("ffmpeg", &a)?;
            // Joining two different-looking streams makes a file some players refuse
            // (e.g. an OBS clip at AV1 level 4.1 with a start at "no level"):
            // if anything still differs, re-encode the whole range instead.
            if i_key < i_end {
                let mut p = ffmpeg::args(&["-v", "error", "-f", raw, "-print_format", "json", "-show_streams", "-i"]);
                p.push(head.clone().into());
                let j: Value = serde_json::from_str(&ffmpeg::run("ffprobe", &p)?).map_err(|e| e.to_string())?;
                let got = j["streams"].get(0).map(stream_sig).unwrap_or_default();
                if got != ci.sig {
                    return Err(format!("the re-encoded start wouldn't match the rest ({got} vs {})", ci.sig));
                }
            }
        }
        // 2. From the keyframe on: copied untouched.
        let tail = dir.join("tail.raw");
        if i_key < i_end {
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-copyts", "-ss", &pre(i_key), "-i"]);
            a.push(path.into());
            a.extend(ffmpeg::args(&["-ss", &before(i_key), "-to", &before(i_end), "-map", "0:v:0", "-an", "-c", "copy", "-f", raw]));
            a.push(tail.clone().into());
            ffmpeg::run("ffmpeg", &a)?;
        }
        // 3. One video stream (raw bitstreams join end to end), then mux with the audio.
        let video = dir.join("video.raw");
        {
            let mut v = fs::read(&head).unwrap_or_default();
            v.extend(fs::read(&tail).unwrap_or_default());
            fs::write(&video, v).map_err(|e| e.to_string())?;
        }
        quiet.report(len * 0.1);
        if let Some(job) = audio_job {
            // Most of a quick trim's time (seconds on a NAS): it fills the bar to 85%.
            job.wait(|secs| quiet.report(len * (0.1 + 0.75 * (secs / len).min(1.0))))?;
        }
        let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-r", &format!("{fps}"), "-f", raw, "-i"]);
        a.push(video.clone().into());
        if ci.audio > 0 {
            a.push("-i".into());
            a.push(audio_path.clone().into());
        }
        a.extend(ffmpeg::args(&["-map", "0:v"]));
        if ci.audio > 0 {
            a.extend(ffmpeg::args(&["-map", "1:a"]));
        }
        a.extend(ffmpeg::args(&["-c", "copy"]));
        if ci.audio > 0 {
            a.extend(keep_track_names(path));
        }
        if ext_of(out) == "mp4" {
            a.extend(ffmpeg::args(&["-movflags", "+faststart"]));
        }
        a.push(out.into());
        ffmpeg::run("ffmpeg", &a)?;

        quiet.report(len * 0.9);
        // 4. Checks: the right number of frames, and clean decoding across the join.
        let mut a = ffmpeg::args(&["-v", "error", "-count_packets", "-select_streams", "v:0", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", "-i"]);
        a.push(out.into());
        let frames: i64 = ffmpeg::run("ffprobe", &a)?.trim().parse().map_err(|_| "couldn't count frames".to_string())?;
        if frames != i_end - i_start {
            return Err(format!("{frames} frames instead of {}", i_end - i_start));
        }
        let join = (i_key - i_start) as f64 / fps;
        let mut a = ffmpeg::args(&["-hide_banner", "-v", "error", "-xerror", "-ss", &format!("{:.3}", (join - 1.0).max(0.0)), "-t", "2.5", "-i"]);
        a.push(out.into());
        a.extend(ffmpeg::args(&["-f", "null", "-"]));
        ffmpeg::run("ffmpeg", &a).map_err(|e| format!("decode check failed: {e}"))?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// Every video frame's time (and whether it's a keyframe) between `from` and `to` s, in order.
fn frame_times(path: &str, from: f64, to: f64) -> Result<Vec<(f64, bool)>, String> {
    let interval = format!("{:.3}%{:.3}", (from - 1.0).max(0.0), to + 1.0);
    let mut a = ffmpeg::args(&["-v", "error", "-select_streams", "v:0", "-read_intervals", &interval]);
    a.extend(ffmpeg::args(&["-show_entries", "packet=pts_time,flags", "-of", "csv=p=0", "-i"]));
    a.push(path.into());
    let mut f: Vec<(f64, bool)> = ffmpeg::run("ffprobe", &a)?
        .lines()
        .filter_map(|l| Some((l.split(',').next()?.parse::<f64>().ok()?, l.contains(",K"))))
        .collect();
    f.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(f)
}

/// The smart cut for a variable-frame-rate clip: the frames before the first keyframe
/// re-encoded, the rest copied, joined as two Matroska parts that keep every frame's own
/// time. NVENC only (it matches the stream); anything that doesn't check out returns an
/// error and the whole range is re-encoded instead, as before.
fn smart_trim_vfr(path: &str, start: f64, end: f64, out: &Path, audio: &AudioEdit, ci: &CutInfo) -> Result<(), String> {
    if !crate::encoders::is_nvenc() {
        return Err("variable frame rate without NVENC".into());
    }
    let all = frame_times(path, start, end)?;
    // The frame on screen at `start` is the first kept; frames before `end` are kept.
    let first = all.iter().rposition(|f| f.0 <= start + 1e-3).unwrap_or(0);
    let stop = all.iter().position(|f| f.0 >= end - 1e-3).unwrap_or(all.len());
    if stop <= first {
        return Err("range shorter than a frame".into());
    }
    let kept = &all[first..stop];
    let Some(k) = kept.iter().position(|f| f.1) else { return Err("no keyframe in the range".into()) };
    // Halfway between two frames, so each cut lands cleanly between them.
    let mid = |i: usize| -> f64 { if i == 0 { all[first].0 - 0.0005 } else { (all[i - 1].0 + all[i].0) / 2.0 } };
    let (t0, t_key) = (mid(first), mid(first + k));
    let t1 = if stop < all.len() { mid(stop) } else { end };
    let s = |t: f64| format!("{t:.6}");
    let pre = |t: f64| format!("{:.3}", (t - 2.0).max(0.0));

    let dir = std::env::temp_dir().join(format!("rewind-trim-{}-{}", std::process::id(), chrono::Local::now().format("%H%M%S%f")));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // The steps' own reports jump around (each starts at 0; a copy reports the clip's
    // time): the bar is told set points instead, through `quiet`.
    let quiet = ffmpeg::stage(0.0, 0.0);
    let len = end - start;
    let result = (|| {
        let audio_path = dir.join("audio.mka");
        let audio_job = (ci.audio > 0).then(|| {
            let mut graph = Vec::new();
            for i in 0..ci.audio {
                graph.push(format!("{}atrim=start={}:end={},asetpts=PTS-STARTPTS[a{i}]", audio.chain(i as usize, 0.0), s(all[first].0), s(t1.max(all[stop - 1].0))));
            }
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
            a.push(path.into());
            a.extend(ffmpeg::args(&["-filter_complex", &graph.join(";")]));
            for i in 0..ci.audio {
                a.extend(ffmpeg::args(&["-map", &format!("[a{i}]"), &format!("-map_metadata:s:a:{i}"), &format!("0:s:a:{i}")]));
            }
            a.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k", "-f", "matroska"]));
            a.push(audio_path.clone().into());
            ffmpeg::spawn(a)
        });
        let mut parts = Vec::new();
        // 1. Frames before the first keyframe: re-encoded, each at its own time.
        if k > 0 {
            let head = dir.join("head.mkv");
            let gop = (ci.fps.round() as i64).max(1).to_string();
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-copyts", "-ss", &pre(t0), "-i"]);
            a.push(path.into());
            // passthrough: each frame keeps its own spacing, gaps and all, from 0 (the join
            // places the next part by this part's length).
            a.extend(ffmpeg::args(&["-map", "0:v:0", "-an", "-vf", &format!("trim=start={}:end={},setpts=PTS-STARTPTS", s(t0), s(t_key)), "-fps_mode", "passthrough"]));
            a.extend(ffmpeg::args(&[
                "-c:v", &crate::encoders::name(crate::encoders::Kind::Nvenc, &ci.codec), "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", "16", "-b:v", "0", "-bf", "0", "-g", &gop,
                "-pix_fmt", "yuv420p",
            ]));
            a.extend(match_level_args(ci).into_iter().map(OsString::from));
            a.extend(ffmpeg::args(&["-f", "matroska"]));
            a.push(head.clone().into());
            ffmpeg::run("ffmpeg", &a)?;
            let mut p = ffmpeg::args(&["-v", "error", "-print_format", "json", "-show_streams", "-select_streams", "v:0", "-i"]);
            p.push(head.clone().into());
            let j: Value = serde_json::from_str(&ffmpeg::run("ffprobe", &p)?).map_err(|e| e.to_string())?;
            let got = j["streams"].get(0).map(stream_sig).unwrap_or_default();
            if got != ci.sig {
                return Err(format!("the re-encoded start wouldn't match the rest ({got} vs {})", ci.sig));
            }
            parts.push(head);
        }
        // 2. From the keyframe on: copied untouched.
        let tail = dir.join("tail.mkv");
        let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-copyts", "-ss", &pre(t_key), "-i"]);
        a.push(path.into());
        a.extend(ffmpeg::args(&["-ss", &s(t_key), "-to", &s(t1), "-map", "0:v:0", "-an", "-c", "copy", "-f", "matroska"]));
        a.push(tail.clone().into());
        ffmpeg::run("ffmpeg", &a)?;
        parts.push(tail);
        // 3. Joined end to end, with the audio.
        let list = dir.join("list.txt");
        fs::write(&list, parts.iter().map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''"))).collect::<String>()).map_err(|e| e.to_string())?;
        quiet.report(len * 0.1);
        if let Some(job) = audio_job {
            // Most of a quick trim's time (seconds on a NAS): it fills the bar to 85%.
            job.wait(|secs| quiet.report(len * (0.1 + 0.75 * (secs / len).min(1.0))))?;
        }
        let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"]);
        a.push(list.into());
        if ci.audio > 0 {
            a.push("-i".into());
            a.push(audio_path.clone().into());
        }
        a.extend(ffmpeg::args(&["-map", "0:v"]));
        if ci.audio > 0 {
            a.extend(ffmpeg::args(&["-map", "1:a"]));
            a.extend(keep_track_names(path));
        }
        a.extend(ffmpeg::args(&["-c", "copy"]));
        if ext_of(out) == "mp4" {
            a.extend(ffmpeg::args(&["-movflags", "+faststart"]));
        }
        a.push(out.into());
        ffmpeg::run("ffmpeg", &a)?;
        quiet.report(len * 0.9);
        // 4. Checks: every frame there, at about the right times, decoding cleanly across the join.
        let mut a = ffmpeg::args(&["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0", "-i"]);
        a.push(out.into());
        let mut got: Vec<f64> = ffmpeg::run("ffprobe", &a)?.lines().filter_map(|l| l.trim().parse().ok()).collect();
        got.sort_by(f64::total_cmp);
        if got.len() != kept.len() {
            return Err(format!("{} frames instead of {}", got.len(), kept.len()));
        }
        // Same spacing as the original, give or take a few ms per frame (container rounding).
        let base = got[0];
        let drift = got.iter().zip(kept).map(|(g, f)| ((g - base) - (f.0 - kept[0].0)).abs()).fold(0.0, f64::max);
        if drift > 0.02 {
            return Err(format!("frame times off by {drift:.3} s"));
        }
        let join = kept[k].0 - kept[0].0;
        let mut a = ffmpeg::args(&["-hide_banner", "-v", "error", "-xerror", "-ss", &format!("{:.3}", (join - 1.0).max(0.0)), "-t", "2.5", "-i"]);
        a.push(out.into());
        a.extend(ffmpeg::args(&["-f", "null", "-"]));
        ffmpeg::run("ffmpeg", &a).map_err(|e| format!("decode check failed: {e}"))?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// Map video plus one audio track: desktop + mic mixed when there are several,
/// because most players and Discord only play the first track.
fn map_mixed_audio(args: &mut Vec<OsString>, path: &str, audio_tracks: u32, audio: &AudioEdit) {
    args.extend(ffmpeg::args(&["-map", "0:v:0"]));
    let tracks = tracks_to_mix(path, audio_tracks as usize);
    match tracks.as_slice() {
        [] => {}
        [t] if audio.is_empty() => args.extend(ffmpeg::args(&["-map", &format!("0:a:{t}")])),
        _ => {
            let graph = mix_graph(&tracks, |i| audio.chain(i, 0.0), "mix");
            args.extend(ffmpeg::args(&["-filter_complex", &graph, "-map", "[mix]"]));
        }
    }
}

/// Can this file really go to the Recycle Bin? Windows quietly deletes for good
/// when the drive's bin is set to "Don't move files to the Recycle Bin", or the
/// file is bigger than the bin's maximum size. Either way it would be gone, so
/// Hindsight refuses instead. Unknown settings (no entry) count as fine.
#[cfg(windows)]
pub fn recycle_check(path: &Path) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::{HSTRING, PCWSTR};
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    unsafe {
        let mut root = [0u16; 260];
        if GetVolumePathNameW(&HSTRING::from(path.as_os_str()), &mut root).is_err() {
            return Ok(());
        }
        let mut vol = [0u16; 64];
        if GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut vol).is_err() {
            return Ok(());
        }
        let vol = String::from_utf16_lossy(&vol);
        let Some(guid) = vol.find('{').and_then(|a| vol[a..].find('}').map(|b| vol[a..a + b + 1].to_string())) else { return Ok(()) };
        let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}"));
        let dword = |name: &str| {
            let (mut v, mut len) = (0u32, 4u32);
            RegGetValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some((&mut v as *mut u32).cast()), Some(&mut len))
                .ok()
                .ok()
                .map(|_| v)
        };
        if dword("NukeOnDelete") == Some(1) {
            return Err("This drive's Recycle Bin is set to delete files straight away, so it would be gone for good. Nothing was deleted.".into());
        }
        if let Some(mb) = dword("MaxCapacity")
            && mb > 0
            && size > mb as u64 * 1_048_576
        {
            return Err(format!(
                "It's bigger than this drive's Recycle Bin ({:.1} GB max), so Windows would delete it for good. Nothing was deleted.",
                mb as f64 / 1024.0
            ));
        }
    }
    Ok(())
}
#[cfg(not(windows))]
/// Linux / macOS: the system trash always keeps the file.
pub fn recycle_check(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Send a file to the Recycle Bin (tests delete outright), but only if it can
/// really land there.
pub(crate) fn discard(p: &Path) -> Result<(), String> {
    #[cfg(test)]
    return fs::remove_file(p).map_err(|e| e.to_string());
    #[cfg(not(test))]
    {
        recycle_check(p)?;
        trash::delete(p).map_err(|e| e.to_string())
    }
}

/// Safety check before touching an original: the new file must be a real,
/// playable video of a sensible length.
pub(crate) fn verify_output(edited: &Path, expected_secs: Option<f64>) -> Result<(), String> {
    let size = fs::metadata(edited).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("The edit came out empty, so the original was kept.".into());
    }
    let p = probe(&edited.to_string_lossy()).map_err(|_| "The edit couldn't be read back, so the original was kept.".to_string())?;
    if p.codec.is_empty() || p.duration <= 0.05 {
        return Err("The edit has no video, so the original was kept.".into());
    }
    if let Some(want) = expected_secs
        && (p.duration - want).abs() > want.max(1.0) * 0.25 + 1.5
    {
        return Err(format!(
            "The edit is {:.1}s but should be about {:.1}s, so the original was kept.",
            p.duration, want
        ));
    }
    Ok(())
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResult {
    pub deleted: Vec<String>,
    /// (path, reason)
    pub failed: Vec<(String, String)>,
}

/// Only videos that are actually in the library can be deleted: inside the
/// clips folder, or a file the user opened from elsewhere.
fn deletable(path: &Path, clips_dir: &Path, external: &[String], linked: &[String], nas_dir: &str) -> Result<(), String> {
    // An MP3 saved from Studio counts too, but only in the clips folder (where the Clips page shows it).
    let audio = is_saved_audio(path);
    if !is_video(path) && !audio {
        return Err("Not a video file".into());
    }
    let within = |root: &Path| match (path.canonicalize(), root.canonicalize()) {
        (Ok(p), Ok(c)) => p.starts_with(c),
        _ => false,
    };
    // Network folders have no Recycle Bin, so a delete there couldn't be undone.
    let on_network = path.to_string_lossy().starts_with(r"\\") || (!nas_dir.is_empty() && within(Path::new(nas_dir)));
    if on_network {
        return Err("It's on the NAS. Network folders have no Recycle Bin, so delete it on the NAS itself.".into());
    }
    let inside = within(clips_dir) || (!audio && linked.iter().any(|l| within(Path::new(l))));
    let listed = !audio && external.iter().any(|e| Path::new(e) == path);
    if inside || listed { Ok(()) } else { Err("Not part of your Hindsight library".into()) }
}

/// Where `path` sits inside Hindsight's clips folder ("Game/clip.mp4"), ignoring
/// case: the same place its NAS copy has.
pub fn rel_in(clips_dir: &Path, path: &str) -> Option<String> {
    let root = clips_dir.to_string_lossy().replace('/', "\\");
    let root = root.trim_end_matches('\\');
    let p = path.replace('/', "\\");
    let rest = p.get(root.len()..)?.strip_prefix('\\')?;
    (p.get(..root.len())?.eq_ignore_ascii_case(root) && !rest.is_empty() && !root.is_empty()).then(|| rest.replace('\\', "/"))
}

/// Move clips to the Recycle Bin (one batch, so Windows can restore them together).
pub fn delete_clips(paths: &[String], clips_dir: &Path, external: &[String], linked: &[String], nas_dir: &str) -> DeleteResult {
    let mut res = DeleteResult::default();
    let mut ok: Vec<PathBuf> = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if !path.exists() {
            res.deleted.push(p.clone()); // already gone: treat as done
            continue;
        }
        match deletable(path, clips_dir, external, linked, nas_dir).and_then(|_| if cfg!(test) { Ok(()) } else { recycle_check(path) }) {
            Ok(()) => ok.push(path.to_path_buf()),
            Err(e) => res.failed.push((p.clone(), e)),
        }
    }
    #[cfg(test)]
    let batch: Result<(), String> = ok.iter().try_for_each(|p| fs::remove_file(p).map_err(|e| e.to_string()));
    #[cfg(not(test))]
    let batch: Result<(), String> = trash::delete_all(&ok).map_err(|e| e.to_string());
    match batch {
        Ok(()) => res.deleted.extend(ok.iter().map(|p| p.to_string_lossy().into_owned())),
        Err(_) => {
            // Fall back to one by one, so one locked file doesn't block the rest.
            for p in ok {
                match discard(&p) {
                    Ok(()) => res.deleted.push(p.to_string_lossy().into_owned()),
                    Err(e) => res.failed.push((p.to_string_lossy().into_owned(), friendly_delete_error(&e))),
                }
            }
        }
    }
    res
}

fn friendly_delete_error(e: &str) -> String {
    if e.contains("32") || e.to_lowercase().contains("used by another process") {
        "It's open in another app".into()
    } else {
        e.to_string()
    }
}

/// Put files back from the Recycle Bin (newest deletion of each path).
#[cfg(not(target_os = "macos"))]
pub fn restore_clips(paths: &[String]) -> Result<usize, String> {
    let wanted: std::collections::HashSet<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let mut items: Vec<trash::TrashItem> = trash::os_limited::list()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|i| wanted.contains(&i.original_parent.join(&i.name)))
        .collect();
    // If the same path was deleted twice, restore only the latest.
    items.sort_by(|a, b| b.time_deleted.cmp(&a.time_deleted));
    let mut seen = std::collections::HashSet::new();
    items.retain(|i| seen.insert(i.original_parent.join(&i.name)));
    let n = items.len();
    if n == 0 {
        return Err("Those clips aren't in the Recycle Bin anymore.".into());
    }
    trash::os_limited::restore_all(items).map_err(|e| e.to_string())?;
    Ok(n)
}

/// macOS: the trash crate can't put files back from Finder's Trash.
#[cfg(target_os = "macos")]
pub fn restore_clips(_paths: &[String]) -> Result<usize, String> {
    Err("Undo isn't available on macOS yet: the clips are in the Trash, where Finder can put them back.".into())
}

/// Swap an edited file in for the original (original goes to the Recycle Bin).
/// Nothing is removed unless the edit checks out first.
/// A file's dates (modified, created), to put back on an edit of it.
pub fn dates_of(p: &Path) -> Option<(std::time::SystemTime, Option<std::time::SystemTime>)> {
    let m = fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.created().ok()))
}

/// Give an edit its clip's dates, so a trim keeps its place in the library
/// instead of jumping to today. 1 ms later, so players and thumbnails (which
/// go by the date) still see that the file changed.
/// Tries for up to 2 s; see `set_dates_patiently`.
pub fn set_dates(p: &Path, dates: (std::time::SystemTime, Option<std::time::SystemTime>)) -> bool {
    set_dates_patiently(p, dates, std::time::Duration::from_secs(2))
}

/// The same, trying again for up to `wait` while the file is busy: a NAS app reads
/// every new file as it appears, and while it does the date can't be changed (a trim
/// then stayed dated today and showed under Today). Checks the date really took,
/// and says in the log when it couldn't. True when it took.
pub fn set_dates_patiently(p: &Path, (modified, created): (std::time::SystemTime, Option<std::time::SystemTime>), wait: std::time::Duration) -> bool {
    let want = modified + std::time::Duration::from_millis(1);
    let until = std::time::Instant::now() + wait;
    let mut why;
    loop {
        match try_set_dates(p, want, created) {
            Ok(()) => return true,
            Err(e) => why = e,
        }
        if std::time::Instant::now() >= until || !p.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    crate::log!("[rewind] couldn't give {} its clip's date: {why}", p.display());
    false
}

fn try_set_dates(p: &Path, modified: std::time::SystemTime, created: Option<std::time::SystemTime>) -> Result<(), String> {
    let f = fs::OpenOptions::new().write(true).open(p).map_err(|e| e.to_string())?;
    let mut t = fs::FileTimes::new().set_modified(modified);
    #[cfg(windows)]
    if let Some(c) = created {
        use std::os::windows::fs::FileTimesExt;
        t = t.set_created(c);
    }
    #[cfg(not(windows))]
    let _ = created;
    // Some network folders won't take a created date: the modified one is what counts.
    if f.set_times(t).is_err() {
        f.set_times(fs::FileTimes::new().set_modified(modified)).map_err(|e| e.to_string())?;
    }
    drop(f);
    let got = fs::metadata(p).and_then(|m| m.modified()).map_err(|e| e.to_string())?;
    let off = got.duration_since(modified).or_else(|e| Ok::<_, ()>(e.duration())).unwrap_or_default();
    if off > std::time::Duration::from_secs(2) {
        return Err("the date didn't stick".into());
    }
    Ok(())
}

pub fn replace_original(original: &str, edited: &str, expected_secs: Option<f64>) -> Result<String, String> {
    let orig = Path::new(original);
    let edited_p = Path::new(edited);
    verify_output(edited_p, expected_secs)?;
    let target = orig.with_extension(ext_of(edited_p));
    discard(orig).map_err(|e| format!("Saved the edit as a new file, but couldn't recycle the original: {e}"))?;
    if target.exists() && target != orig {
        discard(&target)?;
    }
    rename_patiently(edited_p, &target).map_err(|e| format!("Couldn't move the edit into place: {e}"))?;
    Ok(target.to_string_lossy().into_owned())
}

/// Rename, trying again for a few seconds while Windows says the file is busy
/// ("Access is denied", "being used by another process"). A file just written,
/// above all on a NAS, is often still held for a moment: by the share itself, an
/// antivirus scan, or a player or thumbnail reading it.
pub(crate) fn rename_patiently(from: &Path, to: &Path) -> std::io::Result<()> {
    rename_patiently_for(from, to, std::time::Duration::from_secs(8))
}

/// `rename_patiently`, waiting up to `patience`. On the NAS the NAS app looks at
/// every new file as it appears (probe, thumbnail), which can hold it for longer.
pub(crate) fn rename_patiently_for(from: &Path, to: &Path, patience: std::time::Duration) -> std::io::Result<()> {
    let mut wait = std::time::Duration::from_millis(150);
    let until = std::time::Instant::now() + patience;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            // 5: access denied, 32: in use by another process, 33: part of it locked
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && std::time::Instant::now() < until => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(std::time::Duration::from_secs(1));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Part of the picture to keep, as fractions of the frame (0..1), e.g. a 9:16
/// slice from the middle of a 16:9 clip for Shorts.
#[derive(serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Keep the whole picture in a new shape instead of cutting it (x, y, w and h
    /// are then ignored).
    #[serde(default)]
    pub fit: Option<Fit>,
}

/// A new shape for the whole picture: `ratio` is width / height in pixels, and the
/// space around the picture is a blurred copy of it, or black.
#[derive(serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub ratio: f64,
    #[serde(default)]
    pub blur: bool,
}

/// The frame for a `ratio` that holds a `w` × `h` picture at full size, then shrunk
/// so its long side is no longer than the clip's (a 9:16 frame for a 1920 × 1080 clip
/// is 1080 × 1920, not 1920 × 3414), in even pixels.
pub fn fit_frame(ratio: f64, w: i64, h: i64) -> (i64, i64) {
    let even = |v: f64| ((v.round() as i64) / 2 * 2).max(2);
    let (w, h) = (w.max(2) as f64, h.max(2) as f64);
    let r = ratio.clamp(0.2, 5.0);
    let (fw, fh) = if r < w / h { (w, w / r) } else { (h * r, h) };
    let s = (w.max(h) / fw.max(fh)).min(1.0);
    (even(fw * s), even(fh * s))
}

/// The picture's size inside the frame: as big as fits, keeping its shape.
fn fit_inside(fw: i64, fh: i64, w: i64, h: i64) -> (i64, i64) {
    let even = |v: f64| ((v.round() as i64) / 2 * 2).max(2);
    let (w, h) = (w.max(2) as f64, h.max(2) as f64);
    if w / h >= fw as f64 / fh as f64 {
        (fw, even(fw as f64 * h / w).min(fh))
    } else {
        (even(fh as f64 * w / h).min(fw), fh)
    }
}

impl Crop {
    /// ffmpeg's crop filter for a `width` Ã— `height` video, in even pixels
    /// (encoders need even sizes), kept inside the frame.
    pub fn filter(&self, width: i64, height: i64) -> String {
        if let Some(fit) = self.fit {
            return fit.filter(width, height);
        }
        let even = |v: f64| ((v.round() as i64) / 2 * 2).max(2);
        let (w, h) = self.size(width, height);
        let x = even(self.x.clamp(0.0, 1.0) * width as f64).min(width - w).max(0);
        let y = even(self.y.clamp(0.0, 1.0) * height as f64).min(height - h).max(0);
        format!("crop={w}:{h}:{x}:{y}")
    }

    /// The size `filter` makes a `width` × `height` video.
    fn size(&self, width: i64, height: i64) -> (i64, i64) {
        if let Some(fit) = self.fit {
            return fit_frame(fit.ratio, width, height);
        }
        let even = |v: f64| ((v.round() as i64) / 2 * 2).max(2);
        (even((self.w.clamp(0.02, 1.0) * width as f64).min(width as f64)), even((self.h.clamp(0.02, 1.0) * height as f64).min(height as f64)))
    }

    /// The whole frame (or near enough): nothing to crop. A new shape is never whole.
    pub fn is_whole(&self) -> bool {
        self.fit.is_none() && self.x <= 0.002 && self.y <= 0.002 && self.w >= 0.998 && self.h >= 0.998
    }
}

impl Fit {
    /// The whole picture in the new frame, over a blurred copy of itself (small,
    /// softened and a little darker, then scaled up, as Make a Short does) or black.
    /// One input and one output, so it works after -vf and inside -filter_complex.
    pub fn filter(&self, width: i64, height: i64) -> String {
        let (fw, fh) = fit_frame(self.ratio, width, height);
        let (pw, ph) = fit_inside(fw, fh, width, height);
        if !self.blur {
            return format!("scale={pw}:{ph}:flags=lanczos,setsar=1,pad={fw}:{fh}:(ow-iw)/2:(oh-ih)/2:color=black");
        }
        let even = |v: i64| (v / 2 * 2).max(2);
        let (bw, bh) = (even(fw / 4), even(fh / 4));
        format!(
            "split=2[fitbg][fitfg];\
             [fitbg]scale={bw}:{bh}:force_original_aspect_ratio=increase,crop={bw}:{bh},gblur=sigma=10,colorchannelmixer=rr=0.78:gg=0.78:bb=0.78,scale={fw}:{fh},setsar=1[fitb];\
             [fitfg]scale={pw}:{ph}:flags=lanczos,setsar=1[fitf];\
             [fitb][fitf]overlay=(W-w)/2:(H-h)/2"
        )
    }
}

/// A part hidden in Studio: a plain screen with `text` instead of the picture, from `start`
/// to `end` (seconds of the original), without its sound too when `quiet`.
#[derive(serde::Deserialize, Clone, Debug)]
pub struct Hide {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub quiet: bool,
    /// Not a hidden part: the clip's keys drawn on it, in this corner ("left" or "right")
    #[serde(default)]
    pub keys: Option<String>,
}

/// `audio` with the hidden parts' sound silenced, on every track.
pub fn silence_hidden(path: &str, mut audio: AudioEdit, hides: &[Hide]) -> Result<AudioEdit, String> {
    let spans: Vec<[f64; 2]> = hides.iter().filter(|h| h.quiet).map(|h| [h.start, h.end]).collect();
    if !spans.is_empty() {
        audio.silence(probe(path)?.audio_tracks as usize, &spans);
    }
    Ok(audio)
}

/// Trim (or keep the whole clip), crop the picture and cover the hidden parts: the video has
/// to be re-encoded for that, in the clip's own format; audio edits apply too.
pub fn trim_cropped(path: &str, start: f64, end: f64, audio: &AudioEdit, crop: Option<Crop>, hides: &[Hide]) -> Result<String, String> {
    if end <= start {
        return Err("The end point has to be after the start point.".into());
    }
    let p = probe(path)?;
    if p.width <= 0 || p.height <= 0 {
        return Err("Couldn't read the video's size.".into());
    }
    let src = Path::new(path);
    let ext = match ext_of(src).as_str() {
        "mkv" | "mp4" | "webm" | "mov" => ext_of(src),
        _ => "mp4".into(),
    };
    let out = unique(src, if crop.is_some() { " (crop)" } else { " (trim)" }, &ext);
    let (ss, to) = (format!("{start:.3}"), format!("{end:.3}"));
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-ss", &ss, "-to", &to, "-i"]);
    args.push(path.into());
    let n = p.audio_tracks as usize;
    // The plain screens go on after the crop, so their words stay in the middle.
    let (w, h) = crop.map_or((p.width, p.height), |c| c.size(p.width, p.height));
    let mut look = crop.map_or("null".into(), |c| c.filter(p.width, p.height));
    // The keys go under them.
    let mut keys_file = Covers(Vec::new());
    if let Some(side) = hides.iter().find_map(|x| x.keys.as_deref()) {
        let spans = crate::keys::parse(&format_tag(path, crate::keys::TAG), p.duration);
        if spans.is_empty() {
            return Err("This clip has no keys to show.".into());
        }
        let file = std::env::temp_dir().join(format!("hindsight-keys-{}-{}.ass", std::process::id(), COVER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        keys_file.0.push(file.clone());
        fs::write(&file, crate::keys::subtitles(&spans, start, end - start, w, h, side == "right")).map_err(|e| format!("Couldn't draw the keys: {e}"))?;
        look = format!("{look},{}", crate::keys::filter(&file));
    }
    let mut graph = vec![format!("[0:v:0]{look}[c0]")];
    // A frame and a half more on both sides: never a glimpse of what's hidden.
    let pad = 1.5 / if p.fps > 1.0 { p.fps } else { 60.0 };
    let mut covers = Covers(Vec::new());
    for hide in hides.iter().filter(|x| x.keys.is_none() && x.end > start && x.start < end) {
        let k = covers.0.len();
        let file = std::env::temp_dir().join(format!("hindsight-cover-{}-{}.bgra", std::process::id(), COVER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        covers.0.push(file.clone());
        fs::write(&file, crate::native::away::cover_pixels(w as u32, h as u32, &hide.text)?).map_err(|e| format!("Couldn't make the hidden part: {e}"))?;
        args.extend(ffmpeg::args(&["-f", "rawvideo", "-pixel_format", "bgra", "-video_size", &format!("{w}x{h}"), "-i"]));
        args.push(file.into());
        let (from, to) = (hide.start - start - pad, hide.end - start + pad);
        graph.push(format!("[c{k}][{}:v]overlay=0:0:eof_action=repeat:enable='between(t,{from:.4},{to:.4})'[c{}]", k + 1, k + 1));
    }
    graph.push(format!("[c{}]null[v]", covers.0.len()));
    for i in 0..n {
        // The input starts at the cut (-ss before -i), so mute times shift by `start`.
        graph.push(format!("{}anull[a{i}]", audio.chain(i, start)));
    }
    args.extend(ffmpeg::args(&["-filter_complex", &graph.join(";"), "-map", "[v]"]));
    for i in 0..n {
        args.extend(ffmpeg::args(&["-map", &format!("[a{i}]"), &format!("-map_metadata:s:a:{i}"), &format!("0:s:a:{i}")]));
    }
    let gop = (p.fps.round() as i64).max(1).to_string();
    args.extend(venc(&p.codec, crate::encoders::Rate::Quality(20), &["-preset", "p5", "-cq", "20", "-b:v", "0", "-pix_fmt", "yuv420p"]));
    args.extend(ffmpeg::args(&["-g", &gop, "-c:a", "aac", "-b:a", "192k"]));
    args.extend(keep_track_names(path));
    if !keys_file.0.is_empty() {
        // They're in the picture now: not to be drawn twice.
        args.extend(ffmpeg::args(&["-metadata", &format!("{}=", crate::keys::TAG)]));
    }
    if ext == "mp4" {
        args.extend(ffmpeg::args(&["-movflags", "+faststart"]));
    }
    args.push(out.clone().into());
    finish(args, out)
}

/// The keys, kills and deaths noted with `from`, for an edit of it that keeps `pieces`: moved to where
/// they are now. The edit is fine without them. Nothing is written for a clip that has none.
/// `drawn`: the keys are in its picture now, so not to be drawn twice.
pub fn keep_notes(from: &str, made: &str, pieces: &[(f64, f64)], drawn: bool) {
    use crate::{autoclip::{DEATHS_TAG, KILLS_TAG}, keys::TAG};
    let [keys, kills, deaths] = format_tags(from, [TAG, KILLS_TAG, DEATHS_TAG]);
    let keys = if drawn { String::new() } else { keys };
    if keys.is_empty() && kills.is_empty() && deaths.is_empty() {
        return;
    }
    let done = probe(from).and_then(|p| {
        let mut tags = Vec::new();
        if !keys.is_empty() {
            tags.push((TAG, crate::keys::cut(&keys, p.duration, pieces)));
        }
        for (tag, own) in [(KILLS_TAG, &kills), (DEATHS_TAG, &deaths)] {
            if !own.is_empty() {
                tags.push((tag, crate::autoclip::cut_kills(own, p.duration, pieces)));
            }
        }
        set_format_tags(Path::new(made), &tags.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>())
    });
    if let Err(e) = done {
        crate::log!("[rewind] an edit's keys, kills and deaths weren't kept: {e}");
    }
}

/// The pictures of hidden parts, given to ffmpeg as files: deleted when it's done.
struct Covers(Vec<PathBuf>);
static COVER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Drop for Covers {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = fs::remove_file(f);
        }
    }
}

/// An H.264 + AAC MP4 that plays everywhere (audio tracks mixed into one).
/// One kept piece of a clip, cut exactly (as Save trim does), with the audio edits
/// and crop. Written next to the clip as "… (trim).ext". With anything hidden, every piece
/// is re-encoded the same way, so they still line up to be joined.
fn cut_piece(path: &str, start: f64, end: f64, audio: &AudioEdit, crop: Option<Crop>, hides: &[Hide]) -> Result<String, String> {
    let crop = crop.filter(|c| !c.is_whole());
    let out = if crop.is_some() || !hides.is_empty() { trim_cropped(path, start, end, audio, crop, hides)? } else { trim(path, start, end, true, audio)? };
    if !audio.is_empty() {
        refresh_mix_track(&out)?;
    }
    Ok(out)
}

/// The pieces of a clip that are kept (seconds of the original, in order), joined
/// into one clip: "… (cut).ext". Each piece is cut exactly; they're then joined
/// without re-encoding when they line up (the usual case: same clip, same settings),
/// else re-encoded together.
pub fn cut_joined(path: &str, pieces: &[(f64, f64)], audio: &AudioEdit, crop: Option<Crop>, hides: &[Hide]) -> Result<String, String> {
    // Pieces only split, with nothing cut out between them, are one piece.
    let mut whole: Vec<(f64, f64)> = Vec::new();
    for p in check_pieces(path, pieces)? {
        match whole.last_mut() {
            Some(last) if p.0 - last.1 < 0.001 => last.1 = p.1,
            _ => whole.push(p),
        }
    }
    let pieces = whole;
    if pieces.len() == 1 {
        return cut_piece(path, pieces[0].0, pieces[0].1, audio, crop, hides);
    }
    let src = Path::new(path);
    let mut parts: Vec<String> = Vec::new();
    let joined = (|| {
        for &(a, b) in &pieces {
            parts.push(cut_piece(path, a, b, audio, crop, hides)?);
        }
        let ext = ext_of(Path::new(&parts[0]));
        let out = unique(src, " (cut)", &ext);
        let total: f64 = pieces.iter().map(|(a, b)| b - a).sum();
        join_files(&parts, &out, total, &[])
    })();
    for p in &parts {
        let _ = fs::remove_file(p);
    }
    joined
}

/// Were these two recorded with the same settings, so they can play as one clip?
pub fn can_join(first: &str, second: &str) -> bool {
    let (Ok(a), Ok(b)) = (cut_info(first), cut_info(second)) else { return false };
    a.audio == b.audio && same_picture(&a, &b) && ext_of(Path::new(first)) == ext_of(Path::new(second)) && track_titles(first) == track_titles(second)
}

fn same_picture(a: &CutInfo, b: &CutInfo) -> bool {
    a.codec == b.codec && a.sig == b.sig && a.fps == b.fps
}

/// Like `can_join`, but a sound track only one of them has is fine (an app of its own that
/// wasn't open in the other): it's silent there. Tracks are told apart by name.
pub fn can_combine(first: &str, second: &str) -> bool {
    let (Ok(a), Ok(b)) = (cut_info(first), cut_info(second)) else { return false };
    let (x, y) = (track_titles(first), track_titles(second));
    let named = |t: &[String]| t.iter().enumerate().all(|(i, n)| !n.is_empty() && !t[..i].contains(n));
    same_picture(&a, &b) && ext_of(Path::new(first)) == ext_of(Path::new(second)) && (x == y && a.audio == b.audio || named(&x) && named(&y))
}

/// Each sound track's name and channels.
fn named_tracks(path: &str) -> Vec<(String, i64)> {
    let mut args = ffmpeg::args(&["-v", "error", "-select_streams", "a", "-show_entries", "stream=channels", "-of", "csv=p=0"]);
    args.push(path.into());
    let channels = ffmpeg::run("ffprobe", &args).unwrap_or_default();
    track_titles(path).into_iter().zip(channels.lines().map(|l| l.trim().parse().unwrap_or(2))).collect()
}

/// `part` with exactly these sound tracks, in this order: the ones it lacks are silent.
/// Its picture and own sound are copied. Written over it.
fn fill_tracks(part: &str, tracks: &[(String, i64)]) -> Result<(), String> {
    let own = track_titles(part);
    let len = probe(part)?.duration;
    let tmp = part_of(Path::new(part));
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
    args.push(part.into());
    let mut maps = ffmpeg::args(&["-map", "0:v:0"]);
    let mut silent = 0;
    for (i, (name, channels)) in tracks.iter().enumerate() {
        let (from, codec) = match own.iter().position(|t| t == name) {
            Some(n) => (format!("0:a:{n}"), "copy"),
            None => {
                silent += 1;
                let layout = if *channels == 1 { "mono" } else { "stereo" };
                args.extend(ffmpeg::args(&["-f", "lavfi", "-i", &format!("anullsrc=r=48000:cl={layout}")]));
                (format!("{silent}:a:0"), "aac")
            }
        };
        maps.extend(ffmpeg::args(&["-map", &from, &format!("-c:a:{i}"), codec, &format!("-metadata:s:a:{i}"), &format!("title={name}")]));
    }
    args.extend(maps);
    args.extend(ffmpeg::args(&["-c:v", "copy", "-t", &format!("{len:.3}")]));
    args.push(tmp.clone().into());
    ffmpeg::run("ffmpeg", &args).and_then(|_| fs::rename(&tmp, part).map_err(|e| e.to_string())).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Every picture as stored in the file: when it shows (seconds) and its checksum.
fn stored_frames(path: &str) -> Result<Vec<(f64, String)>, String> {
    let mut args = ffmpeg::args(&["-v", "error", "-copyts", "-i"]);
    args.push(path.into());
    args.extend(ffmpeg::args(&["-map", "0:v:0", "-c", "copy", "-copyts", "-f", "framehash", "-hash", "md5", "-"]));
    let text = ffmpeg::run("ffmpeg", &args)?;
    let tb = text.lines().find_map(|l| l.strip_prefix("#tb 0:")?.trim().split_once('/')).and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?)).ok_or("no time base")?;
    Ok(text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut c = l.split(',').map(str::trim);
            Some((c.nth(2)?.parse::<f64>().ok()? * tb, c.next_back()?.to_string()))
        })
        .collect())
}

/// Where `second` starts in `first` (seconds), when `first` ends with the very same pictures
/// `second` begins with: two saves of one replay buffer.
fn starts_inside(first: &[(f64, String)], second: &[(f64, String)]) -> Option<f64> {
    let at = first.iter().position(|f| second.first().is_some_and(|s| s.1 == f.1))?;
    let tail = &first[at..];
    let same = tail.len() >= 2 && tail.len() < second.len() && tail.iter().zip(second).all(|(a, b)| a.1 == b.1);
    (same && at > 0).then_some(tail[0].0)
}

/// Two clips that share footage as one: all of `first`, then `second` from where it ends.
/// `second` starts `lead` seconds into it. Saved as "… (joined)" next to `first`.
pub fn join_overlap(first: &str, second: &str, lead: f64) -> Result<String, String> {
    if !can_join(first, second) {
        return Err("These two were recorded with different settings, so they can't be joined. You can cut the repeat instead.".into());
    }
    let (a, b) = (probe(first)?.duration, probe(second)?.duration);
    let from = a - lead;
    if lead < 0.0 || from <= 0.0 || b - from < 0.5 {
        return Err("These two clips don't follow each other.".into());
    }
    join_pieces(&[(first, 0.0, a), (second, from, b)], first, |_| Vec::new())
}

/// Pieces of different clips (path, from, to) as one, saved as "… (joined)" next to `named`.
/// `tags`: what to write in it, from how long each piece came out.
fn join_pieces(pieces: &[(&str, f64, f64)], named: &str, tags: impl Fn(&[f64]) -> Vec<(&'static str, String)>) -> Result<String, String> {
    let mut parts: Vec<String> = Vec::new();
    let joined = (|| {
        for &(path, from, to) in pieces {
            parts.push(cut_piece(path, from, to, &AudioEdit::default(), None, &[])?);
        }
        let mut tracks: Vec<(String, i64)> = Vec::new();
        let own: Vec<_> = parts.iter().map(|p| named_tracks(p)).collect();
        if own.iter().any(|t| *t != own[0]) {
            for t in own.iter().flatten() {
                if !tracks.iter().any(|x| x.0 == t.0) {
                    tracks.push(t.clone());
                }
            }
            for (p, _) in parts.iter().zip(&own).filter(|(_, t)| **t != tracks) {
                fill_tracks(p, &tracks)?;
            }
        }
        if parts[1..].iter().any(|p| !can_join(&parts[0], p)) {
            return Err("The parts came out different, so they can't be joined.".into());
        }
        let out = unique(Path::new(named), " (joined)", &ext_of(Path::new(&parts[0])));
        let lens = parts.iter().map(|p| probe(p).map(|i| i.duration)).collect::<Result<Vec<_>, _>>()?;
        join_files(&parts, &out, pieces.iter().map(|(_, a, b)| b - a).sum(), &tags(&lens))
    })();
    for p in &parts {
        let _ = fs::remove_file(p);
    }
    joined
}

/// Whole clips one after another as one new clip, saved as "… (joined)" next to `named`.
/// What two of them both show (a clip saved soon after another starts a little before that one
/// ended) is in it once. It keeps the kills and deaths the clips are marked with, when all of them are,
/// and where each clip starts. Also returns how many seconds of each are in it.
pub fn join_clips(paths: &[String], named: &str) -> Result<(String, Vec<f64>), String> {
    use crate::autoclip::{kills_tag, parse_kills, DEATHS_TAG, KILLS_TAG};
    if paths.len() < 2 {
        return Err("Pick at least two clips to combine.".into());
    }
    if let Some(odd) = paths[1..].iter().find(|p| !can_combine(&paths[0], p)) {
        let name = Path::new(odd).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(format!("“{name}” was recorded with different settings, so it can't be combined with the others."));
    }
    // Only reading: the bar is for the cutting and joining after it.
    let quiet = ffmpeg::stage(0.0, 0.0);
    let frames: Vec<_> = paths.iter().map(|p| stored_frames(p).unwrap_or_default()).collect();
    drop(quiet);
    let (mut pieces, mut kills, mut deaths, mut joins, mut marked) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), true);
    for (i, p) in paths.iter().enumerate() {
        let info = probe(p)?;
        // The earlier one's end is cut, not the later one's start: that starts on a whole
        // picture, so nothing is re-encoded. Half a frame early, to land between two.
        let to = match frames.get(i + 1).and_then(|next| starts_inside(&frames[i], next)) {
            Some(t) if t > 0.5 => t - 0.5 / info.fps.max(1.0),
            _ => info.duration,
        };
        let [own, died] = format_tags(p, [KILLS_TAG, DEATHS_TAG]).map(|t| parse_kills(&t, info.duration));
        marked &= !own.is_empty() || !died.is_empty();
        kills.push(own.into_iter().filter(|k| *k <= to).collect::<Vec<_>>());
        deaths.push(died.into_iter().filter(|k| *k <= to).collect::<Vec<_>>());
        // One that was combined itself brings its own.
        joins.push(info.joins.into_iter().filter(|j| *j < to).collect::<Vec<_>>());
        pieces.push((p.as_str(), 0.0, to));
    }
    // A Counter-Strike 2 clip without marks has no kills; any other may just not say.
    marked |= Path::new(named).parent().and_then(Path::file_name).is_some_and(|f| f.eq_ignore_ascii_case("Counter-strike 2"));
    let made = join_pieces(&pieces, named, |lens| {
        let starts: Vec<f64> = lens.iter().scan(0.0, |at, l| Some(std::mem::replace(at, *at + l))).collect();
        let moved = |lists: &[Vec<f64>]| -> Vec<f64> { lists.iter().zip(&starts).flat_map(|(l, at)| l.iter().map(move |t| t + at)).collect() };
        let total = lens.iter().sum();
        let mut all = [moved(&joins), starts[1..].to_vec()].concat();
        all.sort_by(f64::total_cmp);
        let mut tags = vec![(JOINS_TAG, kills_tag(total, &all))];
        if marked {
            for (tag, lists) in [(KILLS_TAG, &kills), (DEATHS_TAG, &deaths)] {
                let all = moved(lists);
                if !all.is_empty() {
                    tags.push((tag, kills_tag(total, &all)));
                }
            }
        }
        tags
    })?;
    Ok((made, pieces.iter().map(|p| p.2).collect()))
}

/// Like `cut_joined`, but each join is a speed ramp (ramp.rs) instead of a hard cut:
/// the pieces are cut as usual, then one pass ramps the sides next to each join and
/// joins them, every sound track kept (with its name). Re-encoded in the clip's codec.
pub fn cut_ramped(path: &str, pieces: &[(f64, f64)], audio: &AudioEdit, crop: Option<Crop>, shape: crate::ramp::Shape, hides: &[Hide]) -> Result<String, String> {
    let pieces = check_pieces(path, pieces)?;
    if pieces.len() == 1 {
        return cut_piece(path, pieces[0].0, pieces[0].1, audio, crop, hides);
    }
    let src = Path::new(path);
    let mut parts: Vec<String> = Vec::new();
    let made = (|| {
        for &(a, b) in &pieces {
            parts.push(cut_piece(path, a, b, audio, crop, hides)?);
        }
        let info = probe(&parts[0])?;
        let titles = track_titles(&parts[0]);
        let tracks = info.audio_tracks as usize;
        let fps = if info.fps > 1.0 { info.fps } else { 60.0 };
        let n = parts.len();
        let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y"]);
        for p in &parts {
            args.push("-i".into());
            args.push(p.into());
        }
        let mut g = Vec::new();
        let mut total = 0.0;
        for (i, p) in parts.iter().enumerate() {
            let len = probe(p).map(|x| x.duration).unwrap_or(pieces[i].1 - pieces[i].0);
            let s = crate::ramp::Sides::new(len, i > 0, i + 1 < n, shape);
            total += s.out_len();
            g.push(format!("[{i}:v:0]setpts=PTS-STARTPTS[pv{i}]"));
            g.push(s.video(&format!("pv{i}"), &format!("v{i}"), fps));
            for t in 0..tracks {
                g.push(format!("[{i}:a:{t}]asetpts=PTS-STARTPTS[pa{i}x{t}]"));
                g.extend(s.audio(&format!("pa{i}x{t}"), &format!("a{i}x{t}"), &format!("p{i}t{t}")));
            }
        }
        let ins: String = (0..n).map(|i| format!("[v{i}]") + &(0..tracks).map(|t| format!("[a{i}x{t}]")).collect::<String>()).collect();
        let outs: String = "[vout]".to_string() + &(0..tracks).map(|t| format!("[aout{t}]")).collect::<String>();
        g.push(format!("{ins}concat=n={n}:v=1:a={tracks}{outs}"));
        args.extend(ffmpeg::args(&["-filter_complex", &g.join(";"), "-map", "[vout]"]));
        for t in 0..tracks {
            args.extend(ffmpeg::args(&["-map", &format!("[aout{t}]")]));
        }
        let codec = if ["h264", "hevc", "av1"].contains(&info.codec.as_str()) { info.codec.clone() } else { "h264".into() };
        args.extend(venc(&codec, crate::encoders::Rate::Quality(21), &["-preset", "p5", "-cq", "21", "-b:v", "0"]));
        if tracks > 0 {
            args.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k"]));
        }
        for (t, title) in titles.iter().enumerate().take(tracks) {
            if !title.is_empty() {
                args.push(format!("-metadata:s:a:{t}").into());
                args.push(format!("title={title}").into());
            }
        }
        let out = unique(src, " (cut)", &ext_of(Path::new(&parts[0])));
        let part = part_of(&out);
        args.push(part.clone().into());
        ffmpeg::run("ffmpeg", &args).map_err(|e| format!("The speed ramps couldn't be made: {e}"))?;
        if let Err(e) = verify_output(&part, Some(total)) {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
        publish(&part, &out)
    })();
    for p in &parts {
        let _ = fs::remove_file(p);
    }
    made
}

/// The kept parts joined, some of them sped through (`fast`, ramp.rs Through) instead of
/// played normally, and, with `shape`, speed ramps at the joins between two normal parts.
/// Every sound track kept (with its name). Re-encoded in the clip's codec.
/// `quiet`: which parts (in the order given) are silent; only a sped-through part can be.
#[allow(clippy::too_many_arguments)]
pub fn cut_segments(path: &str, segs: &[(f64, f64, f64)], quiet: &[bool], audio: &AudioEdit, crop: Option<Crop>, shape: Option<crate::ramp::Shape>, hides: &[Hide]) -> Result<String, String> {
    let mut order: Vec<((f64, f64, f64), bool)> = segs.iter().enumerate().map(|(i, s)| (*s, quiet.get(i).copied().unwrap_or(false))).collect();
    order.sort_by(|x, y| x.0.0.total_cmp(&y.0.0));
    let segs: Vec<(f64, f64, f64)> = order.iter().map(|x| x.0).collect();
    let quiet: Vec<bool> = order.iter().map(|x| x.1).collect();
    let pieces = check_pieces(path, &segs.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>())?;
    if pieces.len() != segs.len() {
        return Err("A part is too short to keep.".into());
    }
    let src = Path::new(path);
    let mut parts: Vec<String> = Vec::new();
    let made = (|| {
        for &(a, b) in &pieces {
            parts.push(cut_piece(path, a, b, audio, crop, hides)?);
        }
        let info = probe(&parts[0])?;
        let titles = track_titles(&parts[0]);
        let tracks = info.audio_tracks as usize;
        let fps = if info.fps > 1.0 { info.fps } else { 60.0 };
        let n = parts.len();
        let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y"]);
        for p in &parts {
            args.push("-i".into());
            args.push(p.into());
        }
        let mut g = Vec::new();
        let mut total = 0.0;
        for (i, p) in parts.iter().enumerate() {
            let len = probe(p).map(|x| x.duration).unwrap_or(pieces[i].1 - pieces[i].0);
            g.push(format!("[{i}:v:0]setpts=PTS-STARTPTS[pv{i}]"));
            let through = crate::ramp::Through::new(len, segs[i].2);
            match through {
                Some(t) => {
                    total += t.out_len();
                    g.push(t.video(&format!("pv{i}"), &format!("v{i}"), fps));
                    for k in 0..tracks {
                        g.push(format!("[{i}:a:{k}]asetpts=PTS-STARTPTS[pa{i}x{k}]"));
                        if quiet[i] {
                            // Silent: the same length, no sound.
                            g.extend(t.audio(&format!("pa{i}x{k}"), &format!("q{i}x{k}"), &format!("p{i}t{k}")));
                            g.push(format!("[q{i}x{k}]volume=0[a{i}x{k}]"));
                        } else {
                            g.extend(t.audio(&format!("pa{i}x{k}"), &format!("a{i}x{k}"), &format!("p{i}t{k}")));
                        }
                    }
                }
                None => {
                    // Ramps at the joins between two normal parts (as without sped-through parts),
                    // not into or out of a sped-through one.
                    let ramp_in = i > 0 && !is_fast(&segs[i - 1]);
                    let ramp_out = i + 1 < n && !is_fast(&segs[i + 1]);
                    let s = match shape {
                        Some(sh) => crate::ramp::Sides::new(len, ramp_in, ramp_out, sh),
                        None => crate::ramp::Sides { len, a: 0.0, b: 0.0, peak: 1.0, blur: false },
                    };
                    total += s.out_len();
                    if s.a > 0.0 || s.b > 0.0 {
                        g.push(s.video(&format!("pv{i}"), &format!("v{i}"), fps));
                    } else {
                        // Normal speed: an even frame rate like the others, so they join cleanly.
                        g.push(format!("[pv{i}]fps={fps:.5}[v{i}]"));
                    }
                    for k in 0..tracks {
                        g.push(format!("[{i}:a:{k}]asetpts=PTS-STARTPTS[pa{i}x{k}]"));
                        g.extend(s.audio(&format!("pa{i}x{k}"), &format!("a{i}x{k}"), &format!("p{i}t{k}")));
                    }
                }
            }
        }
        let ins: String = (0..n).map(|i| format!("[v{i}]") + &(0..tracks).map(|t| format!("[a{i}x{t}]")).collect::<String>()).collect();
        let outs: String = "[vout]".to_string() + &(0..tracks).map(|t| format!("[aout{t}]")).collect::<String>();
        g.push(format!("{ins}concat=n={n}:v=1:a={tracks}{outs}"));
        args.extend(ffmpeg::args(&["-filter_complex", &g.join(";"), "-map", "[vout]"]));
        for t in 0..tracks {
            args.extend(ffmpeg::args(&["-map", &format!("[aout{t}]")]));
        }
        let codec = if ["h264", "hevc", "av1"].contains(&info.codec.as_str()) { info.codec.clone() } else { "h264".into() };
        args.extend(venc(&codec, crate::encoders::Rate::Quality(21), &["-preset", "p5", "-cq", "21", "-b:v", "0"]));
        if tracks > 0 {
            args.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k"]));
        }
        for (t, title) in titles.iter().enumerate().take(tracks) {
            if !title.is_empty() {
                args.push(format!("-metadata:s:a:{t}").into());
                args.push(format!("title={title}").into());
            }
        }
        let out = unique(src, " (cut)", &ext_of(Path::new(&parts[0])));
        let part = part_of(&out);
        args.push(part.clone().into());
        ffmpeg::run("ffmpeg", &args).map_err(|e| format!("The sped-up parts couldn't be made: {e}"))?;
        if let Err(e) = verify_output(&part, Some(total)) {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
        publish(&part, &out)
    })();
    for p in &parts {
        let _ = fs::remove_file(p);
    }
    made
}

/// A part to speed through (its top speed is faster than normal).
fn is_fast(seg: &(f64, f64, f64)) -> bool {
    seg.2 > 1.0
}

/// How long `cut_segments` makes it: parts, sped-through parts and ramps counted.
pub fn segments_len(segs: &[(f64, f64, f64)], shape: Option<crate::ramp::Shape>) -> f64 {
    let n = segs.len();
    (0..n)
        .map(|i| {
            let len = (segs[i].1 - segs[i].0).max(0.0);
            if let Some(t) = crate::ramp::Through::new(len, segs[i].2) {
                return t.out_len();
            }
            match shape {
                Some(sh) => crate::ramp::Sides::new(len, i > 0 && !is_fast(&segs[i - 1]), i + 1 < n && !is_fast(&segs[i + 1]), sh).out_len(),
                None => len,
            }
        })
        .sum()
}

/// Each kept piece as a clip of its own: "… (part 1).ext", "… (part 2).ext"…
pub fn cut_separately(path: &str, pieces: &[(f64, f64)], audio: &AudioEdit, crop: Option<Crop>, hides: &[Hide]) -> Result<Vec<String>, String> {
    let pieces = check_pieces(path, pieces)?;
    let src = Path::new(path);
    let mut out = Vec::new();
    for (i, &(a, b)) in pieces.iter().enumerate() {
        let made = cut_piece(path, a, b, audio, crop, hides)?;
        let to = unique(src, &format!(" (part {})", i + 1), &ext_of(Path::new(&made)));
        rename_patiently(Path::new(&made), &to).map_err(|e| format!("Couldn't name piece {}: {e}", i + 1))?;
        let to = to.to_string_lossy().into_owned();
        keep_notes(path, &to, &[(a, b)], hides.iter().any(|h| h.keys.is_some()));
        out.push(to);
    }
    Ok(out)
}

/// Pieces in order, inside the clip, at least a tenth of a second long, not overlapping.
fn check_pieces(path: &str, pieces: &[(f64, f64)]) -> Result<Vec<(f64, f64)>, String> {
    let len = probe(path).map(|p| p.duration).unwrap_or(f64::MAX);
    let mut v: Vec<(f64, f64)> = pieces.iter().map(|&(a, b)| (a.max(0.0), b.min(len))).filter(|(a, b)| b - a >= 0.1).collect();
    v.sort_by(|x, y| x.0.total_cmp(&y.0));
    if v.is_empty() {
        return Err("Nothing is kept: every part is cut out.".into());
    }
    if v.windows(2).any(|w| w[1].0 < w[0].1 - 0.001) {
        return Err("Two of the kept parts overlap.".into());
    }
    Ok(v)
}

/// Join video files one after another into `out`: copied when they line up, else
/// re-encoded. Checked to be about `total` seconds long before it's kept. `tags` are written in it.
fn join_files(parts: &[String], out: &Path, total: f64, tags: &[(&str, String)]) -> Result<String, String> {
    let list = std::env::temp_dir().join(format!("hindsight-join-{}-{}.txt", std::process::id(), parts.len()));
    let text: String = parts.iter().map(|p| format!("file '{}'\n", p.replace('\'', r"'\''"))).collect();
    fs::write(&list, text).map_err(|e| e.to_string())?;
    let part = part_of(out);
    let run = |copy: bool| -> Result<(), String> {
        let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"]);
        args.push(list.clone().into());
        if copy {
            args.extend(ffmpeg::args(&["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"]));
        } else {
            let codec = probe(&parts[0]).map(|p| p.codec).unwrap_or_else(|_| "h264".into());
            let codec = if ["h264", "hevc", "av1"].contains(&codec.as_str()) { codec } else { "h264".into() };
            args.extend(ffmpeg::args(&["-map", "0:v:0", "-map", "0:a?"]));
            args.extend(venc(&codec, crate::encoders::Rate::Quality(21), &["-preset", "p5", "-cq", "21", "-b:v", "0"]));
            args.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k"]));
        }
        if !tags.is_empty() && ext_of(out) == "mp4" {
            args.extend(ffmpeg::args(&["-movflags", "+faststart+use_metadata_tags"]));
        }
        for (key, value) in tags {
            args.extend(ffmpeg::args(&["-metadata", &format!("{key}={value}")]));
        }
        args.push(part.clone().into());
        ffmpeg::run("ffmpeg", &args).map(|_| ())?;
        verify_output(&part, Some(total))
    };
    let made = run(true).or_else(|e| {
        crate::log!("[rewind] joining by copy didn't work ({e}); re-encoding the pieces together");
        let _ = fs::remove_file(&part);
        run(false)
    });
    let _ = fs::remove_file(&list);
    match made {
        Ok(()) => publish(&part, out),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(format!("Couldn't join the pieces: {e}"))
        }
    }
}

pub fn export_h264(path: &str, audio: &AudioEdit, crop: Option<Crop>) -> Result<String, String> {
    export_h264_vf(path, unique(Path::new(path), " (H.264)", "mp4"), audio, crop)
}

/// An MP4 to share that is no bigger than the clip: H.264 video is copied as it
/// is (only the sound is mixed into one track), anything else is re-encoded with
/// its bitrate capped at the clip's own. A plain quality setting turned a 38 MB
/// AV1 clip into a bigger H.264 file.
pub fn shareable_mp4(path: &str, out: PathBuf) -> Result<String, String> {
    let info = probe(path)?;
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-i"]);
    args.push(path.into());
    map_mixed_audio(&mut args, path, info.audio_tracks, &AudioEdit::default());
    if info.codec == "h264" {
        args.extend(ffmpeg::args(&["-c:v", "copy"]));
    } else {
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        // The whole file's bitrate, less the 192k of sound that goes back in.
        let kbps = if info.duration > 0.5 { (size as f64 * 8.0 / info.duration / 1000.0) as u64 } else { 0 };
        let video = kbps.saturating_sub(192).max(800);
        let (max, buf) = (format!("{video}k"), format!("{}k", video * 2));
        let rate = crate::encoders::Rate::Bitrate { kbps: video, max_kbps: video, buf_kbps: video * 2 };
        args.extend(venc("h264", rate, &["-preset", "p5", "-cq", "21", "-b:v", "0", "-maxrate", &max, "-bufsize", &buf, "-pix_fmt", "yuv420p"]));
    }
    args.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]));
    args.push(out.clone().into());
    finish(args, out)
}

/// What a Short is made from: the whole clip, or Studio's trim (its kept pieces, with
/// the parts sped through and the join style, as Save makes them).
pub struct ShortFrom<'a> {
    pub pieces: Option<&'a [(f64, f64)]>,
    pub fast: &'a [f64],
    pub quiet: &'a [bool],
    pub shape: Option<crate::ramp::Shape>,
    pub hides: &'a [Hide],
}

/// A vertical 9:16 copy for Shorts, TikTok and Reels (short.rs): "… (Short).mp4" next to
/// the clip, H.264 with the sound mixed into one track. With a trim, the trim is made
/// first, exactly as Save makes it (under a hidden name, in the first 30% of the
/// progress bar), and the Short is made from that. `title` is a PNG laid at the top.
pub fn make_short(path: &str, from: &ShortFrom, audio: &AudioEdit, opts: &crate::short::Opts, title: Option<&[u8]>) -> Result<String, String> {
    let src = Path::new(path);
    let out = unique(src, " (Short)", "mp4");
    let Some(pieces) = from.pieces else {
        return short_pass(path, out, opts, audio, title);
    };
    let trimmed = {
        let _first = ffmpeg::stage(0.0, 0.3);
        if from.fast.len() == pieces.len() && from.fast.iter().any(|f| *f > 1.0) {
            let segs: Vec<(f64, f64, f64)> = pieces.iter().zip(from.fast).map(|(&(a, b), &f)| (a, b, f)).collect();
            cut_segments(path, &segs, from.quiet, audio, None, from.shape, from.hides)?
        } else if let Some(shape) = from.shape.filter(|_| pieces.len() > 1) {
            cut_ramped(path, pieces, audio, None, shape, from.hides)?
        } else {
            cut_joined(path, pieces, audio, None, from.hides)?
        }
    };
    // Out of sight straight away: the library skips names starting with a dot.
    let hidden = out.with_file_name(format!(".{} source.{}", out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), ext_of(Path::new(&trimmed))));
    let _ = fs::remove_file(&hidden);
    let src_now = match fs::rename(&trimmed, &hidden) {
        Ok(()) => hidden.to_string_lossy().into_owned(),
        Err(_) => trimmed.clone(),
    };
    let len = probe(&src_now).map(|p| p.duration).unwrap_or(0.0);
    let made = {
        let _second = ffmpeg::stage(len * 0.3, 0.7);
        // The trim already has the sound changes in it.
        short_pass(&src_now, out, opts, &AudioEdit::default(), title)
    };
    let _ = fs::remove_file(&src_now);
    made
}

/// The Short itself, from `path` (all of it) into `out`.
fn short_pass(path: &str, out: PathBuf, opts: &crate::short::Opts, audio: &AudioEdit, title: Option<&[u8]>) -> Result<String, String> {
    let info = probe(path)?;
    if info.width < 16 || info.height < 16 {
        return Err("This clip has no picture to make a Short from.".into());
    }
    // The title, as a picture for ffmpeg to lay on top (it draws no text itself here).
    let title_file = match title.filter(|t| !t.is_empty()) {
        Some(png) => {
            let f = out.with_file_name(format!(".{} title.png", out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()));
            fs::write(&f, png).map_err(|e| format!("Couldn't make the title: {e}"))?;
            Some(f)
        }
        None => None,
    };
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-i"]);
    args.push(path.into());
    if let Some(t) = &title_file {
        args.push("-i".into());
        args.push(t.into());
    }
    let mut graph = crate::short::graph(info.width as u32, info.height as u32, info.fps, opts, title_file.is_some());
    let tracks = tracks_to_mix(path, info.audio_tracks as usize);
    if !tracks.is_empty() {
        graph.push(';');
        graph.push_str(&mix_graph(&tracks, |i| audio.chain(i, 0.0), "a"));
    }
    args.extend(ffmpeg::args(&["-filter_complex", &graph, "-map", "[v]"]));
    if !tracks.is_empty() {
        args.extend(ffmpeg::args(&["-map", "[a]"]));
    }
    args.extend(venc("h264", crate::encoders::Rate::Quality(21), &["-preset", "p5", "-cq", "21", "-b:v", "0", "-pix_fmt", "yuv420p"]));
    if !tracks.is_empty() {
        args.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k"]));
    }
    args.extend(ffmpeg::args(&["-movflags", "+faststart"]));
    args.push(out.clone().into());
    let made = finish(args, out);
    if let Some(t) = title_file {
        let _ = fs::remove_file(t);
    }
    made
}

fn export_h264_vf(path: &str, out: PathBuf, audio: &AudioEdit, crop: Option<Crop>) -> Result<String, String> {
    let info = probe(path)?;
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-i"]);
    args.push(path.into());
    map_mixed_audio(&mut args, path, info.audio_tracks, audio);
    if let Some(c) = crop.filter(|c| !c.is_whole()) {
        args.extend(ffmpeg::args(&["-vf", &c.filter(info.width, info.height)]));
    }
    args.extend(venc("h264", crate::encoders::Rate::Quality(21), &["-preset", "p5", "-cq", "21", "-b:v", "0", "-pix_fmt", "yuv420p"]));
    args.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]));
    args.push(out.clone().into());
    finish(args, out)
}

/// Just the sound of [start, end] as an MP3: every track mixed into one, or
/// one track on its own (`track`). Audio edits (mutes, volume) are applied.
/// `label` names the file, e.g. "Clip (Microphone).mp3".
pub fn export_audio(path: &str, start: f64, end: f64, track: Option<usize>, label: &str, audio: &AudioEdit) -> Result<String, String> {
    let label: String = label.chars().filter(|c| c.is_alphanumeric() || " -_&".contains(*c)).collect();
    let label = label.trim();
    let suffix = if label.is_empty() { " (audio)".to_string() } else { format!(" ({label})") };
    audio_into(path, start, end, track, audio, 256, unique(Path::new(path), &suffix, "mp3"))
}

/// export_audio's MP3 as `out`, at `kbps`.
pub fn audio_into(path: &str, start: f64, end: f64, track: Option<usize>, audio: &AudioEdit, kbps: u32, out: PathBuf) -> Result<String, String> {
    let info = probe(path)?;
    let n = info.audio_tracks as usize;
    if n == 0 {
        return Err("This clip has no audio.".into());
    }
    if track.is_some_and(|i| i >= n) {
        return Err("That audio track isn't in this clip.".into());
    }
    let start = start.max(0.0);
    let end = if end > start + 0.05 { end } else { info.duration };
    let (ss, to) = (format!("{start:.3}"), format!("{end:.3}"));
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-ss", &ss, "-to", &to, "-i"]);
    args.push(path.into());
    // The input starts at the cut (-ss before -i), so mute times shift by `start`.
    let graph = match track {
        Some(i) => format!("{}anull[out]", audio.chain(i, start)),
        None => mix_graph(&tracks_to_mix(path, n), |i| audio.chain(i, start), "out"),
    };
    args.extend(ffmpeg::args(&["-filter_complex", &graph, "-map", "[out]", "-vn", "-c:a", "libmp3lame", "-b:a", &format!("{kbps}k")]));
    args.push(out.clone().into());
    finish(args, out)
}

/// An MP3 edited in Studio: the parts kept (seconds of the original), joined, with
/// its volume and muted stretches, as a new MP3 next to it ("… (trim).mp3").
pub fn edit_mp3(path: &str, pieces: &[(f64, f64)], audio: &AudioEdit, suffix: &str) -> Result<String, String> {
    let info = probe(path)?;
    if info.audio_tracks == 0 {
        return Err("This file has no sound.".into());
    }
    let pieces: Vec<(f64, f64)> = pieces.iter().map(|&(a, b)| (a.max(0.0), b.min(if info.duration > 0.0 { info.duration } else { b }))).filter(|(a, b)| b - a > 0.05).collect();
    if pieces.is_empty() {
        return Err("Nothing is left to save.".into());
    }
    let out = unique(Path::new(path), suffix, "mp3");
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-i"]);
    args.push(path.into());
    args.extend(ffmpeg::args(&["-filter_complex", &mp3_graph(&pieces, audio), "-map", "[out]", "-vn", "-c:a", "libmp3lame", "-b:a", "256k"]));
    args.push(out.clone().into());
    finish(args, out)
}

/// The sound's edit (on the whole file, so mute times stay as they are), then each
/// kept piece, joined.
fn mp3_graph(pieces: &[(f64, f64)], audio: &AudioEdit) -> String {
    let n = pieces.len();
    let mut g = audio.chain(0, 0.0);
    if n == 1 {
        let (a, b) = pieces[0];
        g.push_str(&format!("atrim={a:.3}:{b:.3},asetpts=PTS-STARTPTS[out]"));
        return g;
    }
    g.push_str(&format!("asplit={n}{}", (0..n).map(|i| format!("[s{i}]")).collect::<String>()));
    for (i, (a, b)) in pieces.iter().enumerate() {
        g.push_str(&format!(";[s{i}]atrim={a:.3}:{b:.3},asetpts=PTS-STARTPTS[p{i}]"));
    }
    g.push_str(&format!(";{}concat=n={n}:v=0:a=1[out]", (0..n).map(|i| format!("[p{i}]")).collect::<String>()));
    g
}

/// Fit under `target_mb` (e.g. Discord's limit). Drops to 720p when the bitrate gets low.
pub fn compress(path: &str, target_mb: u32, audio: &AudioEdit, crop: Option<Crop>) -> Result<String, String> {
    compress_vf(path, target_mb, unique(Path::new(path), &format!(" ({target_mb} MB)"), "mp4"), audio, crop)
}

pub fn compress_into(path: &str, target_mb: u32, out: PathBuf, audio: &AudioEdit) -> Result<String, String> {
    compress_vf(path, target_mb, out, audio, None)
}

fn compress_vf(path: &str, target_mb: u32, out: PathBuf, audio: &AudioEdit, crop: Option<Crop>) -> Result<String, String> {
    let info = probe(path)?;
    if info.duration <= 0.0 {
        return Err("Couldn't read the video length.".into());
    }
    let audio_kbps = if info.audio_tracks > 0 { 128.0 } else { 0.0 };
    let total_kbps = target_mb as f64 * 8.0 * 1024.0 * 0.93 / info.duration;
    let mut video_kbps = (total_kbps - audio_kbps).max(300.0).round() as u64;
    // NVENC keeps to its bitrate; AMD's, Intel's and Windows' encoders can go over
    // on short or busy clips, so a file that's too big is made again, smaller.
    let limit = target_mb as u64 * 1024 * 1024;
    // Each try after the first is smaller: a lower bitrate, then fewer pixels (720p,
    // then 480p and 360p at 30 fps), which every encoder can fit.
    const STEPS: [(u32, bool); 4] = [(0, false), (720, false), (480, true), (360, true)];
    for (attempt, (max_h, fps30)) in STEPS.into_iter().enumerate() {
        let made = compress_once(path, &info, video_kbps, max_h, fps30, out.clone(), audio, crop)?;
        let size = fs::metadata(&made).map(|m| m.len()).unwrap_or(0);
        if crate::encoders::is_nvenc() || size <= limit || attempt + 1 == STEPS.len() {
            return Ok(made);
        }
        let _ = fs::remove_file(&made);
        let next = ((video_kbps as f64 * limit as f64 / size as f64 * 0.9) as u64).max(300);
        crate::log!("[rewind] compress made {size} bytes for a {limit}-byte target; again at {next} kbps, smaller");
        video_kbps = next;
    }
    unreachable!()
}

#[allow(clippy::too_many_arguments)]
fn compress_once(path: &str, info: &Probe, video_kbps: u64, max_h: u32, fps30: bool, out: PathBuf, audio: &AudioEdit, crop: Option<Crop>) -> Result<String, String> {
    let (b, buf) = (format!("{video_kbps}k"), format!("{}k", video_kbps * 2));
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-i"]);
    args.push(path.into());
    map_mixed_audio(&mut args, path, info.audio_tracks, audio);
    let mut vf = Vec::new();
    if let Some(c) = crop.filter(|c| !c.is_whole()) {
        vf.push(c.filter(info.width, info.height));
    }
    let cap = if max_h > 0 { max_h } else if video_kbps < 2500 { 720 } else { 0 };
    if cap > 0 && info.height > cap as i64 {
        vf.push(format!("scale=-2:'min({cap},ih)'"));
    }
    if fps30 && info.fps > 31.0 {
        vf.push("fps=30".to_string());
    }
    if !vf.is_empty() {
        args.extend(ffmpeg::args(&["-vf", &vf.join(",")]));
    }
    let rate = crate::encoders::Rate::Bitrate { kbps: video_kbps, max_kbps: video_kbps, buf_kbps: video_kbps * 2 };
    args.extend(venc("h264", rate, &["-preset", "p6", "-rc", "vbr", "-b:v", &b, "-maxrate", &b, "-bufsize", &buf, "-pix_fmt", "yuv420p"]));
    args.extend(ffmpeg::args(&["-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"]));
    args.push(out.clone().into());
    finish(args, out)
}

#[cfg(test)]
mod ts_tests {
    use super::*;

    #[test]
    fn typescript_files_are_not_clips_but_transport_streams_are() {
        let d = std::env::temp_dir().join(format!("hs-ts-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let code = d.join("api.ts");
        fs::write(&code, "import { invoke } from \"@tauri-apps/api/core\";\n".repeat(20)).unwrap();
        let mut packets = Vec::new();
        for _ in 0..4 {
            packets.push(0x47u8);
            packets.extend(std::iter::repeat(0xffu8).take(187));
        }
        let stream = d.join("replay.ts");
        fs::write(&stream, &packets).unwrap();
        let tiny = d.join("x.ts");
        fs::write(&tiny, [0x47u8]).unwrap();
        assert!(!is_video(&code));
        assert!(is_video(&stream));
        assert!(!is_video(&tiny));
        assert!(is_video(Path::new("C:\\nowhere\\clip.mkv")));
        let _ = fs::remove_dir_all(d);
    }
}

#[cfg(test)]
mod mix_tests {
    use super::*;
    fn t(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_master_track_next_to_only_a_mic_is_the_game_not_a_mix() {
        assert_eq!(mix_copy(&t(&["Master", "Microphone"])), None);
        assert_eq!(mix_copy(&t(&["All Audio", "Game", "Mic"])), Some(0));
        assert_eq!(mix_copy(&t(&["All audio", "Desktop audio", "Microphone", "Discord audio"])), Some(0));
        assert_eq!(mix_copy(&t(&["Master", "Game"])), Some(0));
        assert_eq!(mix_copy(&t(&["Desktop audio", "Microphone"])), None);
    }
}

#[cfg(test)]
mod tidy_tests {
    use super::*;

    #[test]
    fn a_folder_written_with_doubled_backslashes_is_the_same_folder() {
        assert_eq!(tidy_path(r"C:\\Users\\me\\Videos"), r"C:\Users\me\Videos");
        assert_eq!(tidy_path("C:/Users/me/Videos/"), r"C:\Users\me\Videos");
        assert_eq!(tidy_path(r"\\nas\clips\\OBS\"), r"\\nas\clips\OBS");
        assert_eq!(tidy_path(r"D:\"), r"D:\");
        assert_eq!(tidy_path("D:"), r"D:\");
        assert!(same_path(Path::new(r"C:\\Users\\Me\\Videos"), Path::new(r"c:\users\me\videos\")));
    }

    #[test]
    fn a_doubled_linked_folder_does_not_list_the_clips_folder_twice() {
        let tmp = std::env::temp_dir().join(format!("hs-tidy-{}", std::process::id()));
        let clips = tmp.join("Hindsight");
        std::fs::create_dir_all(clips.join("Desktop")).unwrap();
        std::fs::write(clips.join("Desktop").join("Desktop 2026-11-12 05-14-22.mkv"), b"x").unwrap();
        let doubled = tmp.to_string_lossy().replace('\\', "\\\\");
        let linked = [
            LinkedRoot { path: PathBuf::from(&doubled), label: "OBS".into() },
            LinkedRoot { path: tmp.clone(), label: "Videos".into() },
        ];
        let all = scan_all(&clips, &[], &[], &linked, "");
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(all.len(), 1, "{:?}", all.iter().map(|c| &c.path).collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A w × h grey picture: `lit` pixels are bright, the rest black.
    fn picture(w: usize, h: usize, lit: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| if lit(x, y) { 180 } else { 5 }).collect()
    }

    /// A file held open for a moment (like a NAS or antivirus does right after it's
    /// written): the rename waits for it instead of failing.
    #[cfg(windows)]
    #[test]
    fn rename_waits_for_a_file_held_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("hindsight-rename-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let (from, to) = (d.join("clip (trim).mp4"), d.join("clip.mp4"));
        fs::write(&from, b"edit").unwrap();
        // No sharing at all: renaming it is refused while this is open.
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&from).unwrap();
        assert!(fs::rename(&from, &to).is_err(), "held open, a plain rename fails");
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(600));
            drop(held);
        });
        rename_patiently(&from, &to).expect("renamed once it's let go");
        t.join().unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"edit");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn black_bars_are_cut_and_dark_scenes_are_not() {
        // 4:3 in 16:9: 20 black columns each side of a 160-wide picture.
        let px = picture(160, 90, |x, _| (20..140).contains(&x));
        let (x, y, w, h) = bars(&px, 160, 90).expect("side bars");
        assert!((x - 21.0 / 160.0).abs() < 1e-9 && y == 0.0 && (w - 118.0 / 160.0).abs() < 1e-9 && h == 1.0);
        // Letterbox: 10 black rows top and bottom.
        let px = picture(160, 90, |_, y| (10..80).contains(&y));
        let (_, y, w, h) = bars(&px, 160, 90).expect("top and bottom bars");
        assert!(w == 1.0 && (y - 11.0 / 90.0).abs() < 1e-9 && (h - 68.0 / 90.0).abs() < 1e-9);
        // Full picture, a black frame, a dark menu down one side only: left alone.
        assert_eq!(bars(&picture(160, 90, |_, _| true), 160, 90), None);
        assert_eq!(bars(&picture(160, 90, |_, _| false), 160, 90), None);
        assert_eq!(bars(&picture(160, 90, |x, _| x >= 30), 160, 90), None, "one side only: a dark UI, not bars");
        // A little text in a bar (a version number) still counts as a bar…
        let px = picture(160, 90, |x, y| (20..140).contains(&x) || (y == 85 && (145..158).contains(&x)));
        assert!(bars(&px, 160, 90).is_some(), "text in the bar");
        // …but a column with real picture down it doesn't.
        assert_eq!(bars(&picture(160, 90, |x, y| (20..140).contains(&x) || (x < 20 && y < 30)), 160, 90), None);
    }

    /// The sharp thumbnail: 960 px wide from a 1280 px clip, never wider than a small
    /// clip, with its own name, cut to the picture like the small one; the small one
    /// stays 480 px and the same file.
    #[test]
    fn sharp_thumbnails_are_960_wide_and_leave_the_small_one_alone() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("rewind-sharp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let cache = d.join("thumbs");
        fs::create_dir_all(&d).unwrap();
        let clip = |name: &str, size: &str, filter: &str| {
            let p = d.join(name);
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("smptehdbars=size={size}:rate=30"), "-t", "2", "-vf", filter, "-c:v", "mpeg4", "-q:v", "3"]);
            a.push(p.clone().into());
            ffmpeg::run("ffmpeg", &a).unwrap();
            p.to_string_lossy().into_owned()
        };
        let width = |p: &str| probe(p).unwrap().width;
        let big = clip("big.mkv", "1280x720", "null");
        let small = thumbnail(&big, &cache).unwrap();
        let sharp = thumbnail_sharp(&big, &cache).unwrap();
        assert_ne!(small, sharp);
        assert!(sharp.ends_with("-l-c.jpg"), "{sharp}");
        assert_eq!((width(&small), width(&sharp)), (480, 960));
        // Asked again: the same file, not made again.
        let made = fs::metadata(&sharp).unwrap().modified().unwrap();
        assert_eq!(thumbnail_sharp(&big, &cache).unwrap(), sharp);
        assert_eq!(fs::metadata(&sharp).unwrap().modified().unwrap(), made);
        assert_eq!(thumbnail(&big, &cache).unwrap(), small, "the small one is untouched");
        // A clip narrower than 960: as wide as the clip, not blown up.
        let narrow = clip("narrow.mkv", "640x360", "null");
        assert_eq!(width(&thumbnail_sharp(&narrow, &cache).unwrap()), 640);
        // 4:3 in a 16:9 frame: cut to the picture, like the small one.
        let boxed = clip("boxed.mkv", "960x720", "pad=1280:720:160:0:black");
        let cut = thumbnail_sharp(&boxed, &cache).unwrap();
        assert!(cut.ends_with("-l-c.jpg"), "{cut}");
        let w = width(&cut) as f64;
        assert!((w / probe(&cut).unwrap().height as f64 - 4.0 / 3.0).abs() < 0.05, "cut to 4:3, got {w} wide");
        // No half-made files left behind.
        assert!(fs::read_dir(&cache).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains(".part")));
        let _ = fs::remove_dir_all(&d);
    }

    /// Real thumbnails (HINDSIGHT_LIVE_THUMBS=<thumbs folder>): how many have bars.
    /// cargo test live_thumbnail_bars -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_thumbnail_bars() {
        crate::ffmpeg::init(None);
        let Ok(dir) = std::env::var("HINDSIGHT_LIVE_THUMBS") else { return };
        let (mut n, mut cut) = (0, 0);
        for e in fs::read_dir(dir).unwrap().flatten().take(400) {
            let p = e.path();
            if p.to_string_lossy().ends_with("-c.jpg") {
                continue;
            }
            n += 1;
            if let Some(b) = small_gray(&p).and_then(|px| bars(&px, BAR_W, BAR_H)) {
                cut += 1;
                if cut <= 15 {
                    println!("{} -> keep x {:.3} y {:.3} w {:.3} h {:.3}", p.display(), b.0, b.1, b.2, b.3);
                }
            }
        }
        println!("{cut} of {n} thumbnails have bars");
    }


    /// A real Medal clip (REWIND_MEDAL_CLIP=path): a copy is trimmed (keyframe and
    /// exact) and keeps its track names, so its "All Audio" copy is still found.
    #[test]
    #[ignore]
    fn live_medal_trim_keeps_track_names() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let src = std::env::var("REWIND_MEDAL_CLIP").unwrap();
        let dir = std::env::temp_dir().join(format!("rewind-medal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("medal.mp4");
        fs::copy(&src, &copy).unwrap();
        let p = copy.to_string_lossy().into_owned();
        assert_eq!(track_titles(&p), vec!["All Audio", "Game", "Mic"]);
        for exact in [false, true] {
            let out = trim(&p, 2.0, 6.0, exact, &AudioEdit::default()).unwrap();
            assert_eq!(track_titles(&out), vec!["All Audio", "Game", "Mic"], "exact: {exact}");
            assert_eq!(tracks_to_mix(&out, 3), vec![1, 2]);
            let _ = fs::remove_file(&out);
        }
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn track_names_come_from_title_name_or_a_real_handler_name() {
        let n = |v: serde_json::Value| track_name(&v);
        assert_eq!(n(serde_json::json!({ "title": "Game" })), "Game");
        assert_eq!(n(serde_json::json!({ "name": "All Audio", "handler_name": "SoundHandler" })), "All Audio");
        assert_eq!(n(serde_json::json!({ "handler_name": "All Audio" })), "All Audio");
        assert_eq!(n(serde_json::json!({ "handler_name": "SoundHandler" })), "");
        assert_eq!(n(serde_json::json!({})), "");
    }


    /// Against a running NAS app: REWIND_TEST_NAS_APP=http://localhost:8421 and
    /// REWIND_TEST_NAS_DIR=its clips folder (with at least one clip in a game folder).
    #[test]
    #[ignore]
    fn live_nas_app_thumbnail() {
        let app = std::env::var("REWIND_TEST_NAS_APP").unwrap();
        let dir = std::env::var("REWIND_TEST_NAS_DIR").unwrap();
        let clip = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().is_dir()).flat_map(|g| fs::read_dir(g.path()).unwrap().flatten()).map(|e| e.path()).find(|p| is_video(p)).unwrap();
        set_nas_app(&dir, &app);
        let cache = std::env::temp_dir().join(format!("rewind-nasthumb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&cache);
        let t = std::time::Instant::now();
        let out = thumbnail(&clip.to_string_lossy(), &cache).unwrap();
        let b = fs::read(&out).unwrap();
        println!("{} from the NAS app in {:?}: {} bytes", clip.display(), t.elapsed(), b.len());
        assert_eq!(&b[..2], &[0xff, 0xd8]);
        set_nas_app("", "");
        let _ = fs::remove_dir_all(&cache);
    }

    /// The real NAS, the way the app calls it (inside tauri's async runtime, on a
    /// blocking thread): REWIND_NAS_DIR=\NAS\clips REWIND_NAS_APP=http://NAS:8420
    #[test]
    #[ignore]
    fn live_real_nas_thumbnails() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let dir = std::env::var("REWIND_NAS_DIR").unwrap();
        let app = std::env::var("REWIND_NAS_APP").unwrap();
        set_nas_app(&dir, &app);
        let clips: Vec<PathBuf> = fs::read_dir(Path::new(&dir).join("VALORANT")).unwrap().flatten().map(|e| e.path()).filter(|p| is_video(p)).take(4).collect();
        let cache = std::env::temp_dir().join(format!("rewind-realthumb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&cache);
        for c in &clips {
            let (c, cache) = (c.to_string_lossy().into_owned(), cache.clone());
            let t = std::time::Instant::now();
            let r = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || thumbnail(&c, &cache)));
            println!("{:?} in {:?}", r.map(|x| x.map(|p| p.len())), t.elapsed());
        }
        set_nas_app("", "");
        let _ = fs::remove_dir_all(&cache);
    }

    /// How many NAS clips already have a thumbnail in the app's real cache.
    /// REWIND_NAS_DIR=\NAS\clips REWIND_CLIPS_DIR=C:\...\Rewind, run from a normal terminal.
    #[test]
    #[ignore]
    fn live_nas_thumb_count() {
        let nas = std::env::var("REWIND_NAS_DIR").unwrap();
        let clips = std::env::var("REWIND_CLIPS_DIR").unwrap();
        let cache = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("com.rewind.app").join("thumbs");
        set_twin(&nas, &clips);
        let (mut have, mut twin, mut missing) = (0, 0, Vec::new());
        for g in fs::read_dir(&nas).unwrap().flatten().filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.')) {
            for f in fs::read_dir(g.path()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_video(p)) {
                let p = f.to_string_lossy().into_owned();
                if thumbnail_path(&p, &cache).is_ok_and(|t| t.exists()) { have += 1 }
                else if twin_thumbnail(&p, &cache).is_some() { twin += 1 }
                else { missing.push(p) }
            }
        }
        println!("cache {}: own {have}, via this PC's copy {twin}, missing {}", cache.display(), missing.len());
        for m in missing.iter().take(5) { println!("  missing: {m}"); }
    }

    /// Thumbnails in the app's real cache for the clips under REWIND_DIR, and how long
    /// a missing one takes to make. Run from a normal terminal.
    #[test]
    #[ignore]
    fn live_dir_thumb_count() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let root = std::env::var("REWIND_DIR").unwrap();
        let cache = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("com.rewind.app").join("thumbs");
        let mut stack = vec![PathBuf::from(&root)];
        let (mut have, mut missing) = (0, Vec::new());
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { stack.push(p) } else if is_video(&p) && !is_sidecar(&p) {
                    let s = p.to_string_lossy().into_owned();
                    if thumbnail_path(&s, &cache).is_ok_and(|t| t.exists()) { have += 1 } else { missing.push(s) }
                }
            }
        }
        println!("have {have}, missing {}", missing.len());
        let tmp = std::env::temp_dir().join("rewind-dircount");
        for m in missing.iter().take(3) {
            let t = std::time::Instant::now();
            let r = thumbnail(m, &tmp);
            println!("  {m}: {:?} in {:?}", r.map(|_| "ok"), t.elapsed());
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    /// The mark key's tag is written into a saved clip without losing a track or its name.
    #[test]
    fn a_tag_is_written_in_place_and_read_back() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("rewind-tag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let clip = d.join("VALORANT 2026-12-05 21-04-11.mkv");
        let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-f", "lavfi", "-i", "sine=frequency=220:sample_rate=48000", "-t", "3", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "mpeg4", "-c:a", "aac", "-metadata:s:a:0", "title=Desktop audio", "-metadata:s:a:1", "title=Microphone"]);
        a.push(clip.clone().into());
        ffmpeg::run("ffmpeg", &a).unwrap();
        let p = clip.to_string_lossy().into_owned();
        assert_eq!(format_tag(&p, "HINDSIGHT_MARKS"), "");
        set_format_tag(&clip, "HINDSIGHT_MARKS", "12.5,3").unwrap();
        assert_eq!(format_tag(&p, "hindsight_marks"), "12.5,3");
        assert_eq!(track_titles(&p), vec!["Desktop audio", "Microphone"]);
        assert!(probe(&p).unwrap().duration > 2.5);
        assert!(!part_of(&clip).exists());
        let _ = fs::remove_dir_all(&d);
    }

    /// An MP3 edited in Studio: a trim, and two kept parts joined, come out as MP3s of
    /// the kept length, with a muted stretch, next to the original (which is untouched).
    #[test]
    fn an_mp3_trims_and_cuts_into_an_mp3() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("rewind-mp3edit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let song = d.join("song.mp3");
        let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100", "-t", "6", "-c:a", "libmp3lame", "-b:a", "128k"]);
        a.push(song.clone().into());
        ffmpeg::run("ffmpeg", &a).unwrap();
        let p = song.to_string_lossy().into_owned();
        let before = fs::metadata(&song).unwrap().len();
        let muted = AudioEdit(vec![crate::audio_edit::TrackEdit { gain_db: -6.0, mutes: vec![[1.0, 1.5]], ..Default::default() }]);
        let trim = edit_mp3(&p, &[(1.0, 3.0)], &muted, " (trim)").unwrap();
        assert!(trim.ends_with("song (trim).mp3"), "{trim}");
        let len = probe(&trim).unwrap().duration;
        assert!((len - 2.0).abs() < 0.15, "trim is {len} s");
        let cut = edit_mp3(&p, &[(0.5, 1.5), (4.0, 5.0)], &AudioEdit::default(), " (cut)").unwrap();
        assert!(cut.ends_with("song (cut).mp3"), "{cut}");
        let len = probe(&cut).unwrap().duration;
        assert!((len - 2.0).abs() < 0.15, "cut is {len} s");
        assert_eq!(probe(&cut).unwrap().width, 0);
        assert!(edit_mp3(&p, &[(7.0, 9.0)], &AudioEdit::default(), " (x)").is_err(), "nothing left past the end");
        assert_eq!(fs::metadata(&song).unwrap().len(), before);
        let _ = fs::remove_dir_all(&d);
    }

    /// A hidden ".name (trim).part.mkv" left by an earlier try (one Hindsight couldn't
    /// delete, Controlled folder access on) no longer stops the trim with "File exists".
    #[test]
    fn a_leftover_part_file_does_not_block_a_trim() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("rewind-leftover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let src = d.join("Siege 2026-12-05 02-50-11.mkv");
        let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-t", "4", "-c:v", "mpeg4"]);
        a.push(src.clone().into());
        ffmpeg::run("ffmpeg", &a).unwrap();
        let left = part_of(&d.join("Siege 2026-12-05 02-50-11 (trim).mkv"));
        fs::write(&left, b"half-written").unwrap();
        let out = trim(&src.to_string_lossy(), 1.0, 3.0, false, &AudioEdit::default()).unwrap();
        assert!(out.ends_with("Siege 2026-12-05 02-50-11 (trim).mkv"), "{out}");
        assert!(probe(&out).unwrap().duration > 1.0);
        assert!(!left.exists());
        let _ = fs::remove_dir_all(&d);
    }

    /// An older Hindsight clip gets its All audio track in place and keeps its date;
    /// an OBS-style clip (unnamed tracks) is left alone.
    #[test]
    fn older_clips_get_the_all_audio_track_but_only_hindsights_own() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("rewind-addmix-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let make = |name: &str, titles: &[&str]| {
            let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30"]);
            for _ in titles {
                a.extend(ffmpeg::args(&["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"]));
            }
            a.extend(ffmpeg::args(&["-t", "3", "-map", "0:v"]));
            for i in 0..titles.len() {
                a.extend(ffmpeg::args(&["-map", &format!("{}:a", i + 1)]));
            }
            a.extend(ffmpeg::args(&["-c:v", "mpeg4", "-c:a", "aac"]));
            for (i, t) in titles.iter().enumerate() {
                a.extend(ffmpeg::args(&[&format!("-metadata:s:a:{i}"), &format!("title={t}")]));
            }
            let p = d.join(name);
            a.push(p.clone().into());
            ffmpeg::run("ffmpeg", &a).unwrap();
            p.to_string_lossy().into_owned()
        };
        let ours = make("Desktop 2026-11-12 02-34-09 - ADMIN.mkv", &["Desktop audio", "Microphone", "Discord audio"]);
        let obs = make("OBS 2026-09-07 03-14-17.mkv", &["", ""]);
        let taken = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_794_000_000);
        fs::File::options().write(true).open(&ours).unwrap().set_modified(taken).unwrap();
        assert_eq!(add_mix_track(&ours), Ok(true));
        assert_eq!(track_titles(&ours), vec!["All audio", "Desktop audio", "Microphone", "Discord audio"]);
        assert_eq!(tracks_to_mix(&ours, 4), vec![1, 2, 3], "Hindsight's own mixes leave it out");
        let m = fs::metadata(&ours).unwrap().modified().unwrap();
        assert!(m.duration_since(taken).unwrap_or_default() < std::time::Duration::from_secs(2), "keeps its date");
        assert_eq!(add_mix_track(&ours), Ok(false), "not added twice");
        assert_eq!(add_mix_track(&obs), Ok(false), "an OBS file is left alone");
        assert_eq!(track_titles(&obs).len(), 2);
        let _ = fs::remove_dir_all(&d);
    }
    #[test]
    fn a_track_that_mixes_the_others_is_found_by_name() {
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(mix_copy(&t(&["All Audio", "Game", "Mic"])), Some(0));
        assert_eq!(mix_copy(&t(&["Game", "Mic", "Mix"])), Some(2));
        assert_eq!(mix_copy(&t(&["Desktop audio", "Microphone", "Discord"])), None);
        assert_eq!(mix_copy(&t(&["All Audio"])), None, "a lone track is just the sound");
        assert_eq!(mix_copy(&t(&["Mix", "Master", "Mic"])), None, "unsure: two candidates");
        assert_eq!(mix_copy(&t(&["", "", ""])), None);
    }

    /// A Medal-style clip: "All Audio" (loud here) plus the separate "Game" and
    /// "Mic" tracks (silent). Mixed sound must leave "All Audio" out, or the game
    /// and mic play twice.
    #[test]
    fn mixing_leaves_out_a_track_that_already_mixes_the_others() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("rewind-mixcopy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("medal.mp4");
        let mut a = ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo",
            "-t", "3", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:a",
            "-c:v", "mpeg4", "-c:a", "aac",
            "-metadata:s:a:0", "title=All Audio", "-metadata:s:a:1", "title=Game", "-metadata:s:a:2", "title=Mic",
        ]);
        a.push(clip.clone().into());
        ffmpeg::run("ffmpeg", &a).unwrap();
        let p = clip.to_string_lossy().into_owned();
        assert_eq!(track_titles(&p), vec!["All Audio", "Game", "Mic"]);
        assert_eq!(tracks_to_mix(&p, 3), vec![1, 2]);
        let mp3 = export_audio(&p, 0.0, 0.0, None, "all", &AudioEdit::default()).unwrap();
        let mut v = ffmpeg::args(&["-hide_banner", "-i"]);
        v.push(mp3.clone().into());
        v.extend(ffmpeg::args(&["-af", "volumedetect", "-f", "null", "-"]));
        let out = crate::ffmpeg::cmd("ffmpeg").args(&v).output().unwrap();
        let log = String::from_utf8_lossy(&out.stderr);
        let max: f64 = log.lines().find_map(|l| l.split("max_volume:").nth(1)).and_then(|s| s.trim().trim_end_matches(" dB").parse().ok()).unwrap();
        assert!(max < -50.0, "the All Audio copy was mixed in again (max {max} dB)");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A 6 s 720p60 test video with two audio tracks (like a real Hindsight clip).
    /// A 6 s, 60 fps clip like Hindsight's (keyframe every second, two audio
    /// tracks, video starting one frame in) in the given codec.
    fn rewind_like(dir: &Path, name: &str, vcodec: &str) -> String {
        crate::ffmpeg::init(None);
        fs::create_dir_all(dir).unwrap();
        let out = dir.join(name);
        let mut args = ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000",
            "-t", "6", "-map", "0:v", "-map", "1:a", "-map", "2:a",
            "-c:v", vcodec, "-g", "60", "-bf", "0", "-pix_fmt", "yuv420p", "-c:a", "aac",
            "-metadata:s:a:0", "title=Desktop audio", "-metadata:s:a:1", "title=Microphone",
            "-output_ts_offset", "0.017",
        ]);
        args.push(out.clone().into());
        ffmpeg::run("ffmpeg", &args).expect("make sample");
        out.to_string_lossy().into_owned()
    }

    /// MD5 of each decoded frame, `from` frame `skip` on, `n` frames.
    fn frame_hashes(path: &str, skip: usize, n: usize) -> Vec<String> {
        let mut a = ffmpeg::args(&["-v", "error", "-i"]);
        a.push(path.into());
        a.extend(ffmpeg::args(&["-map", "0:v:0", "-vf", &format!("trim=start_frame={skip}:end_frame={}", skip + n), "-f", "framemd5", "-"]));
        ffmpeg::run("ffmpeg", &a).unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect()
    }

    #[test]
    fn nas_clips_reuse_what_was_made_for_their_copy_on_this_pc() {
        set_twin("\\\\nas\\clips\\", "C:\\Videos\\Hindsight");
        assert_eq!(local_twin("\\\\NAS\\Clips\\VALORANT\\a.mkv").as_deref(), Some("C:\\Videos\\Hindsight\\VALORANT\\a.mkv"));
        assert_eq!(local_twin("D:\\Medal\\a.mp4"), None);
        set_twin("", "");
        assert_eq!(local_twin("\\\\nas\\clips\\VALORANT\\a.mkv"), None);
    }

    #[test]
    fn crop_is_even_and_inside_the_frame() {
        let c = Crop { x: 0.3, y: 0.0, w: 0.3164, h: 1.0, fit: None };
        assert_eq!(c.filter(1920, 1080), "crop=606:1080:576:0");
        // Off the edge: pulled back inside.
        assert_eq!(Crop { x: 0.9, y: 0.9, w: 0.5, h: 0.5, fit: None }.filter(1920, 1080), "crop=960:540:960:540");
        assert!(Crop { x: 0.0, y: 0.0, w: 1.0, h: 1.0, fit: None }.is_whole());
    }

    #[test]
    fn a_new_shape_keeps_the_whole_picture_in_an_even_frame() {
        // 9:16 from 1080p: the clip's long side, the picture across the middle.
        assert_eq!(fit_frame(9.0 / 16.0, 1920, 1080), (1080, 1920));
        assert_eq!(fit_inside(1080, 1920, 1920, 1080), (1080, 608));
        // Square and 4:5 keep the picture at full width.
        assert_eq!(fit_frame(1.0, 1920, 1080), (1920, 1920));
        assert_eq!(fit_frame(4.0 / 5.0, 1920, 1080), (1536, 1920));
        // Ultrawide: bars at the sides, never wider than the clip.
        assert_eq!(fit_frame(21.0 / 9.0, 1920, 1080), (1920, 822));
        assert_eq!(fit_inside(1920, 822, 1920, 1080), (1460, 822));
        let bars = Crop { x: 0.0, y: 0.0, w: 1.0, h: 1.0, fit: Some(Fit { ratio: 1.0, blur: false }) };
        assert!(!bars.is_whole());
        assert_eq!(bars.filter(1920, 1080), "scale=1920:1080:flags=lanczos,setsar=1,pad=1920:1920:(ow-iw)/2:(oh-ih)/2:color=black");
        let blur = Crop { fit: Some(Fit { ratio: 9.0 / 16.0, blur: true }), ..bars };
        let g = blur.filter(1920, 1080);
        assert!(g.starts_with("split=2[fitbg][fitfg];") && g.contains("gblur") && g.contains("scale=1080:1920,setsar=1[fitb]") && g.ends_with("overlay=(W-w)/2:(H-h)/2"), "{g}");
        // What Studio sends.
        let c: Crop = serde_json::from_str(r#"{"x":0,"y":0,"w":1,"h":1,"fit":{"ratio":0.5625,"blur":true}}"#).unwrap();
        assert_eq!(c.fit, Some(Fit { ratio: 0.5625, blur: true }));
        let old: Crop = serde_json::from_str(r#"{"x":0.25,"y":0,"w":0.5,"h":1}"#).unwrap();
        assert_eq!(old.fit, None);
    }

    #[test]
    fn fitted_saves_have_the_new_shape_and_the_audio() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("fit");
        let src = rewind_like(&d, "f.mkv", "hevc_nvenc");
        let whole = Crop { x: 0.0, y: 0.0, w: 1.0, h: 1.0, fit: None };
        // Blurred 9:16 through the trim, black-bar square through Export H.264 and Compress.
        let tall = trim_cropped(&src, 1.0, 4.0, &AudioEdit::default(), Some(Crop { fit: Some(Fit { ratio: 9.0 / 16.0, blur: true }), ..whole }), &[]).unwrap();
        let p = probe(&tall).unwrap();
        assert_eq!((p.width, p.height), (720, 1280));
        assert!((p.duration - 3.0).abs() < 0.1, "{}", p.duration);
        assert_eq!(p.audio_tracks, 2);
        let square = Some(Crop { fit: Some(Fit { ratio: 1.0, blur: false }), ..whole });
        let h264 = export_h264(&src, &AudioEdit::default(), square).unwrap();
        assert_eq!((probe(&h264).unwrap().width, probe(&h264).unwrap().height), (1280, 1280));
        let small = compress(&src, 8, &AudioEdit::default(), square).unwrap();
        let q = probe(&small).unwrap();
        assert_eq!(q.width, q.height, "{}x{}", q.width, q.height);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn cropped_trim_has_the_new_size_and_the_audio() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("crop");
        let src = rewind_like(&d, "c.mkv", "hevc_nvenc");
        let out = trim_cropped(&src, 1.0, 4.0, &AudioEdit::default(), Some(Crop { x: 0.25, y: 0.0, w: 0.5, h: 1.0, fit: None }), &[]).unwrap();
        let p = probe(&out).unwrap();
        assert_eq!((p.width, p.height), (640, 720));
        assert!((p.duration - 3.0).abs() < 0.1, "{}", p.duration);
        assert_eq!(p.audio_tracks, 2);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn overlapping_clips_join_without_the_repeat() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("overlap");
        let src = rewind_like(&d, "whole.mkv", "h264_nvenc");
        let len = probe(&src).unwrap().duration;
        let none = AudioEdit::default();
        // The first clip ends 1.5 s after the second starts.
        let (first, second) = (trim(&src, 0.0, len - 1.0, true, &none).unwrap(), trim(&src, len - 2.5, len, true, &none).unwrap());
        assert!(can_join(&first, &second));
        let made = join_overlap(&first, &second, len - 2.5).unwrap();
        let p = probe(&made).unwrap();
        assert!((p.duration - len).abs() < 0.15, "{} of {len}", p.duration);
        assert_eq!((p.audio_tracks, track_titles(&made)), (2, track_titles(&src)));
        assert!(made.contains(" (joined)"));
        assert!(Path::new(&first).exists() && Path::new(&second).exists());
        let mut a = ffmpeg::args(&["-v", "error", "-i"]);
        a.push(made.into());
        a.extend(ffmpeg::args(&["-f", "null", "-"]));
        assert!(ffmpeg::cmd("ffmpeg").args(&a).output().unwrap().stderr.is_empty(), "plays through the join");
        // One inside the other isn't joined.
        assert!(join_overlap(&src, &second, len - 2.5).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    /// Joins every clip in HINDSIGHT_JOIN (a folder of copies), by name.
    #[test]
    #[ignore]
    fn join_real_clips() {
        crate::ffmpeg::init(None);
        let mut list: Vec<String> = fs::read_dir(std::env::var("HINDSIGHT_JOIN").unwrap()).unwrap().map(|f| f.unwrap().path().to_string_lossy().into_owned()).collect();
        list.sort();
        let at = std::time::Instant::now();
        let (made, _) = join_clips(&list, &list[list.len() - 1]).unwrap();
        let sum: f64 = list.iter().map(|p| probe(p).unwrap().duration).sum();
        println!("{made}: {:.2} s of {sum:.2}, took {:.1} s", probe(&made).unwrap().duration, at.elapsed().as_secs_f64());
        let (at, thumbs) = (std::time::Instant::now(), PathBuf::from(std::env::var("HINDSIGHT_JOIN").unwrap() + "-thumbs"));
        println!("{} and {}, took {:.2} s", thumbnail(&made, &thumbs).unwrap(), thumbnail_sharp(&made, &thumbs).unwrap(), at.elapsed().as_secs_f64());
    }

    #[test]
    fn whole_clips_combine_in_the_order_given() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("combine");
        let src = rewind_like(&d, "whole.mkv", "h264_nvenc");
        let len = probe(&src).unwrap().duration;
        let none = AudioEdit::default();
        let one = trim(&src, 0.0, len / 2.0, true, &none).unwrap();
        let two = trim(&src, len / 2.0, len, true, &none).unwrap();
        for (p, k) in [(&one, 0.5), (&two, 1.0)] {
            let l = probe(p).unwrap().duration;
            set_format_tags(Path::new(p), &[(crate::autoclip::KILLS_TAG, &crate::autoclip::kills_tag(l, &[k]))]).unwrap();
        }
        set_format_tag(Path::new(&two), crate::autoclip::DEATHS_TAG, &crate::autoclip::kills_tag(probe(&two).unwrap().duration, &[1.2])).unwrap();
        let list = [one.clone(), two.clone(), one.clone()];
        let (made, _) = join_clips(&list, &two).unwrap();
        let p = probe(&made).unwrap();
        assert!((p.duration - len * 1.5).abs() < 0.2, "{} of {}", p.duration, len * 1.5);
        assert_eq!((p.audio_tracks, track_titles(&made)), (2, track_titles(&src)));
        assert!(made.starts_with(two.trim_end_matches(".mkv")) && made.contains(" (joined)"), "{made}");
        // Every clip's kills, moved to where that clip now starts.
        let kills = crate::autoclip::parse_kills(&format_tag(&made, crate::autoclip::KILLS_TAG), p.duration);
        let want = [0.5, len / 2.0 + 1.0, len + 0.5];
        assert!(kills.len() == 3 && kills.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.15), "{kills:?} {want:?}");
        let died = crate::autoclip::parse_kills(&format_tag(&made, crate::autoclip::DEATHS_TAG), p.duration);
        assert!(matches!(died[..], [t] if (t - (len / 2.0 + 1.2)).abs() < 0.15), "{died:?}");
        // Where each clip starts, also when a combined one is combined again or trimmed.
        let near = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.15);
        assert!(near(&p.joins, &[len / 2.0, len]), "{:?}", p.joins);
        let (again, _) = join_clips(&[made.clone(), one.clone()], &one).unwrap();
        assert!(near(&probe(&again).unwrap().joins, &[len / 2.0, len, len * 1.5]), "{:?}", probe(&again).unwrap().joins);
        let cut = trim(&again, 0.0, len, true, &none).unwrap();
        assert!(probe(&cut).unwrap().joins.is_empty(), "a trimmed one isn't called combined");
        // Its picture is made from each clip, at both sizes; a plain clip's isn't.
        let thumbs = d.join("thumbs");
        for t in [thumbnail(&made, &thumbs).unwrap(), thumbnail_sharp(&made, &thumbs).unwrap()] {
            assert!(probe(&t).unwrap().width > 0);
        }
        assert!(grab_split(&made, &d.join("thumbs/s.jpg"), "scale=480:-2", "4") && !grab_split(&one, &d.join("thumbs/p.jpg"), "scale=480:-2", "4"));
        let _ = fs::remove_dir_all(&thumbs);
        let _ = (fs::remove_file(&again), fs::remove_file(&cut));
        let mut a = ffmpeg::args(&["-v", "error", "-i"]);
        a.push(made.into());
        a.extend(ffmpeg::args(&["-f", "null", "-"]));
        assert!(ffmpeg::cmd("ffmpeg").args(&a).output().unwrap().stderr.is_empty(), "plays through the joins");
        assert!(Path::new(&one).exists() && Path::new(&two).exists());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 4, "no pieces left behind");
        // Two saves of one buffer, the second from 0.6 s before the first ends, with an app's
        // own sound track only there: every picture once, and the track silent before it.
        let first = trim(&src, 0.0, 3.6, true, &none).unwrap();
        let second = trim(&src, 3.017, len, true, &none).unwrap();
        fill_tracks(&second, &[("Desktop audio".into(), 1), ("Microphone".into(), 1), ("Brave".into(), 2)]).unwrap();
        assert!(!can_join(&first, &second) && can_combine(&first, &second));
        let (made, kept) = join_clips(&[first, second], &one).unwrap();
        assert!((kept[0] - 3.017).abs() < 0.05, "{kept:?}: what both show counts once");
        assert_eq!(track_titles(&made), ["Desktop audio", "Microphone", "Brave"]);
        assert_eq!(stored_frames(&made).unwrap().len(), stored_frames(&src).unwrap().len());
        assert!(frame_hashes(&made, 0, 400) == frame_hashes(&src, 0, 400), "every picture, once, untouched");
        let other = rewind_like(&d, "other.mkv", "hevc_nvenc");
        assert!(join_clips(&[one.clone(), other], &one).unwrap_err().contains("different settings"));
        assert!(join_clips(&[one.clone()], &one).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn cutting_parts_out_joins_or_splits_the_kept_pieces() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("cut");
        for (codec, name) in [("av1_nvenc", "a.mkv"), ("h264_nvenc", "x.mp4")] {
            let src = rewind_like(&d, name, codec);
            let len = probe(&src).unwrap().duration;
            // Keep 0.5-2.0 and 3.0-end: a 1 s middle part is cut out.
            let pieces = [(0.5, 2.0), (3.0, len)];
            let want = 1.5 + (len - 3.0);
            let joined = cut_joined(&src, &pieces, &AudioEdit::default(), None, &[]).unwrap();
            let p = probe(&joined).unwrap();
            println!("{codec}: joined {:.3} s (want {want:.3}), {} audio tracks", p.duration, p.audio_tracks);
            assert!((p.duration - want).abs() < 0.15, "{codec}: joined length");
            assert_eq!(p.audio_tracks, 2, "every track kept");
            assert!(joined.contains(" (cut)"));
            // Plays all the way through without a decode error at the join.
            let mut a = ffmpeg::args(&["-v", "error", "-i"]);
            a.push(joined.clone().into());
            a.extend(ffmpeg::args(&["-f", "null", "-"]));
            let errs = ffmpeg::cmd("ffmpeg").args(&a).output().unwrap();
            assert!(errs.status.success() && String::from_utf8_lossy(&errs.stderr).trim().is_empty(), "{codec}: {}", String::from_utf8_lossy(&errs.stderr));
            // No leftover pieces next to the clip.
            let leftovers: Vec<_> = fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("(trim)")).collect();
            assert!(leftovers.is_empty(), "{leftovers:?}");
            let parts = cut_separately(&src, &pieces, &AudioEdit::default(), None, &[]).unwrap();
            assert_eq!(parts.len(), 2);
            assert!(parts[0].contains(" (part 1)") && parts[1].contains(" (part 2)"), "{parts:?}");
            assert!((probe(&parts[0]).unwrap().duration - 1.5).abs() < 0.1);
        }
        assert!(check_pieces(&rewind_like(&d, "c.mkv", "av1_nvenc"), &[(1.0, 1.02)]).is_err(), "nothing kept");
        let _ = fs::remove_dir_all(d);
    }

    /// For each frame: is its top left corner one plain colour (a hidden part's screen)?
    fn plain_frames(path: &str) -> Vec<bool> {
        let raw = ffmpeg::cmd("ffmpeg")
            .args(["-v", "error", "-i", path, "-map", "0:v:0", "-vf", "crop=160:160:0:0,fps=60", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap()
            .stdout;
        raw.chunks_exact(160 * 160).map(|f| f.iter().max().unwrap() - f.iter().min().unwrap() < 10 && f[0] < 45).collect()
    }

    /// The loudest sample of track `t` between two moments.
    fn loudest(path: &str, t: usize, from: f64, to: f64) -> u16 {
        let raw = ffmpeg::cmd("ffmpeg")
            .args(["-v", "error", "-i", path, "-map", &format!("0:a:{t}"), "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
            .output()
            .unwrap()
            .stdout;
        let s: Vec<u16> = raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).collect();
        *s[(from * 8000.0) as usize..(to * 8000.0) as usize].iter().max().unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_hidden_part_never_shows_or_sounds() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("hide");
        for (codec, name) in [("av1_nvenc", "a.mkv"), ("h264_nvenc", "x.mp4")] {
            let src = rewind_like(&d, name, codec);
            let len = probe(&src).unwrap().duration;
            let hides = [Hide { start: 2.0, end: 4.0, text: "Private moment".into(), quiet: true, keys: None }];
            let audio = silence_hidden(&src, AudioEdit::default(), &hides).unwrap();
            let split = [(0.0, 2.0), (2.0, 4.0), (4.0, len)];
            // Hidden from 2 to 4 s of what's made, in every way of saving it.
            let check = |what: &str, out: &str, want: f64, from: f64| {
                let p = probe(out).unwrap();
                assert!((p.duration - want).abs() < 0.15, "{codec} {what}: {} s, not {want}", p.duration);
                assert_eq!(p.audio_tracks, 2, "{codec} {what}");
                let plain = plain_frames(out);
                let at = |t: f64| (t * 60.0) as usize;
                assert!(plain[at(from)..at(from + 2.0)].iter().all(|x| *x), "{codec} {what}: a hidden frame shows");
                assert!(!plain[..at(from) - 5].iter().any(|x| *x), "{codec} {what}: hidden too early");
                assert!(!plain[at(from + 2.0) + 6..].iter().any(|x| *x), "{codec} {what}: hidden too long");
                for t in 0..2 {
                    assert!(loudest(out, t, from + 0.1, from + 1.9) < 40, "{codec} {what}: track {t} is heard");
                    assert!(loudest(out, t, 0.2, from - 0.2) > 1000, "{codec} {what}: track {t} is silent");
                }
            };
            check("split", &cut_joined(&src, &split, &audio, None, &hides).unwrap(), len, 2.0);
            check("cut", &cut_joined(&src, &[(0.5, 2.0), (2.0, 4.0), (5.0, len)], &audio, None, &hides).unwrap(), len - 1.5, 1.5);
            let crop = Crop { x: 0.0, y: 0.0, w: 0.5, h: 1.0, fit: None };
            check("crop", &cut_joined(&src, &split, &audio, Some(crop), &hides).unwrap(), len, 2.0);
            let segs = [(0.0, 2.0, 0.0), (2.0, 4.0, 0.0), (4.0, len, 4.0)];
            check("speed", &cut_segments(&src, &segs, &[], &audio, None, None, &hides).unwrap(), segments_len(&segs, None), 2.0);
            let ramped = cut_ramped(&src, &split, &audio, None, crate::ramp::shape("strong").unwrap(), &hides).unwrap();
            let middle = (probe(&ramped).unwrap().duration * 30.0) as usize;
            assert!(plain_frames(&ramped)[middle - 20..middle + 20].iter().all(|x| *x), "{codec} ramps");
            let apart = cut_separately(&src, &split, &audio, None, &hides).unwrap();
            assert!(plain_frames(&apart[1]).iter().all(|x| *x) && !plain_frames(&apart[2])[6..].iter().any(|x| *x), "{codec} apart");
            // Only the picture hidden: still heard.
            let heard = [Hide { quiet: false, ..hides[0].clone() }];
            let audio = silence_hidden(&src, AudioEdit::default(), &heard).unwrap();
            assert!(loudest(&cut_joined(&src, &split, &audio, None, &heard).unwrap(), 1, 2.2, 3.8) > 1000);
        }
        let left: Vec<_> = fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&format!("hindsight-cover-{}-", std::process::id()))).collect();
        assert!(left.is_empty(), "the pictures are cleaned up");
        let _ = fs::remove_dir_all(d);
    }

    #[cfg(windows)]
    #[test]
    fn keys_are_drawn_when_they_were_pressed_and_kept_when_not() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("keys");
        for (codec, name) in [("av1_nvenc", "it's, a [test].mkv"), ("h264_nvenc", "x.mp4")] {
            let src = rewind_like(&d, name, codec);
            let p = probe(&src).unwrap();
            set_format_tag(Path::new(&src), crate::keys::TAG, &format!("{:.2}:2sW5kW", p.duration)).unwrap(); // W from 1 to 3 s
            let none = AudioEdit::default();
            let whole = [(0.0, p.duration)];
            let cut = [(0.0, 0.5), (1.5, p.duration)];
            // How bright W's box is at `t`, beside its letter.
            let bright = |out: &str, t: f64, right: bool| -> u8 {
                let q = probe(out).unwrap();
                let u = q.width.min(q.height) as f64 / 1080.0;
                let x = if right { q.width as f64 - 324.0 * u } else { 36.0 * u } + 72.0 * u;
                let y = q.height as f64 - 270.0 * u;
                let s = ((8.0 * u) as i64 / 2 * 2).max(2);
                let raw = ffmpeg::cmd("ffmpeg")
                    .args(["-v", "error", "-ss", &t.to_string(), "-i", out, "-frames:v", "1", "-vf", &format!("format=gray,crop={s}:{s}:{x:.0}:{y:.0}"), "-f", "rawvideo", "-pix_fmt", "gray", "-"])
                    .output()
                    .unwrap()
                    .stdout;
                (raw.iter().map(|b| *b as u32).sum::<u32>() / raw.len() as u32) as u8
            };
            for right in [false, true] {
                let draw = [Hide { start: 0.0, end: 0.0, text: String::new(), quiet: false, keys: Some(if right { "right" } else { "left" }.into()) }];
                let out = cut_joined(&src, &whole, &none, None, &draw).unwrap();
                let seen: Vec<u8> = [0.7, 1.2, 2.8, 3.3].iter().map(|t| bright(&out, *t, right)).collect();
                assert!(seen[0] < 110 && seen[1] > 200 && seen[2] > 200 && seen[3] < 110, "{codec} right {right}: {seen:?}");
                assert_eq!(format_tag(&out, crate::keys::TAG), "", "{codec}: not to be drawn twice");
                // Joined pieces: W from 0.5 to 2 s of what's made. Cropped: in the crop's own corner.
                for crop in [None, Some(Crop { x: 0.25, y: 0.0, w: 0.5, h: 1.0, fit: None })] {
                    let out = cut_joined(&src, &cut, &none, crop, &draw).unwrap();
                    let seen: Vec<u8> = [0.2, 0.8, 1.8, 2.3].iter().map(|t| bright(&out, *t, right)).collect();
                    assert!(seen[0] < 110 && seen[1] > 200 && seen[2] > 200 && seen[3] < 110, "{codec} right {right} {crop:?}: {seen:?}");
                }
            }
            // Not drawn: they stay with the edit, at their new places.
            let out = cut_joined(&src, &cut, &none, None, &[]).unwrap();
            set_format_tag(Path::new(&src), crate::autoclip::KILLS_TAG, &format!("{:.2}:1.50", p.duration)).unwrap();
            keep_notes(&src, &out, &cut, false);
            let kills = crate::autoclip::parse_kills(&format_tag(&out, crate::autoclip::KILLS_TAG), probe(&out).unwrap().duration);
            assert!(matches!(kills[..], [k] if (k - 0.5).abs() < 0.02), "{codec}: {kills:?}");
            set_format_tag(Path::new(&out), crate::keys::TAG, "").unwrap();
            keep_notes(&src, &out, &cut, true);
            assert_eq!(format_tag(&out, crate::keys::TAG), "", "{codec}: drawn already");
            keep_notes(&src, &out, &cut, false);
            let kept = crate::keys::parse(&format_tag(&out, crate::keys::TAG), probe(&out).unwrap().duration);
            assert!(matches!(kept[..], [('W', a, b)] if (a - 0.5).abs() < 0.02 && (b - 2.0).abs() < 0.02), "{codec}: {kept:?}");
        }
        let left: Vec<_> = fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&format!("hindsight-keys-{}-", std::process::id()))).collect();
        assert!(left.is_empty(), "the drawing files are cleaned up");
        let _ = fs::remove_dir_all(d);
    }

    /// Real clips (HINDSIGHT_LIVE_CUT=<clip>;<clip>…, copies: pieces are written next to them).
    /// cargo test live_cut -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_cut() {
        crate::ffmpeg::init(None);
        let Ok(list) = std::env::var("HINDSIGHT_LIVE_CUT") else { return };
        for src in list.split(';') {
            let p = probe(src).unwrap();
            let len = p.duration;
            let pieces = [(len * 0.1, len * 0.4), (len * 0.6, len * 0.9)];
            let t = std::time::Instant::now();
            let out = cut_joined(src, &pieces, &AudioEdit::default(), None, &[]).unwrap();
            let q = probe(&out).unwrap();
            let mut a = ffmpeg::args(&["-v", "error", "-i"]);
            a.push(out.clone().into());
            a.extend(ffmpeg::args(&["-f", "null", "-"]));
            let errs = ffmpeg::cmd("ffmpeg").args(&a).output().unwrap();
            println!(
                "{src}: {:.2} s -> {:.2} s (want {:.2}), tracks {} -> {}, {} in {:?}, decode errors: {}",
                len,
                q.duration,
                len * 0.6,
                p.audio_tracks,
                q.audio_tracks,
                q.codec,
                t.elapsed(),
                String::from_utf8_lossy(&errs.stderr).lines().count()
            );
        }
    }

    /// A clip where the game dropped frames (variable frame rate): the quick trim keeps
    /// each frame at its own time instead of giving up and re-encoding everything.
    #[test]
    fn smart_trim_keeps_variable_frame_rate_timing() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() || !crate::encoders::is_nvenc() {
            return;
        }
        let d = tmp("trim-vfr");
        fs::create_dir_all(&d).unwrap();
        let src = d.join("src.mkv");
        let mut a = ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-t", "8", "-i", "testsrc2=size=1280x720:rate=60",
            "-f", "lavfi", "-t", "8", "-i", "sine=frequency=440:sample_rate=48000",
            // Drop stretches of frames, keeping the others' times: like a game stuttering.
            "-vf", "select='not(between(n\\,70\\,95))*not(between(n\\,200\\,260))*not(between(n\\,330\\,350))'",
            "-fps_mode", "vfr", "-map", "0:v", "-map", "1:a", "-c:v", "av1_nvenc", "-g", "120", "-c:a", "aac",
        ]);
        a.push(src.clone().into());
        ffmpeg::run("ffmpeg", &a).unwrap();
        let src = src.to_string_lossy().into_owned();
        let (start, end) = (1.3, 6.2);
        // From the frame on screen at the start (here, the one before a gap) to the end.
        let all = frame_times(&src, start, end).unwrap();
        let on_screen = all.iter().filter(|f| f.0 <= start).last().unwrap().0;
        let want = all.iter().filter(|f| f.0 >= on_screen && f.0 < end - 1e-3).count();
        let part = d.join("out.mkv");
        smart_trim(&src, start, end, &part, &AudioEdit::default()).unwrap();
        let got = frame_times(&part.to_string_lossy(), 0.0, 100.0).unwrap();
        assert_eq!(got.len(), want);
        let _ = fs::remove_dir_all(d);
    }

    /// A cut to the end of a clip whose sound runs past its last picture (most saves):
    /// the quick trim keeps every frame there is instead of failing its count.
    #[test]
    fn smart_trim_to_the_end_when_the_sound_runs_longer() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() || !crate::encoders::is_nvenc() {
            return;
        }
        let d = tmp("trim-end");
        fs::create_dir_all(&d).unwrap();
        let src = d.join("src.mkv");
        let mut a = ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-t", "5.95", "-i", "testsrc2=size=640x360:rate=60",
            "-f", "lavfi", "-t", "6", "-i", "sine=frequency=440:sample_rate=48000",
            "-map", "0:v", "-map", "1:a", "-c:v", "av1_nvenc", "-g", "120", "-c:a", "aac",
        ]);
        a.push(src.clone().into());
        ffmpeg::run("ffmpeg", &a).unwrap();
        let src = src.to_string_lossy().into_owned();
        let len = probe(&src).unwrap().duration;
        assert!(len > 5.97, "the sound should run past the picture: {len}");
        let part = d.join("out.mkv");
        smart_trim(&src, 2.0, len, &part, &AudioEdit::default()).unwrap();
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn smart_trim_is_exact_and_copies_untouched_frames() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("smart");
        for (codec, name) in [("av1_nvenc", "a.mkv"), ("hevc_nvenc", "h.mkv"), ("h264_nvenc", "x.mp4")] {
            let src = rewind_like(&d, name, codec);
            // Start between keyframes (frame 76 of the clip), end mid-GOP.
            let (start, end) = (0.017 + 76.0 / 60.0 + 0.004, 0.017 + 280.0 / 60.0 + 0.004);
            let t = std::time::Instant::now();
            let out = trim(&src, start, end, true, &AudioEdit::default()).unwrap();
            let took = t.elapsed();
            let p = probe(&out).unwrap();
            let mut a = ffmpeg::args(&["-v", "error", "-count_packets", "-select_streams", "v:0", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", "-i"]);
            a.push(out.clone().into());
            let frames: i64 = ffmpeg::run("ffprobe", &a).unwrap().trim().parse().unwrap();
            println!("{codec}: {frames} frames, {:.3} s, {} audio tracks, {took:?}", p.duration, p.audio_tracks);
            assert_eq!(frames, 281 - 76, "{codec}: exact frame count");
            assert_eq!(p.audio_tracks, 2);
            // Frames 120.. of the source (keyframe at 2 s) are copied: identical after decoding.
            // NVENC joins onto copied frames; other encoders re-encode the whole range.
            if crate::encoders::is_nvenc() {
                let copied = frame_hashes(&out, 120 - 76, 60);
                let original = frame_hashes(&src, 120, 60);
                assert_eq!(copied, original, "{codec}: copied frames must be bit-identical");
            }
        }
        let _ = fs::remove_dir_all(d);
    }

    /// Every AV1 level the stream's sequence headers announce, start to end.
    fn av1_levels(path: &str) -> std::collections::BTreeSet<String> {
        let mut a = ffmpeg::args(&["-hide_banner", "-v", "trace", "-i"]);
        a.push(path.into());
        a.extend(ffmpeg::args(&["-map", "0:v:0", "-c", "copy", "-bsf:v", "trace_headers", "-f", "null", "-"]));
        let out = crate::ffmpeg::cmd("ffmpeg").args(&a).output().unwrap();
        String::from_utf8_lossy(&out.stderr)
            .lines()
            .filter(|l| l.contains("seq_level_idx[0]"))
            .filter_map(|l| l.rsplit('=').next().map(|v| v.trim().to_string()))
            .collect()
    }

    /// Clips from other recorders (OBS, NVIDIA) carry a real level, e.g. 4.1, and full-range colour.
    /// The trimmed file must keep exactly that everywhere, and still copy the untouched frames.
    #[test]
    fn smart_trim_keeps_the_source_level_and_profile() {
        let d = tmp("smart-level");
        crate::ffmpeg::init(None);
        // Only NVENC joins re-encoded frames onto copied ones (and so has to match them).
        if crate::ffmpeg::skip_media_tests() || !crate::encoders::is_nvenc() {
            return;
        }
        fs::create_dir_all(&d).unwrap();
        for (codec, name, extra) in [
            ("av1_nvenc", "obs.mkv", vec!["-level", "9", "-color_range", "pc"]),
            ("hevc_nvenc", "obs-h.mkv", vec!["-level", "123"]),
            ("h264_nvenc", "obs-x.mkv", vec!["-level", "41", "-profile:v", "main"]),
        ] {
            let src = d.join(name);
            let mut args = ffmpeg::args(&[
                "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60",
                "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "6", "-map", "0:v", "-map", "1:a",
                "-c:v", codec, "-g", "250", "-bf", "0", "-pix_fmt", "yuv420p",
            ]);
            args.extend(ffmpeg::args(&extra));
            args.extend(ffmpeg::args(&["-c:a", "aac"]));
            args.push(src.clone().into());
            ffmpeg::run("ffmpeg", &args).expect("make sample");
            // Keyframes every 250 frames (like OBS): 0 and 4.17 s. Start mid-GOP.
            let src_s = src.to_string_lossy().into_owned();
            let out = trim(&src_s, 1.5, 5.8, true, &AudioEdit::default()).unwrap();
            let sig = |p: &str| {
                let mut a = ffmpeg::args(&["-v", "error", "-select_streams", "v:0", "-print_format", "json", "-show_streams", "-i"]);
                a.push(p.into());
                let j: Value = serde_json::from_str(&ffmpeg::run("ffprobe", &a).unwrap()).unwrap();
                stream_sig(&j["streams"][0])
            };
            assert_eq!(sig(&out), sig(&src_s), "{codec}: same profile, level and colour as the source");
            if codec == "av1_nvenc" {
                let levels = av1_levels(&out);
                assert_eq!(levels.into_iter().collect::<Vec<_>>(), vec!["9".to_string()], "one AV1 level all the way through");
            }
            // The keyframe at 250 is copied: identical to the source (smart path used, not a full re-encode).
            let at = 250 - 90; // trim starts at frame 90 (1.5 s)
            assert_eq!(frame_hashes(&out, at, 20), frame_hashes(&src_s, 250, 20), "{codec}: copied frames must be bit-identical");
        }
        let _ = fs::remove_dir_all(d);
    }

    /// Smart-trims a real clip: REWIND_TRIM_CLIP=path, cuts 5.237 s to 10 s before the end.
    /// cargo test smart_trim_real_clip -- --ignored --nocapture
    #[test]
    #[ignore]
    fn smart_trim_real_clip() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let Ok(src) = std::env::var("REWIND_TRIM_CLIP") else { return };
        let len = probe(&src).unwrap().duration;
        // REWIND_TRIM_AT="start,end;start,end": also try these cuts, keeping nothing.
        for pair in std::env::var("REWIND_TRIM_AT").unwrap_or_default().split(';').filter(|p| !p.is_empty()) {
            let (s, e) = pair.split_once(',').unwrap();
            let dir = std::env::temp_dir().join("rewind-trim-at");
            fs::create_dir_all(&dir).unwrap();
            let part = dir.join("at.mkv");
            // What the progress bar is told, a few times a second (REWIND_TRIM_PROGRESS=1).
            let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
            let s2 = seen.clone();
            let t0 = std::time::Instant::now();
            let r = ffmpeg::with_progress(
                move |secs| s2.borrow_mut().push(format!("{:.1}s:{secs:.1}", t0.elapsed().as_secs_f64())),
                || smart_trim(&src, s.parse().unwrap(), e.parse().unwrap(), &part, &AudioEdit::default()),
            );
            println!("{pair}: {r:?} in {:?}", t0.elapsed());
            if std::env::var("REWIND_TRIM_PROGRESS").is_ok() {
                println!("  {}", seen.borrow().join(" "));
            }
            let _ = fs::remove_file(part);
        }
        let t = std::time::Instant::now();
        let out = trim(&src, 5.237, len - 10.0, true, &AudioEdit::default()).unwrap();
        let p = probe(&out).unwrap();
        println!("trimmed {:.1} s of {:.1} s in {:?}: {:.3} s, {} MB, {} audio tracks", len - 15.237, len, t.elapsed(), p.duration, fs::metadata(&out).unwrap().len() / 1_000_000, p.audio_tracks);
        if p.codec == "av1" {
            println!("AV1 levels in the source: {:?}, in the trim: {:?}", av1_levels(&src), av1_levels(&out));
        }
        let _ = fs::remove_file(out);
    }

    fn sample(dir: &Path, name: &str) -> String {
        crate::ffmpeg::init(None);
        fs::create_dir_all(dir).unwrap();
        let out = dir.join(name);
        let mut args = ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000",
            "-t", "6", "-map", "0:v", "-map", "1:a", "-map", "2:a",
            "-c:v", "av1_nvenc", "-g", "120", "-c:a", "aac",
        ]);
        args.push(out.clone().into());
        ffmpeg::run("ffmpeg", &args).expect("make sample");
        out.to_string_lossy().into_owned()
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rewind-test-{name}-{}", std::process::id()))
    }

    #[test]
    fn probe_reads_tracks_and_length() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("probe");
        let p = probe(&sample(&d, "a.mkv")).unwrap();
        assert_eq!(p.codec, "av1");
        assert_eq!(p.audio_tracks, 2);
        assert!((p.duration - 6.0).abs() < 0.2, "duration {}", p.duration);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn preview_tracks_extracts_the_mic_track() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("preview");
        let src = sample(&d, "a.mkv");
        let tracks = preview_tracks(&src, &d.join("cache")).unwrap();
        assert_eq!(tracks.len(), 1, "one extra track besides the first");
        assert_eq!(tracks[0].index, 1);
        let p = probe(&tracks[0].path).unwrap();
        assert_eq!(p.audio_tracks, 1);
        assert!(p.codec.is_empty(), "audio only");
        assert!((p.duration - 6.0).abs() < 0.3, "{}", p.duration);
        // Second call reuses the cached file.
        let again = preview_tracks(&src, &d.join("cache")).unwrap();
        assert_eq!(again[0].path, tracks[0].path);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn trims_fast_and_exact_keep_both_audio_tracks() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("trim");
        let src = sample(&d, "a.mkv");
        let fast = trim(&src, 1.0, 4.0, false, &AudioEdit::default()).unwrap();
        let exact = trim(&src, 1.5, 3.5, true, &AudioEdit::default()).unwrap();
        let (f, e) = (probe(&fast).unwrap(), probe(&exact).unwrap());
        assert!((f.duration - 3.0).abs() < 2.1, "fast {}", f.duration); // keyframe-aligned
        assert!((e.duration - 2.0).abs() < 0.15, "exact {}", e.duration);
        assert_eq!((f.audio_tracks, e.audio_tracks), (2, 2));
        assert!(Path::new(&src).exists(), "original must be untouched");
        assert!(trim(&src, 3.0, 2.0, true, &AudioEdit::default()).is_err(), "end before start is refused");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn remux_keeps_everything_and_original() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("remux");
        let src = sample(&d, "a.mkv");
        let out = remux_mp4(&src).unwrap();
        assert!(out.ends_with("a.mp4"));
        let p = probe(&out).unwrap();
        assert_eq!((p.codec.as_str(), p.audio_tracks), ("av1", 2));
        assert!(Path::new(&src).exists());
        // Remuxing again must not overwrite the first MP4.
        let out2 = remux_mp4(&src).unwrap();
        assert_ne!(out, out2);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_saved_clip_becomes_an_mp4_with_its_marks() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("into-mp4");
        let src = PathBuf::from(sample(&d, "a.mkv"));
        set_format_tag(&src, "HINDSIGHT_MARKS", "1.5,3.0").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        set_dates(&src, (old, Some(old)));
        let names = track_titles(&src.to_string_lossy());
        let out = into_mp4(&src).unwrap();
        assert_eq!(out, d.join("a.mp4"));
        assert!(!src.exists());
        let p = out.to_string_lossy();
        assert_eq!((format_tag(&p, "HINDSIGHT_MARKS").as_str(), track_titles(&p)), ("1.5,3.0", names.clone()));
        assert_eq!(dates_of(&out).unwrap().1, Some(old));
        // Another tag on the MP4 keeps the first.
        set_format_tag(&out, "HINDSIGHT_KILLS", "2").unwrap();
        assert_eq!((format_tag(&p, "HINDSIGHT_MARKS").as_str(), format_tag(&p, "HINDSIGHT_KILLS").as_str(), track_titles(&p)), ("1.5,3.0", "2", names));
        // Not a video: it stays, with nothing left next to it.
        let bad = d.join("bad.mkv");
        fs::write(&bad, b"not a video").unwrap();
        assert!(into_mp4(&bad).is_err());
        assert!(bad.exists() && !d.join("bad.mp4").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn export_h264_mixes_audio_into_one_track() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("export");
        let out = export_h264(&sample(&d, "a.mkv"), &AudioEdit::default(), None).unwrap();
        let p = probe(&out).unwrap();
        assert_eq!((p.codec.as_str(), p.audio_tracks), ("h264", 1));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn medal_sound_files_are_part_of_their_clip() {
        let d = tmp("sidecar");
        fs::create_dir_all(&d).unwrap();
        for n in ["Clip1.mp4", "Clip1_Game.mp4", "Clip1_Mic.mp4", "Lonely_Game.mp4"] {
            fs::write(d.join(n), b"x").unwrap();
        }
        assert!(is_sidecar(&d.join("Clip1_Game.mp4")) && is_sidecar(&d.join("Clip1_Mic.mp4")));
        assert!(!is_sidecar(&d.join("Clip1.mp4")));
        assert!(!is_sidecar(&d.join("Lonely_Game.mp4")), "no main clip beside it: it's shown");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn export_audio_is_an_mp3_of_the_range() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("export-audio");
        let src = sample(&d, "a.mkv");
        let mixed = export_audio(&src, 0.5, 1.5, None, "", &AudioEdit::default()).unwrap();
        assert!(mixed.ends_with("a (audio).mp3"), "{mixed}");
        let p = probe(&mixed).unwrap();
        assert_eq!((p.codec.as_str(), p.audio_tracks), ("", 1));
        assert!((p.duration - 1.0).abs() < 0.15, "{}", p.duration);
        let one = export_audio(&src, 0.0, 0.0, Some(1), "Microphone", &AudioEdit::default()).unwrap();
        assert!(one.ends_with("a (Microphone).mp3"), "{one}");
        assert!(export_audio(&src, 0.0, 1.0, Some(9), "", &AudioEdit::default()).is_err());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn compress_hits_target_size() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("compress");
        let out = compress(&sample(&d, "a.mkv"), 1, &AudioEdit::default(), None).unwrap();
        let size = fs::metadata(&out).unwrap().len();
        assert!(size <= 1024 * 1024 + 64 * 1024, "{size} bytes");
        assert_eq!(probe(&out).unwrap().audio_tracks, 1);
        let _ = fs::remove_dir_all(d);
    }

    /// Mean level (0-255) of a track between two times of a file.
    fn level(path: &str, track: u32, a: f64, b: f64) -> f64 {
        let w = crate::audio_edit::decode(path, track).unwrap();
        let (i, j) = ((a / w.step) as usize, (b / w.step) as usize);
        let s = &w.levels[i..j.min(w.levels.len())];
        s.iter().map(|&v| v as f64).sum::<f64>() / s.len().max(1) as f64
    }

    #[test]
    fn trim_mutes_and_boosts_the_chosen_track_only() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        use crate::audio_edit::TrackEdit;
        let d = tmp("audio-edit");
        let src = sample(&d, "a.mkv");
        // Mute the mic (track 2) from 2.0 to 3.0 s of the original, boost the game track.
        let edit = AudioEdit(vec![
            TrackEdit { gain_db: 6.0, ..Default::default() },
            TrackEdit { mutes: vec![[2.0, 3.0]], ..Default::default() },
        ]);
        for exact in [true, false] {
            let out = trim(&src, 1.0, 5.0, exact, &edit).unwrap();
            assert_eq!(probe(&out).unwrap().audio_tracks, 2);
            // In the trimmed file the mute sits at 1.0-2.0 s.
            assert!(level(&out, 1, 1.15, 1.85) < 5.0, "muted stretch is silent ({exact})");
            assert!(level(&out, 1, 0.2, 0.8) > 150.0, "mic before the mute is kept ({exact})");
            assert!(level(&out, 1, 2.3, 3.5) > 150.0, "mic after the mute is kept ({exact})");
            assert!(level(&out, 0, 1.15, 1.85) > 150.0, "game track isn't muted ({exact})");
            let louder = level(&out, 0, 0.5, 3.5) - level(&src, 0, 1.5, 4.5);
            assert!(louder > 20.0, "+6 dB shows ({louder}, {exact})");
            let _ = fs::remove_file(out);
        }
        // Export mixes the tracks, with the same edits.
        let out = export_h264(&src, &edit, None).unwrap();
        assert!(level(&out, 0, 2.15, 2.85) > 150.0, "the game track still plays in the mix");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn replace_original_swaps_in_the_edit() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("replace");
        let src = sample(&d, "a.mkv");
        let edited = trim(&src, 1.0, 3.0, true, &AudioEdit::default()).unwrap();
        let final_path = replace_original(&src, &edited, Some(2.0)).unwrap();
        assert_eq!(final_path, src, "same name, same place");
        // The edit keeps the clip's date (set by `edit` in lib.rs through these two).
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        set_dates(Path::new(&final_path), (old, Some(old)));
        let (m, c) = dates_of(Path::new(&final_path)).unwrap();
        assert_eq!(m, old + std::time::Duration::from_millis(1));
        assert_eq!(c, Some(old));
        assert!(!Path::new(&edited).exists());
        assert!((probe(&final_path).unwrap().duration - 2.0).abs() < 0.15);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn replace_original_refuses_a_bad_edit() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = tmp("replace-bad");
        let src = sample(&d, "a.mkv");
        let bad = d.join("broken.mkv");
        fs::write(&bad, b"not a video").unwrap();
        assert!(replace_original(&src, &bad.to_string_lossy(), None).is_err());
        let empty = d.join("empty.mkv");
        fs::write(&empty, b"").unwrap();
        assert!(replace_original(&src, &empty.to_string_lossy(), None).is_err());
        // A 6 s file posing as a 2 s trim is refused too.
        let copy = d.join("copy.mkv");
        fs::copy(&src, &copy).unwrap();
        assert!(replace_original(&src, &copy.to_string_lossy(), Some(2.0)).is_err());
        assert!(Path::new(&src).exists(), "original must survive every refusal");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn delete_only_touches_library_videos() {
        let d = tmp("delete");
        let clips = d.join("clips");
        fs::create_dir_all(clips.join("VALORANT")).unwrap();
        let a = clips.join("VALORANT").join("a.mkv");
        let b = clips.join("VALORANT").join("b.mp4");
        let outside = d.join("outside.mkv");
        let imported = d.join("imported.mp4");
        let not_video = clips.join("notes.txt");
        for f in [&a, &b, &outside, &imported, &not_video] {
            fs::write(f, b"x").unwrap();
        }
        let s = |p: &PathBuf| p.to_string_lossy().into_owned();
        let ext = vec![s(&imported)];
        let r = delete_clips(&[s(&a), s(&b), s(&outside), s(&imported), s(&not_video)], &clips, &ext, &[], "");
        assert_eq!(r.deleted.len(), 3, "{:?}", r.failed);
        assert!(!a.exists() && !b.exists() && !imported.exists());
        assert!(outside.exists(), "files outside the library are never deleted");
        assert!(not_video.exists(), "non-videos are never deleted");
        assert_eq!(r.failed.len(), 2);
        // Already-deleted paths count as done, not as errors.
        let again = delete_clips(&[s(&a)], &clips, &ext, &[], "");
        assert_eq!((again.deleted.len(), again.failed.len()), (1, 0));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn saved_mp3s_are_listed_apart_and_deletable_only_in_the_clips_folder() {
        let d = tmp("audio");
        let clips = d.join("clips");
        fs::create_dir_all(clips.join("VALORANT").join("Edits")).unwrap();
        fs::create_dir_all(clips.join(".recording")).unwrap();
        let clip = clips.join("VALORANT").join("Ace.mkv");
        let mp3 = clips.join("VALORANT").join("Ace (Microphone).mp3");
        let deep = clips.join("VALORANT").join("Edits").join("Ace (audio).MP3");
        let top = clips.join("Loose (audio).mp3");
        let writing = clips.join("VALORANT").join(".Ace (audio).part.mp3");
        let hidden = clips.join(".recording").join("x.mp3");
        let song = clips.join("VALORANT").join("song.wav");
        let outside = d.join("elsewhere.mp3");
        for f in [&clip, &mp3, &deep, &top, &writing, &hidden, &song, &outside] {
            fs::write(f, b"x").unwrap();
        }
        let s = |p: &PathBuf| p.to_string_lossy().into_owned();
        let found = scan_audio(&clips, &[], &[]);
        let mut names: Vec<(String, String)> = found.iter().map(|c| (c.folder.clone(), c.name.clone())).collect();
        names.sort();
        assert_eq!(
            names,
            vec![("Other".into(), "Loose (audio)".into()), ("VALORANT".into(), "Ace (Microphone)".into()), ("VALORANT".into(), "Ace (audio)".into())]
        );
        assert!(found.iter().all(|c| c.location == "local" && !c.external));
        // The clip list itself is unchanged: no MP3s in it.
        assert!(scan(&clips, &[]).iter().all(|c| !c.path.to_lowercase().ends_with(".mp3")));
        // An MP3 opened from elsewhere is on the audio list (marked as opened), never the clip list.
        // Next to a clip on the NAS: listed too, as the NAS's.
        let there = crate::nas::NasFile { path: outside.clone(), rel: "VALORANT/elsewhere.mp3".into(), folder: "VALORANT".into() };
        assert!(scan_audio(&clips, &[], &[there]).iter().any(|c| c.path == s(&outside) && c.location == "nas" && c.folder == "VALORANT"));
        let opened = scan_audio(&clips, &[s(&outside)], &[]);
        assert!(opened.iter().any(|c| c.path == s(&outside) && c.external && c.folder == "Imported"), "the opened MP3 is on the audio list");
        assert!(scan(&clips, &[s(&outside)]).iter().all(|c| c.path != s(&outside)));
        // An MP3 outside the clips folder isn't deleted, even if it was "opened" or in a linked folder.
        let r = delete_clips(&[s(&mp3), s(&outside)], &clips, &[s(&outside)], &[s(&d)], "");
        assert_eq!(r.deleted, vec![s(&mp3)], "{:?}", r.failed);
        assert!(!mp3.exists() && outside.exists() && clip.exists());
        let _ = fs::remove_dir_all(d);
    }

    /// Uses the real Recycle Bin: cargo test recycle_ -- --ignored
    #[test]
    #[ignore]
    fn recycle_and_undo_roundtrip() {
        let d = tmp("recycle");
        fs::create_dir_all(&d).unwrap();
        let f = d.join(format!("rewind-undo-test-{}.mkv", std::process::id()));
        fs::write(&f, b"clip").unwrap();
        let p = f.to_string_lossy().into_owned();
        trash::delete_all([&f]).unwrap();
        assert!(!f.exists());
        assert_eq!(restore_clips(std::slice::from_ref(&p)).unwrap(), 1);
        assert_eq!(fs::read(&f).unwrap(), b"clip");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn scan_skips_hidden_folders_and_groups_by_game() {
        let d = tmp("scan");
        fs::create_dir_all(d.join("VALORANT")).unwrap();
        fs::create_dir_all(d.join(".rewind-recording-x")).unwrap();
        fs::write(d.join("VALORANT").join("clip.mkv"), b"x").unwrap();
        fs::write(d.join(".rewind-recording-x").join("000001_seg.mkv"), b"x").unwrap();
        let clips = scan(&d, &[]);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].folder, "VALORANT");
        let _ = fs::remove_dir_all(d);
    }
}

#[cfg(test)]
mod library_merge_tests {
    use super::*;

    fn put(root: &Path, rel: &str) -> PathBuf {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"x").unwrap();
        p
    }

    #[test]
    fn one_library_from_this_pc_the_nas_and_other_recorders() {
        let d = std::env::temp_dir().join(format!("rewind-merge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (clips, nas, medal, obs) = (d.join("Hindsight"), d.join("nas"), d.join("Medal"), d.join("OBS"));
        put(&clips, "VALORANT/a.mkv");
        put(&nas, "VALORANT/a.mkv"); // also on the NAS
        put(&nas, "VALORANT/b - OTHER-PC.mkv"); // only on the NAS
        put(&medal, "Clips/Valorant/m.mp4");
        put(&medal, "Thumbnails/m.mp4"); // not a clip folder
        put(&obs, "2026-11-03 10-00-00.mkv");
        let nas_files: Vec<crate::nas::NasFile> = vec![
            crate::nas::NasFile { path: nas.join("VALORANT/a.mkv"), rel: "VALORANT/a.mkv".into(), folder: "VALORANT".into() },
            crate::nas::NasFile { path: nas.join("VALORANT/b - OTHER-PC.mkv"), rel: "VALORANT/b - OTHER-PC.mkv".into(), folder: "VALORANT".into() },
        ];
        let linked = vec![LinkedRoot { path: medal.clone(), label: "Medal".into() }, LinkedRoot { path: obs.clone(), label: "OBS".into() }];
        let all = scan_all(&clips, &[], &nas_files, &linked, &nas.to_string_lossy());
        let find = |name: &str| all.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name} missing"));
        assert_eq!(all.len(), 4, "{:?}", all.iter().map(|c| &c.path).collect::<Vec<_>>());
        let a = find("a");
        assert!(a.location == "local" && a.on_nas);
        let b = find("b - OTHER-PC");
        assert!(b.location == "nas" && b.folder == "VALORANT" && b.source == "NAS");
        let m = find("m");
        assert!(m.location == "linked" && m.folder == "Valorant" && m.source == "Medal");
        assert_eq!(find("2026-11-03 10-00-00").folder, "OBS");
        // NAS clips can't be deleted from Hindsight (no Recycle Bin there); linked ones can.
        assert!(deletable(&nas.join("VALORANT/b - OTHER-PC.mkv"), &clips, &[], &[], &nas.to_string_lossy()).is_err());
        assert!(deletable(&medal.join("Clips/Valorant/m.mp4"), &clips, &[], &[medal.to_string_lossy().into_owned()], "").is_ok());
        let _ = fs::remove_dir_all(&d);
    }
}
#[cfg(test)]
mod live_scan {
    /// How long listing a real clips folder takes:
    /// set REWIND_SCAN_DIR, then cargo test --lib live_scan_timing -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_scan_timing() {
        let Ok(dir) = std::env::var("REWIND_SCAN_DIR") else { return };
        for round in 0..3 {
            let t = std::time::Instant::now();
            let clips = super::scan(std::path::Path::new(&dir), &[]);
            println!("round {round}: {} clips in {} ms", clips.len(), t.elapsed().as_millis());
        }
    }
}

#[cfg(test)]
mod live_audio_save {
    /// "Save audio changes" on a copy of a real clip: the whole clip, one muted stretch.
    /// set REWIND_AUDIO_CLIP, then cargo test --lib live_audio_save -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_audio_save() {
        let Ok(src) = std::env::var("REWIND_AUDIO_CLIP") else { return };
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("hindsight-audio-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join(std::path::Path::new(&src).file_name().unwrap());
        std::fs::copy(&src, &copy).unwrap();
        let path = copy.to_string_lossy().into_owned();
        let p = super::probe(&path).unwrap();
        println!("source: {:.2} s, {} audio tracks, codec {}", p.duration, p.audio_tracks, p.codec);
        let mut edit = crate::audio_edit::AudioEdit::default();
        edit.0 = vec![crate::audio_edit::TrackEdit { mutes: vec![[5.0, 10.0]], ..Default::default() }];
        let t = std::time::Instant::now();
        let out = super::trim(&path, 0.0, p.duration, true, &edit);
        println!("took {:?}: {:?}", t.elapsed(), out);
        if let Ok(o) = &out {
            let q = super::probe(o).unwrap();
            println!("output: {:.2} s, {} audio tracks, {} MB", q.duration, q.audio_tracks, std::fs::metadata(o).unwrap().len() / 1_048_576);
            // Loudness of track 1 inside the muted stretch (6-9 s) and outside it (12-15 s).
            for (from, label) in [(6.0, "muted 6-9 s"), (12.0, "kept 12-15 s")] {
                let mut a = crate::ffmpeg::args(&["-hide_banner", "-ss", &format!("{from}"), "-t", "3", "-i"]);
                a.push(o.into());
                a.extend(crate::ffmpeg::args(&["-map", "0:a:0", "-af", "volumedetect", "-f", "null", "-"]));
                let out = crate::ffmpeg::cmd("ffmpeg").args(&a).output().unwrap();
                let err = String::from_utf8_lossy(&out.stderr);
                println!("  {label}: {}", err.lines().find(|l| l.contains("max_volume")).unwrap_or("?").split("] ").last().unwrap_or(""));
            }
        }
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            println!("  file: {} ({} MB)", e.file_name().to_string_lossy(), e.metadata().unwrap().len() / 1_048_576);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod live_twin {
    /// Freed-up clips find the thumbnail made while they were on this PC (read-only).
    /// REWIND_TWIN_LIST: a file of the freed clips' old paths.
    /// cargo test --lib live_twin -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_twin() {
        let home = std::env::var("USERPROFILE").unwrap();
        let clips = format!(r"{home}\Videos\Rewind");
        super::set_twin(r"\\voyager-1\clips", &clips);
        let thumbs = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("com.rewind.app").join("thumbs");
        let list = std::fs::read_to_string(std::env::var("REWIND_TWIN_LIST").unwrap()).unwrap();
        let (mut found, mut total) = (0, 0);
        for old in list.lines().map(|l| l.trim_start_matches('\u{feff}').trim()).filter(|l| !l.is_empty()) {
            let Some(rest) = old.strip_prefix(&format!(r"{clips}\")) else { continue };
            let nas = format!(r"\\voyager-1\clips\{rest}");
            if !std::path::Path::new(&nas).exists() {
                continue;
            }
            total += 1;
            if super::twin_thumbnail(&nas, &thumbs).is_some() {
                found += 1;
            }
        }
        println!("freed clips whose old thumbnail is reused: {found} of {total}");
    }
}

#[cfg(all(test, windows))]
mod edit_dates_tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::{Duration, SystemTime};

    /// Another program (the NAS app scanning new files) holds the edit without sharing it.
    fn hold(p: &Path, for_ms: u64) -> std::thread::JoinHandle<()> {
        let f = fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(for_ms));
            drop(f);
        })
    }

    #[test]
    fn an_edit_gets_its_clips_date_even_while_something_reads_it() {
        let d = std::env::temp_dir().join(format!("hindsight-dates-{}", std::process::id()));
        let _ = fs::create_dir_all(&d);
        let p = d.join("clip (trim).mp4");
        fs::write(&p, b"edit").unwrap();
        let taken = SystemTime::UNIX_EPOCH + Duration::from_secs(1_715_000_000); // May 2024
        let date = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();

        // Busy for a second: it waits, then the date takes.
        let h = hold(&p, 1000);
        assert!(set_dates_patiently(&p, (taken, Some(taken)), Duration::from_secs(5)));
        h.join().unwrap();
        assert!(date(&p).duration_since(taken).unwrap() < Duration::from_secs(1), "dated like its clip");

        // Busy the whole time: it says so instead of pretending.
        fs::write(&p, b"edit again").unwrap();
        let h = hold(&p, 1500);
        assert!(!set_dates_patiently(&p, (taken, Some(taken)), Duration::from_millis(500)));
        h.join().unwrap();
        let _ = fs::remove_dir_all(d);
    }
}

#[cfg(test)]
mod tiny_video_tests {
    use super::*;

    fn os(xs: &[&str]) -> Vec<OsString> {
        xs.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_gpu_encoder_that_wont_start_is_swapped_for_the_cpu_one() {
        let block = os(&["-c:v", "h264_nvenc", "-preset", "p5", "-cq", "20", "-b:v", "0"]);
        LAST_VENC.with(|l| *l.borrow_mut() = Some((block.clone(), crate::encoders::Rate::Quality(20))));
        let mut args = os(&["-i", "no-such-clip.mp4", "-map", "0:v:0"]);
        args.extend(block.clone());
        args.extend(os(&["-g", "60", "out.mp4"]));
        let err = "[enc:h264_nvenc @ 0] Could not open encoder before EOF";
        let cpu = cpu_instead(&args, err).expect("swapped");
        let s: Vec<String> = cpu.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let at = s.iter().position(|a| a == "-c:v").unwrap();
        assert_eq!(s[at + 1], "libopenh264");
        assert!(!s.iter().any(|a| a == "h264_nvenc" || a == "-cq"), "{s:?}");
        assert_eq!(&s[..4], ["-i", "no-such-clip.mp4", "-map", "0:v:0"]);
        assert_eq!(&s[s.len() - 3..], ["-g", "60", "out.mp4"]);
        // Some other failure: left alone.
        assert!(cpu_instead(&args, "No such file or directory").is_none());
        // Already on the CPU: nothing to swap to.
        let block = os(&["-c:v", "libopenh264", "-b:v", "10000k"]);
        LAST_VENC.with(|l| *l.borrow_mut() = Some((block.clone(), crate::encoders::Rate::Quality(20))));
        let mut args = os(&["-i", "x.mp4"]);
        args.extend(block);
        assert!(cpu_instead(&args, err).is_none());
    }

    /// A 64×114 clip (too narrow for NVENC) trims exactly instead of failing.
    #[test]
    fn a_tiny_video_trims() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("hindsight-tiny-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tiny.mp4");
        let mut a = crate::ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=64x114:rate=30", "-f", "lavfi", "-i", "sine", "-t", "4", "-c:v", "libopenh264", "-b:v", "300k", "-c:a", "aac", "-shortest"]);
        a.push(src.clone().into());
        crate::ffmpeg::run("ffmpeg", &a).unwrap();
        let out = trim(&src.to_string_lossy(), 1.0, 3.0, true, &AudioEdit::default()).expect("trimmed");
        let p = probe(&out).unwrap();
        assert_eq!((p.width, p.height), (64, 114));
        assert!((p.duration - 2.0).abs() < 0.3, "{}", p.duration);
        // A small file, not one at a 1080p bitrate.
        assert!(fs::metadata(&out).unwrap().len() < 500_000);
        let _ = fs::remove_dir_all(&dir);
    }
}
