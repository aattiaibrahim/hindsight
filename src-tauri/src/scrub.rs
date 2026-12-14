//! Smooth scrubbing for clips whose keyframes are far apart.
//!
//! A player can only start decoding at a keyframe, so to show any spot it decodes
//! from the keyframe before it. Hindsight records one a second, but other recorders
//! (Ascent, some OBS setups) can leave 5–10 s between them: every jump while
//! scrubbing then decodes hundreds of frames (about 7 frames a second in Chrome,
//! against about 58), which looks frozen or torn.
//!
//! The same copy is how a clip plays whose video the player can't show at all (HEVC on a
//! PC without Microsoft's HEVC Video Extensions, see encoders::player_shows): FFmpeg
//! reads it fine, so the copy is plain H.264.
//!
//! For those clips Studio plays a preview copy instead, made once on the GPU with a
//! keyframe every half second and kept in the app's cache. Only the preview uses it:
//! trims, saves and exports still read the original.

use crate::ffmpeg::OutputTied;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Keyframes further apart than this (seconds) make scrubbing slow enough to fix.
pub const SLOW_GAP: f64 = 2.5;
/// The cache keeps at most this much, and nothing older than this.
const KEEP_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// The timeline's frames are quick to make again: less for them.
const KEEP_FRAMES: u64 = 3 * 1024 * 1024 * 1024 / 2;
const KEEP_AGE: Duration = Duration::from_secs(14 * 24 * 3600);

/// The largest gap between keyframes in the first 30 s (seconds), None if it can't tell.
/// A clip with a single keyframe in that stretch counts as the whole stretch.
pub fn keyframe_gap(path: &str) -> Option<f64> {
    let mut a = crate::ffmpeg::args(&["-v", "error", "-select_streams", "v:0", "-skip_frame", "nokey", "-read_intervals", "%+30", "-show_entries", "frame=pts_time", "-of", "csv=p=0"]);
    a.push(path.into());
    let text = crate::ffmpeg::run("ffprobe", &a).ok()?;
    let keys: Vec<f64> = text.lines().filter_map(|l| l.trim().trim_end_matches(',').parse().ok()).collect();
    gap_of(&keys, crate::library::probe(path).ok().map(|p| p.duration))
}

fn gap_of(keys: &[f64], duration: Option<f64>) -> Option<f64> {
    match keys {
        [] => None,
        [_] => Some(duration.unwrap_or(30.0).min(30.0)),
        _ => keys.windows(2).map(|w| w[1] - w[0]).fold(None, |m: Option<f64>, g| Some(m.map_or(g, |m| m.max(g)))),
    }
}

/// Where a clip's copy goes: named after its path, size and date, so an edited
/// clip (same name, new content) gets a new copy.
fn copy_for(dir: &Path, path: &str) -> Option<PathBuf> {
    let m = fs::metadata(path).ok()?;
    let mtime = m.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis();
    let mut h = Sha256::new();
    h.update(path.to_lowercase().as_bytes());
    h.update(m.len().to_le_bytes());
    h.update(mtime.to_le_bytes());
    let name: String = h.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect();
    Some(dir.join(format!("{name}.mp4")))
}

/// Clips being copied right now (opening the same clip twice waits for the first).
static MAKING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Does the player need a copy of this clip: its video can't be shown here (or Studio
/// saw no picture: `picture`), or its keyframes are too far apart to scrub.
fn needs_copy(path: &str, picture: bool) -> bool {
    picture
        || crate::prepare::probe(path).is_ok_and(|p| !crate::encoders::player_shows(&p.codec))
        || keyframe_gap(path).is_some_and(|g| g > SLOW_GAP)
}

/// Make the copy ahead of time (while the PC is idle) for a clip the player can't show,
/// so it opens with its picture straight away. Nothing for clips that play as they are.
pub fn prepare_copy(dir: &Path, path: &str) {
    if crate::prepare::probe(path).is_ok_and(|p| !crate::encoders::player_shows(&p.codec)) {
        let _ = smooth_copy(dir, path, false, |_| {});
    }
}

/// The copy to play for `path`: None when the clip plays and scrubs fine as it is.
/// Makes it the first time (reporting seconds done to `progress`), else reuses it.
/// `picture`: Studio saw no picture, so make one whatever the clip looks like.
pub fn smooth_copy(dir: &Path, path: &str, picture: bool, progress: impl Fn(f64) + 'static) -> Result<Option<PathBuf>, String> {
    let out = copy_for(dir, path).ok_or("That clip can't be read.")?;
    if out.is_file() {
        let _ = filetime_touch(&out);
        return Ok(Some(out));
    }
    if !needs_copy(path, picture) {
        return Ok(None);
    }
    // One at a time per clip.
    loop {
        let mut m = MAKING.lock().unwrap_or_else(|e| e.into_inner());
        let set = m.get_or_insert_with(HashSet::new);
        if set.insert(path.to_lowercase()) {
            break;
        }
        drop(m);
        // You opened a clip whose copy was being made ahead of time: full speed now.
        if !crate::background::active() {
            crate::background::hurry();
        }
        std::thread::sleep(Duration::from_millis(400));
        if out.is_file() {
            return Ok(Some(out));
        }
    }
    let result = make(dir, path, &out, progress);
    MAKING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).remove(&path.to_lowercase());
    result.map(Some)
}

fn make(dir: &Path, path: &str, out: &Path, progress: impl Fn(f64) + 'static) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    prune(dir, KEEP_BYTES);
    let tmp = out.with_extension("making.mp4");
    let _ = fs::remove_file(&tmp);
    // H.264 on the GPU, a keyframe every half second (at 60 fps) and no B-frames, so any
    // spot is at most 30 frames from one; at most 1080p (it's only a preview). Every
    // audio track comes along in order, so the preview sounds the same.
    let mut a = crate::ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-i"]);
    a.push(path.into());
    a.extend(crate::ffmpeg::args(&[
        "-map", "0:v:0", "-map", "0:a?",
        "-vf", "scale=-2:'min(1080,ih)'",
    ]));
    let video = crate::encoders::args("h264", crate::encoders::Rate::Quality(27), crate::encoders::Speed::Fast, &["-preset", "p2", "-cq", "27", "-pix_fmt", "yuv420p"]);
    a.extend(video.into_iter().map(std::ffi::OsString::from));
    a.extend(crate::ffmpeg::args(&[
        // A keyframe every 30 frames and no B-frames: any spot is quick to seek to.
        "-g", "30", "-bf", "0",
        "-c:a", "aac", "-b:a", "160k",
        "-movflags", "+faststart",
    ]));
    a.push(tmp.clone().into());
    let ran = crate::ffmpeg::with_progress(progress, || crate::ffmpeg::run("ffmpeg", &a));
    if let Err(e) = ran {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Couldn't make a preview copy: {e}"));
    }
    fs::rename(&tmp, out).map_err(|e| e.to_string())?;
    Ok(out.to_path_buf())
}

/// A clip's frames, small (540p) and ready to show, for its timeline: the picture over it
/// while the mouse moves, and the player's while you drag.
///
/// Landing on a spot means decoding every frame since the keyframe before it, and the
/// player takes in about one per screen refresh: up to half a second for each spot (a
/// whole one at 60 Hz), on any graphics card. Dragging could never be smooth that way.
/// These are JPEGs, one after the other in one file, so showing any of them takes a
/// few milliseconds.
#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Frames {
    pub file: String,
    /// Where each picture starts in the file, then the file's length.
    pub starts: Vec<usize>,
    /// Seconds between two pictures.
    pub step: f64,
}

/// At most this many pictures, and no closer together than this.
const FRAMES_MAX: f64 = 900.0;
const FRAMES_STEP: f64 = 0.05;
/// Longer clips than this only have their keyframes decoded (one a second in Hindsight's).
const FRAMES_EVERY: f64 = 180.0;
/// Reading a recording longer than this only for its timeline isn't worth it.
const FRAMES_LONGEST: f64 = 600.0;

/// Seconds between two pictures for a clip this long, None for none at all.
fn frames_step(duration: f64) -> Option<f64> {
    if !(0.2..=FRAMES_LONGEST).contains(&duration) {
        return None;
    }
    let least = if duration > FRAMES_EVERY { 1.0 } else { FRAMES_STEP };
    Some((duration / FRAMES_MAX).max(least))
}

/// Where the JPEGs in a file of them start, then its length. (Inside a JPEG's picture
/// data an FF is always followed by 00 or a restart mark, so FF D8 only starts one.)
fn jpeg_starts(b: &[u8]) -> Vec<usize> {
    let mut at: Vec<usize> = b.windows(3).enumerate().filter(|(_, w)| *w == [0xFF, 0xD8, 0xFF]).map(|(i, _)| i).collect();
    at.push(b.len());
    at
}

/// The clip's frames for its timeline, made the first time. None: too long for that, or
/// another clip was opened meanwhile.
pub fn frames(dir: &Path, path: &str) -> Result<Option<Frames>, String> {
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
    static LATEST: AtomicU64 = AtomicU64::new(0);
    static TURN: Mutex<()> = Mutex::new(());
    let me = LATEST.fetch_add(1, SeqCst) + 1;
    let duration = crate::library::probe(path)?.duration;
    let Some(step) = frames_step(duration) else { return Ok(None) };
    // One at a time, and only for the clip you're on.
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if LATEST.load(SeqCst) != me {
        return Ok(None);
    }
    let name = || copy_for(dir, path).map(|c| c.with_extension("jpg"));
    let out = name().ok_or("That clip can't be read.")?;
    let read = |p: &Path| -> Result<Option<Frames>, String> {
        let starts = jpeg_starts(&fs::read(p).map_err(|e| e.to_string())?);
        Ok((starts.len() > 1).then(|| Frames { file: out.to_string_lossy().into_owned(), starts, step }))
    };
    if out.is_file() {
        let _ = filetime_touch(&out);
        return read(&out);
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    prune(dir, KEEP_FRAMES);
    let tmp = out.with_extension("making.jpg");
    let mut a = crate::ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-hwaccel", "d3d11va", "-threads", "2"]);
    if duration > FRAMES_EVERY {
        a.extend(crate::ffmpeg::args(&["-skip_frame", "nokey"]));
    }
    a.push("-i".into());
    // Read through the app's own media server: FFmpeg opening the file itself would stop
    // it from being renamed, moved (Keep) or deleted meanwhile.
    let server = crate::media_server::base();
    a.push(match &server {
        Some(b) => format!("{b}{}", crate::library::url_encode(path)).into(),
        None => path.into(),
    });
    let vf = format!(
        "fps=1/{step:.6}:start_time=0,scale=w='2*trunc(oh*dar/2)':h='min(540,2*trunc(ih/2))':flags=bilinear:out_range=full:out_color_matrix=bt601,setsar=1,format=yuvj420p"
    );
    a.extend(crate::ffmpeg::args(&["-map", "0:v:0", "-an", "-vf", &vf, "-c:v", "mjpeg", "-q:v", "7", "-f", "image2pipe"]));
    a.push(tmp.clone().into());
    let ran = crate::ffmpeg::cmd("ffmpeg").args(&a).output_tied().map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&ran.stderr);
    // Cut short (the NAS went away), or the clip was saved over meanwhile: not kept.
    let whole = ran.status.success() && !said.contains("ends prematurely") && name().as_ref() == Some(&out);
    if !whole || fs::rename(&tmp, &out).is_err() {
        let _ = fs::remove_file(&tmp);
        let why = said.lines().last().unwrap_or_default().to_string();
        return Err(format!("Couldn't make the timeline's frames. {}", server.map_or(why.clone(), |b| why.replace(&b, ""))));
    }
    read(&out)
}

/// Mark a copy as just used (the cache drops the least recently used first).
fn filetime_touch(p: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new().append(true).open(p)?.set_modified(SystemTime::now())
}

/// Drop copies older than two weeks, then the least recently used beyond `keep` bytes.
fn prune(dir: &Path, keep: u64) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (e.path(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
        })
        .collect();
    let now = SystemTime::now();
    files.retain(|(p, _, t)| {
        let old = now.duration_since(*t).unwrap_or_default() > KEEP_AGE;
        if old {
            let _ = fs::remove_file(p);
        }
        !old
    });
    files.sort_by(|a, b| b.2.cmp(&a.2));
    let mut total = 0u64;
    for (p, len, _) in files {
        total += len;
        if total > keep {
            let _ = fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_biggest_gap_between_keyframes_is_what_counts() {
        assert_eq!(gap_of(&[0.0, 1.0, 2.0, 3.0], None), Some(1.0));
        assert_eq!(gap_of(&[0.0, 1.0, 9.5], None), Some(8.5));
        assert_eq!(gap_of(&[0.0], Some(12.0)), Some(12.0));
        assert_eq!(gap_of(&[], None), None);
    }

    #[test]
    fn frames_fit_the_clip() {
        assert_eq!(frames_step(30.0), Some(0.05));
        assert_eq!(frames_step(90.0), Some(0.1));
        assert_eq!(frames_step(300.0), Some(1.0));
        assert_eq!(frames_step(0.0), None);
        assert_eq!(frames_step(3600.0), None);
        assert_eq!(jpeg_starts(&[0xFF, 0xD8, 0xFF, 0xDB, 1, 0xFF, 0, 0xFF, 0xD9, 0xFF, 0xD8, 0xFF, 0xE0]), vec![0, 9, 13]);
        assert_eq!(jpeg_starts(&[]), vec![0]);
    }

    /// A clip's frames are all there, nothing half made is left, and
    /// the second time they're simply read.
    #[test]
    fn frames_of_a_clip() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        crate::media_server::start();
        let d = std::env::temp_dir().join(format!("hs-frames-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let src = d.join("clip é.mp4");
        let mut a = crate::ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30", "-t", "3", "-c:v", "mpeg4"]);
        a.push(src.clone().into());
        crate::ffmpeg::run("ffmpeg", &a).unwrap();
        let s = src.to_string_lossy().into_owned();
        let cache = d.join("cache");
        let made = frames(&cache, &s).unwrap().expect("frames");
        assert!((59..=62).contains(&(made.starts.len() - 1)), "{} pictures", made.starts.len() - 1);
        assert_eq!(*made.starts.last().unwrap() as u64, fs::metadata(&made.file).unwrap().len());
        assert_eq!(frames(&cache, &s).unwrap(), Some(made));
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1, "nothing half made left over");
        let _ = fs::remove_dir_all(&d);
    }

    /// FRAMES_CLIP=<clip>: its frames, made into FRAMES_DIR, and the time it took.
    #[test]
    #[ignore]
    fn live_frames() {
        crate::ffmpeg::init(None);
        crate::media_server::start();
        let (clip, dir) = (std::env::var("FRAMES_CLIP").unwrap(), PathBuf::from(std::env::var("FRAMES_DIR").unwrap()));
        for _ in 0..2 {
            let t = std::time::Instant::now();
            let f = frames(&dir, &clip).unwrap().unwrap();
            println!("FRAMES {} ms, {} pictures, {} MB, step {}", t.elapsed().as_millis(), f.starts.len() - 1, f.starts.last().unwrap() / 1_000_000, f.step);
        }
    }

    /// An HEVC clip that scrubs fine needs no copy, until Studio says it shows no
    /// picture (no HEVC Video Extensions): then it gets an H.264 copy, every track kept.
    #[test]
    fn copy_for_a_clip_the_player_cannot_show() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() || !crate::encoders::is_nvenc() {
            return;
        }
        let d = std::env::temp_dir().join(format!("hs-scrub-hevc-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let src = d.join("hevc.mkv");
        let mut a = crate::ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono",
            "-t", "4", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "hevc_nvenc", "-g", "60", "-c:a", "aac",
        ]);
        a.push(src.clone().into());
        crate::ffmpeg::run("ffmpeg", &a).unwrap();
        let s = src.to_string_lossy().into_owned();
        let cache = d.join("cache");
        assert_eq!(smooth_copy(&cache, &s, false, |_| {}).unwrap(), None, "plays and scrubs fine as it is");
        let out = smooth_copy(&cache, &s, true, |_| {}).unwrap().expect("a copy once there's no picture");
        let p = crate::library::probe(&out.to_string_lossy()).unwrap();
        assert_eq!(p.codec, "h264");
        assert_eq!(p.audio_tracks, 2);
        // Made once: now it's simply reused.
        assert_eq!(smooth_copy(&cache, &s, false, |_| {}).unwrap(), Some(out));
        let _ = fs::remove_dir_all(&d);
    }

    /// Makes a clip with a keyframe every 10 s, then its smooth copy, and checks the
    /// copy has a keyframe at least every second, the same length and both tracks.
    #[test]
    #[ignore]
    fn live_smooth_copy() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("hs-scrub-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let src = d.join("slow.mp4");
        let mut a = crate::ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono",
            "-t", "20", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "h264_nvenc", "-g", "600", "-bf", "2", "-c:a", "aac",
        ]);
        a.push(src.clone().into());
        crate::ffmpeg::run("ffmpeg", &a).unwrap();
        let s = src.to_string_lossy().into_owned();
        assert!(keyframe_gap(&s).unwrap() > SLOW_GAP);
        let cache = d.join("cache");
        let t = std::time::Instant::now();
        let out = smooth_copy(&cache, &s, false, |_| {}).unwrap().expect("a copy for a slow clip");
        println!("copy made in {:.1} s", t.elapsed().as_secs_f64());
        let o = out.to_string_lossy().into_owned();
        assert!(keyframe_gap(&o).unwrap() <= 1.0, "gap {:?}", keyframe_gap(&o));
        let (pi, po) = (crate::library::probe(&s).unwrap(), crate::library::probe(&o).unwrap());
        assert!((pi.duration - po.duration).abs() < 0.2, "{} vs {}", pi.duration, po.duration);
        assert_eq!(po.audio_tracks, 2);
        // The second time it's the same file, made once.
        assert_eq!(smooth_copy(&cache, &s, false, |_| {}).unwrap(), Some(out));
        let _ = fs::remove_dir_all(&d);
    }
}
