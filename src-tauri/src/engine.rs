//! The replay buffer and recorder.
//!
//! ffmpeg grabs the monitor on the GPU (ddagrab) and encodes with NVENC into
//! 2-second MKV segments in a rolling ring on disk. Saving a clip joins the
//! last N segments without re-encoding.
//!
//! Recording reuses the same capture: while it runs, every finished segment is
//! copied out of the ring into a hidden folder next to the final file, and on
//! stop they are joined. If Hindsight crashes mid-recording, the copied segments
//! are still there and get recovered on the next start.
//!
//! A supervisor thread checks the monitor layout every second. When it changes
//! (Win+P, a monitor plugged in, a resolution change) or ffmpeg dies, it starts
//! a fresh "generation" on the right monitor, so capture never stays black.

use crate::{audio, ffmpeg, games, monitors, native, settings::Settings};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::io::{ErrorKind, Read};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const SEG_SECONDS: u32 = 2;
/// Video starts ~0.12 s before ffmpeg connects to the audio sockets (measured
/// with a flash + click test), so audio is shifted later by this much.
const AUDIO_DELAY_SECS: f64 = 0.12;
/// Refuse to save a clip with less free space than this.
const MIN_FREE_FOR_CLIP: u64 = 300 * 1024 * 1024;
/// Stop a recording automatically below this much free space.
const MIN_FREE_FOR_RECORDING: u64 = 1536 * 1024 * 1024;
pub const RECORDING_DIR_PREFIX: &str = ".rewind-recording-";

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub enabled: bool,
    pub running: bool,
    pub monitor: Option<String>,
    pub width: i32,
    pub height: i32,
    pub encoder: String,
    pub fps: u32,
    pub buffered_seconds: u32,
    pub buffer_seconds: u32,
    pub restarts: u32,
    pub last_error: Option<String>,
    /// e.g. ["Desktop: Speakers (Realtek)", "Mic (mono): USB Microphone"]
    pub audio: Vec<String>,
    pub audio_error: Option<String>,
    /// The game in front, if one is detected
    pub game: Option<String>,
    pub recording: bool,
    pub recording_seconds: u32,
    /// Set when a recording finishes (incl. auto-stop); the app turns it into an event
    pub finished_recordings: Vec<String>,
    pub recording_error: Option<String>,
    /// Buffer kept in memory (true) or on disk
    pub in_ram: bool,
    pub buffer_mb: u32,
    /// Times the watchdog had to restart a frozen capture
    pub freezes: u32,
    /// "native" (WGC + NVENC) or "ffmpeg" (compatibility)
    pub engine: String,
}

#[derive(Clone)]
struct Gen {
    dir: PathBuf,
    width: i32,
    height: i32,
    encoder: String,
    fps: u32,
    /// RAM mode: finished segments live here instead of in `dir`.
    ram: Option<Arc<RamRing>>,
}

/// The RAM buffer for one generation: the newest finished segments, in order.
struct RamRing {
    segs: Mutex<VecDeque<(u64, Arc<Vec<u8>>)>>,
    cap: Mutex<usize>,
    stop: AtomicBool,
    /// When the newest finished segment arrived (freeze detection).
    last_push: Mutex<Instant>,
}

impl RamRing {
    fn push(&self, seq: u64, data: Vec<u8>) {
        *self.last_push.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        let mut q = self.segs.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back((seq, Arc::new(data)));
        let cap = *self.cap.lock().unwrap_or_else(|e| e.into_inner());
        while q.len() > cap {
            q.pop_front();
        }
    }
    fn bytes(&self) -> usize {
        self.segs.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, d)| d.len()).sum()
    }
}

/// One finished segment, wherever it lives.
#[derive(Clone)]
enum Seg {
    File(PathBuf),
    Ram(Arc<Vec<u8>>),
}

#[derive(Clone)]
struct SegRef {
    /// Unique and stable for the segment's lifetime.
    id: String,
    seg: Seg,
}

fn segments_of(g: &Gen) -> Vec<SegRef> {
    match &g.ram {
        Some(r) => r
            .segs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(n, d)| SegRef { id: format!("{}#{n}", g.dir.display()), seg: Seg::Ram(d.clone()) })
            .collect(),
        None => read_list(&g.dir)
            .into_iter()
            .map(|p| {
                let m = fs::metadata(&p).and_then(|m| m.modified()).ok();
                SegRef { id: format!("{}|{:?}", p.display(), m), seg: Seg::File(p) }
            })
            .collect(),
    }
}

impl Gen {
    /// Segments with the same key can be joined without re-encoding.
    fn key(&self) -> String {
        format!("{}x{}_{}_{}", self.width, self.height, self.encoder, self.fps)
    }
}

struct Recording {
    started: Instant,
    tmp: PathBuf,
    out: PathBuf,
    seen: HashSet<String>,
    seq: u32,
    last_disk_check: Instant,
}

enum Cmd {
    Restart,
    Shutdown(Sender<()>),
}

struct Running {
    child: Child,
    sig: String,
    log: Arc<Mutex<VecDeque<String>>>,
    started: Instant,
    dir: PathBuf,
    _audio: Vec<audio::Capture>,
    ram: Option<Arc<RamRing>>,
    /// Grabbing with Windows Graphics Capture (gfxcapture) rather than ddagrab
    wgc: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(r) = &self.ram {
            r.stop.store(true, Ordering::Relaxed);
        }
    }
}

struct Spawned {
    wgc: bool,
    child: Child,
    log: Arc<Mutex<VecDeque<String>>>,
    audio: Vec<audio::Capture>,
    labels: Vec<String>,
    audio_error: Option<String>,
    ram: Option<Arc<RamRing>>,
}

pub struct Engine {
    status: Arc<Mutex<Status>>,
    gens: Arc<Mutex<Vec<Gen>>>,
    rec: Arc<Mutex<Option<Recording>>>,
    native: Arc<Mutex<NativeState>>,
    tx: Mutex<Sender<Cmd>>,
    buffer_root: PathBuf,
    settings: Arc<Mutex<Settings>>,
}

/// The native engine (WGC + NVENC, see native/): the running pipeline, the
/// buffers clips are cut from, and a recording in progress.
#[derive(Default)]
struct NativeState {
    run: Option<NativeRun>,
    /// Buffers of this run and earlier compatible runs, oldest first.
    runs: Vec<Arc<native::pipeline::Buffers>>,
    rec: Option<NativeRec>,
    failures: u32,
    /// When native capture last gave up (it's tried again after `NATIVE_RETRY`).
    gave_up_at: Option<Instant>,
}

struct NativeRun {
    window: Option<native::window::WindowId>,
    /// `window` is the game's, picked by Hindsight (Record only the game), not chosen in Live.
    auto: bool,
    p: native::pipeline::Pipeline,
    sig: String,
    started: Instant,
    recording_part: Option<u32>,
}

struct NativeRec {
    tmp: PathBuf,
    out: PathBuf,
    started: Instant,
    next_part: u32,
    last_disk_check: Instant,
}

/// Native capture hands over to compatibility capture after this many failed starts...
const NATIVE_MAX_FAILURES: u32 = 3;
/// ...and is tried again this long after (e.g. once an NVIDIA driver update,
/// which takes the GPU away for a minute or two, has finished).
const NATIVE_RETRY: Duration = Duration::from_secs(120);

/// Still on a window chosen in Live after going back to the screen: nothing may be saved
/// from it. The game's own window stands in for the screen, so clips of it are fine.
fn left_window(window: Option<native::window::WindowId>, auto: bool) -> bool {
    window.is_some() && !auto
}

/// The supervisor's inbox, for wake().
static WAKE: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);

/// Look at the capture again now rather than at the next once-a-second check (the
/// game's window was left: back to the screen without recording a second of the game).
pub fn wake() {
    if let Some(tx) = WAKE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(Cmd::Restart);
    }
}

impl Engine {
    pub fn start(settings: Arc<Mutex<Settings>>, buffer_root: PathBuf) -> Engine {
        let _ = fs::remove_dir_all(&buffer_root);
        let _ = fs::create_dir_all(&buffer_root);
        let (tx, rx) = channel();
        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
        let status = Arc::new(Mutex::new(Status::default()));
        let gens = Arc::new(Mutex::new(Vec::new()));
        let rec = Arc::new(Mutex::new(None));
        let native = Arc::new(Mutex::new(NativeState::default()));
        let (s, g, r, n, root, set) = (status.clone(), gens.clone(), rec.clone(), native.clone(), buffer_root.clone(), settings.clone());
        thread::spawn(move || supervise(set, s, g, r, n, root, rx));
        Engine { status, gens, rec, native, tx: Mutex::new(tx), buffer_root, settings }
    }

    /// Capture again after `shutdown`, for when the app keeps running after all (Windows
    /// refused to start an update's installer: Hindsight had stopped capturing for it
    /// and, before, stayed that way until it was reopened). The old buffer is gone.
    pub fn resume(&self) {
        self.gens.lock().unwrap_or_else(|e| e.into_inner()).clear();
        {
            let mut n = self.native.lock().unwrap_or_else(|e| e.into_inner());
            n.run = None;
            n.runs.clear();
        }
        let _ = fs::create_dir_all(&self.buffer_root);
        let (tx, rx) = channel();
        *self.tx.lock().unwrap_or_else(|e| e.into_inner()) = tx;
        let (s, g, r, n, root, set) = (self.status.clone(), self.gens.clone(), self.rec.clone(), self.native.clone(), self.buffer_root.clone(), self.settings.clone());
        thread::spawn(move || supervise(set, s, g, r, n, root, rx));
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Hand over finished recordings once (the caller announces them).
    pub fn take_finished_recordings(&self) -> (Vec<String>, Option<String>) {
        let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
        (std::mem::take(&mut st.finished_recordings), st.recording_error.take())
    }

    pub fn change_window_source(&self, window: Option<native::window::WindowId>) {
        let mut state = self.native.lock().unwrap_or_else(|e| e.into_inner());
        let mut selected = native::window::SELECTED.lock().unwrap_or_else(|e| e.into_inner());
        if *selected != window {
            state.runs.clear();
            state.failures = 0;
            state.gave_up_at = None;
            *selected = window;
        }
        drop(selected);
        drop(state);
        self.restart();
    }

    pub fn check_window_source(&self, require_buffer: bool) -> Result<(), String> {
        if let Some(window) = native::window::selected() {
            if window.dimensions().is_none() {
                return Err("Restore the selected app window or choose another source in Live.".into());
            }
            let state = self.native.lock().unwrap_or_else(|e| e.into_inner());
            let mismatched = state.run.as_ref().is_some_and(|run| run.window != Some(window) || run.p.failed().is_some());
            if mismatched || (require_buffer && state.run.is_none()) {
                return Err("The selected app capture is getting ready. Try again in a moment.".into());
            }
        } else if self.native.lock().unwrap_or_else(|e| e.into_inner()).run.as_ref().is_some_and(|run| left_window(run.window, run.auto)) {
            return Err("The screen capture is getting ready. Try again in a moment.".into());
        }
        Ok(())
    }

    pub fn restart(&self) {
        let _ = self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(Cmd::Restart);
    }

    /// Stop ffmpeg cleanly before the app exits (finishing any recording first).
    pub fn shutdown(&self) {
        // Let clips being saved finish first: quitting (or updating) mid-save
        // would leave a half-written file.
        let until = std::time::Instant::now() + Duration::from_secs(90);
        while saves_in_progress() > 0 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        if self.is_recording() {
            let _ = self.stop_recording();
        }
        // Stop the native pipeline (joins its capture thread).
        self.native.lock().unwrap_or_else(|e| e.into_inner()).run = None;
        let (done_tx, done_rx) = channel();
        if self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(Cmd::Shutdown(done_tx)).is_ok() {
            let _ = done_rx.recv_timeout(Duration::from_secs(4));
        }
    }

    /// How far back a clip can reach now, in seconds. The main engine keeps a little more
    /// than the clip length (less 2 s for the keyframe before the start).
    pub fn reach(&self, buffer_seconds: u32) -> u32 {
        if self.native.lock().unwrap_or_else(|e| e.into_inner()).runs.is_empty() {
            buffer_seconds
        } else {
            buffer_seconds + native::pipeline::KEEP_EXTRA - 2
        }
    }

    /// Write the last `seconds` of the buffer to `out` (an .mkv path). Returns when its last
    /// picture was recorded (Unix ms; None: compatibility capture doesn't say).
    pub fn save_clip(&self, seconds: u32, out: &Path) -> Result<Option<i64>, String> {
        let _saving = SaveGuard::new();
        check_space(out, MIN_FREE_FOR_CLIP)?;
        self.check_window_source(true)?;
        let native_runs = self.native.lock().unwrap_or_else(|e| e.into_inner()).runs.clone();
        if !native_runs.is_empty() {
            return native::pipeline::save(&native_runs, seconds, out, &self.buffer_root).map(Some);
        }
        let gens = self.gens.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let newest = gens.last().ok_or("The replay buffer isn't running yet.")?;
        wait_for_next_segment(newest);

        let need = seconds.div_ceil(SEG_SECONDS) as usize;
        let segs = collect_segments(&gens, need);
        if segs.is_empty() {
            return Err("Nothing buffered yet. Wait a couple of seconds.".into());
        }
        concat(&segs, out, &self.buffer_root)?;
        // What the diagnostics can tell about this clip (the main engine keeps more).
        let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        crate::diag::event(&format!(
            "clip saved: \"{name}\" ({seconds} s, compatibility capture with {}); in front: {}",
            self.grabber(),
            games::foreground_game().unwrap_or_else(|| "not a game".into())
        ));
        Ok(None)
    }

    /// Compatibility capture's way of grabbing the screen, for the diagnostics.
    pub fn grabber(&self) -> &'static str {
        match GRABBER.load(Ordering::Relaxed) {
            GRAB_WGC => "Windows Graphics Capture",
            GRAB_WGC_FAILED => "Desktop Duplication (Windows Graphics Capture didn't run)",
            _ => "Desktop Duplication",
        }
    }

    /// Each sound track right now, for the diagnostics (main engine only).
    #[cfg(windows)]
    pub fn audio_now(&self) -> Vec<String> {
        self.native.lock().unwrap_or_else(|e| e.into_inner()).run.as_ref().map(|r| r.p.audio_now()).unwrap_or_default()
    }

    pub fn is_recording(&self) -> bool {
        self.rec.lock().unwrap_or_else(|e| e.into_inner()).is_some() || self.native.lock().unwrap_or_else(|e| e.into_inner()).rec.is_some()
    }

    /// Start a full recording that will be saved to `out`.
    pub fn start_recording(&self, out: &Path) -> Result<(), String> {
        if self.is_recording() {
            return Err("Already recording.".into());
        }
        self.check_window_source(false)?;
        let window = native::window::selected();
        check_space(out, MIN_FREE_FOR_RECORDING)?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let tmp = out
            .parent()
            .ok_or("Bad recording path")?
            .join(format!("{RECORDING_DIR_PREFIX}{stamp}"));
        fs::create_dir_all(&tmp).map_err(|e| format!("Can't create the recording folder: {e}"))?;

        // Native engine: the running pipeline streams straight into `tmp`.
        {
            let mut n = self.native.lock().unwrap_or_else(|e| e.into_inner());
            if window.is_some() || n.run.is_some() || !n.runs.is_empty() {
                let mut rec = NativeRec { tmp: tmp.clone(), out: out.to_path_buf(), started: Instant::now(), next_part: 0, last_disk_check: Instant::now() };
                if let Some(run) = n.run.as_mut() {
                    run.p.begin_recording(&tmp, rec.next_part)?;
                    run.recording_part = Some(rec.next_part);
                    rec.next_part += 1;
                }
                n.rec = Some(rec);
                drop(n);
                self.restart_if_idle();
                return Ok(());
            }
        }

        let mut rec = self.rec.lock().unwrap_or_else(|e| e.into_inner());
        // Everything already in the buffer is from before "start": skip it.
        let mut seen = HashSet::new();
        for g in self.gens.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            seen.extend(segments_of(g).into_iter().map(|s| s.id));
        }
        *rec = Some(Recording {
            started: Instant::now(),
            tmp,
            out: out.to_path_buf(),
            seen,
            seq: 0,
            last_disk_check: Instant::now(),
        });
        drop(rec);
        self.restart_if_idle();
        Ok(())
    }

    /// Stop recording and join the pieces. Returns the saved file(s).
    pub fn stop_recording(&self) -> Result<Vec<String>, String> {
        let native_rec = {
            let mut n = self.native.lock().unwrap_or_else(|e| e.into_inner());
            let rec = n.rec.take();
            if rec.is_some()
                && let Some(run) = n.run.as_mut()
                && run.recording_part.take().is_some()
            {
                run.p.end_recording();
            }
            rec
        };
        if let Some(rec) = native_rec {
            native::pipeline::mux_recording_parts(&rec.tmp);
            return finalize(&rec.tmp, &rec.out, &self.buffer_root);
        }
        if let Some(newest) = self.gens.lock().unwrap_or_else(|e| e.into_inner()).last().cloned() {
            wait_for_next_segment(&newest);
        }
        let mut guard = self.rec.lock().unwrap_or_else(|e| e.into_inner());
        let mut rec = guard.take().ok_or("Not recording.")?;
        copy_new_segments(&mut rec, &self.gens.lock().unwrap_or_else(|e| e.into_inner()));
        drop(guard);
        finalize(&rec.tmp, &rec.out, &self.buffer_root)
    }

    fn restart_if_idle(&self) {
        // Nudge the supervisor so capture starts now if the buffer was paused.
        let _ = self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(Cmd::Restart);
    }
}

fn check_space(path: &Path, min: u64) -> Result<(), String> {
    match ffmpeg::free_bytes(path) {
        Some(free) if free < min => Err(format!(
            "Not enough disk space ({} MB free). Free some space or change the clips folder.",
            free / 1024 / 1024
        )),
        _ => Ok(()),
    }
}

/// Wait for the segment being written right now, so output includes "now".
fn wait_for_next_segment(newest: &Gen) {
    let last = || segments_of(newest).last().map(|s| s.id.clone());
    let before = last();
    let deadline = Instant::now() + Duration::from_millis(SEG_SECONDS as u64 * 1000 + 700);
    while Instant::now() < deadline && last() == before {
        thread::sleep(Duration::from_millis(100));
    }
}

/// Join finished video files (same format) into `out` without re-encoding.
pub fn concat_files(files: &[PathBuf], out: &Path, scratch: &Path) -> Result<(), String> {
    let segs: Vec<Seg> = files.iter().cloned().map(Seg::File).collect();
    concat(&segs, out, scratch)
}

/// Join segments into `out` without re-encoding. RAM segments are written to
/// `scratch` only for the second this takes, then removed.
fn concat(segs: &[Seg], out: &Path, scratch: &Path) -> Result<(), String> {
    let parent = out.parent().ok_or("Bad output path")?;
    fs::create_dir_all(parent).map_err(|e| format!("Can't create clip folder: {e}"))?;
    let stamp = chrono::Local::now().format("%H%M%S%f");
    // In Hindsight's own buffer folder, not next to the clip: with Windows' Controlled
    // folder access on, Hindsight may not write in Videos (only ffmpeg is allowed),
    // and the block shows up as "cannot find the file specified".
    let staging = scratch.join(format!("save-{stamp}"));
    let mut paths = Vec::with_capacity(segs.len());
    for (i, s) in segs.iter().enumerate() {
        match s {
            Seg::File(p) => paths.push(p.clone()),
            Seg::Ram(d) => {
                fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
                let p = staging.join(format!("{i:06}.mkv"));
                fs::write(&p, d.as_slice()).map_err(|e| e.to_string())?;
                paths.push(p);
            }
        }
    }
    let list_path = scratch.join(format!("concat_{stamp}.txt"));
    let body: String = paths
        .iter()
        .map(|p| {
            let s = p.to_string_lossy().replace('\\', "/").replace('\'', r"'\''");
            format!("file '{s}'\n")
        })
        .collect();
    fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    fs::write(&list_path, body).map_err(|e| e.to_string())?;
    let mut args = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"]);
    args.push(list_path.clone().into());
    args.extend(ffmpeg::args(&["-map", "0", "-c", "copy"]));
    if out.extension().is_some_and(|e| e == "mp4") {
        // An MP4 loses the tracks' names, and Hindsight's own tags later, without these.
        args.extend(ffmpeg::args(&["-movflags", "+use_metadata_tags"]));
        args.extend(paths.first().map(|p| crate::library::keep_track_names(&p.to_string_lossy())).unwrap_or_default());
    }
    args.push(out.into());
    let result = ffmpeg::run("ffmpeg", &args);
    let _ = fs::remove_file(&list_path);
    let _ = fs::remove_dir_all(&staging);
    if result.is_err() {
        let _ = fs::remove_file(out);
    }
    result.map(|_| ())
}

fn read_list(dir: &Path) -> Vec<PathBuf> {
    fs::read_to_string(dir.join("list.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| dir.join(l))
        .collect()
}

/// The newest `max` finished segments, reaching back into older generations
/// only while they have the same resolution/codec (so they join cleanly).
fn collect_segments(gens: &[Gen], max: usize) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    let Some(newest) = gens.last() else {
        return out;
    };
    for g in gens.iter().rev() {
        if g.key() != newest.key() {
            break;
        }
        let mut segs: Vec<Seg> = segments_of(g).into_iter().map(|s| s.seg).collect();
        segs.append(&mut out);
        out = segs;
        if out.len() >= max {
            break;
        }
    }
    if out.len() > max {
        out.drain(..out.len() - max);
    }
    out
}

/// Copy finished segments that the recording hasn't taken yet.
/// File names carry order and format: 000012_1920x1080_av1_60.mkv
fn copy_new_segments(rec: &mut Recording, gens: &[Gen]) {
    for g in gens {
        for s in segments_of(g) {
            if rec.seen.insert(s.id) {
                let dest = rec.tmp.join(format!("{:06}_{}.mkv", rec.seq, g.key()));
                let ok = match &s.seg {
                    Seg::File(p) => fs::copy(p, &dest).is_ok(),
                    Seg::Ram(d) => fs::write(&dest, d.as_slice()).is_ok(),
                };
                if ok {
                    rec.seq += 1;
                }
            }
        }
    }
}

/// Keep at most `cap` RAM segments across the joinable generations, and free
/// generations that can't be joined to the newest one anyway.
fn trim_ram(gens: &[Gen], cap: usize) {
    let Some(newest) = gens.last() else { return };
    let mut kept = 0usize;
    for g in gens.iter().rev() {
        let Some(r) = &g.ram else { continue };
        let mut q = r.segs.lock().unwrap_or_else(|e| e.into_inner());
        if g.key() != newest.key() {
            q.clear();
            continue;
        }
        let room = cap.saturating_sub(kept);
        while q.len() > room {
            q.pop_front();
        }
        kept += q.len();
    }
}

/// Receive segments from ffmpeg: each segment arrives as one TCP connection.
fn serve_ram(listener: TcpListener, ring: Arc<RamRing>) {
    let _ = listener.set_nonblocking(true);
    let mut seq = 0u64;
    while !ring.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut sock, _)) => {
                let _ = sock.set_nonblocking(false);
                let mut buf = Vec::with_capacity(4 << 20);
                // An interrupted segment errors out here and is dropped.
                if sock.read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                    ring.push(seq, buf);
                    seq += 1;
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(20)),
            Err(_) => break,
        }
    }
}

/// Join a recording's pieces into an MP4, made and checked in its own folder: the pieces are
/// still there if it fails, or if the PC goes off (recovery then only takes the MKV pieces).
fn join_mp4(pieces: &[PathBuf], tmp: &Path, out: &Path, scratch: &Path) -> Result<(), String> {
    let made = tmp.join("joined.mp4");
    let segs: Vec<Seg> = pieces.iter().cloned().map(Seg::File).collect();
    concat(&segs, &made, scratch)?;
    let (was, now) = (crate::library::probe(&pieces[0].to_string_lossy())?, crate::library::probe(&made.to_string_lossy())?);
    let size = |p: &PathBuf| fs::metadata(p).map_or(0, |m| m.len());
    // The same video and sound, only copied: much smaller means some is missing.
    if now.codec != was.codec || now.audio_tracks != was.audio_tracks || size(&made) < pieces.iter().map(size).sum::<u64>() / 10 * 9 {
        return Err("the MP4 didn't come out the same".into());
    }
    fs::rename(&made, out).map_err(|e| e.to_string())
}

/// Join a recording folder into `out` (or "out (part N)" when the resolution
/// changed mid-recording), then delete the folder.
pub fn finalize(tmp: &Path, out: &Path, scratch: &Path) -> Result<Vec<String>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(tmp)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "mkv"))
        .collect();
    files.sort();
    if files.is_empty() {
        let _ = fs::remove_dir_all(tmp);
        return Err("The recording was too short to save.".into());
    }
    let key = |p: &PathBuf| {
        p.file_stem()
            .map(|s| s.to_string_lossy().split_once('_').map(|(_, k)| k.to_string()).unwrap_or_default())
            .unwrap_or_default()
    };
    let mut groups: Vec<Vec<PathBuf>> = Vec::new();
    for f in files {
        match groups.last_mut() {
            Some(g) if key(&g[0]) == key(&f) => g.push(f),
            _ => groups.push(vec![f]),
        }
    }
    let mut saved = Vec::new();
    let n = groups.len();
    for (i, g) in groups.iter().enumerate() {
        let target = if n == 1 {
            out.with_extension("mkv")
        } else {
            let stem = out.file_stem().unwrap_or_default().to_string_lossy();
            out.with_file_name(format!("{stem} (part {}).mkv", i + 1))
        };
        if out.extension().is_some_and(|e| e == "mp4") {
            let mp4 = target.with_extension("mp4");
            match join_mp4(g, tmp, &mp4, scratch) {
                Ok(()) => {
                    saved.push(mp4.to_string_lossy().into_owned());
                    continue;
                }
                Err(e) => crate::log!("[rewind] couldn't make the recording an MP4, saving an MKV: {e}"),
            }
        }
        let segs: Vec<Seg> = g.iter().cloned().map(Seg::File).collect();
        concat(&segs, &target, scratch)?;
        saved.push(target.to_string_lossy().into_owned());
    }
    let _ = fs::remove_dir_all(tmp);
    Ok(saved)
}

static SAVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Clips being written right now.
pub fn saves_in_progress() -> usize {
    SAVES.load(std::sync::atomic::Ordering::SeqCst)
}

/// Counts a save while it runs (also if it fails or panics).
struct SaveGuard;

impl SaveGuard {
    fn new() -> SaveGuard {
        SAVES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        SaveGuard
    }
}

impl Drop for SaveGuard {
    fn drop(&mut self) {
        SAVES.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Turn leftover recording folders (from a crash) into files.
pub fn recover_recordings(clips_dir: &Path, scratch: &Path) -> Vec<String> {
    let mut saved = Vec::new();
    let mut dirs = Vec::new();
    for top in [clips_dir.to_path_buf()]
        .into_iter()
        .chain(fs::read_dir(clips_dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()))
    {
        for e in fs::read_dir(&top).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() && name.starts_with(RECORDING_DIR_PREFIX) {
                dirs.push((top.clone(), name, e.path()));
            }
        }
    }
    for (parent, name, dir) in dirs {
        let stamp = name.trim_start_matches(RECORDING_DIR_PREFIX);
        let out = parent.join(format!("Recovered recording {stamp}.mkv"));
        // Native recordings leave raw parts: turn them into MKVs first.
        native::pipeline::mux_recording_parts(&dir);
        if let Ok(files) = finalize(&dir, &out, scratch) {
            saved.extend(files);
        }
    }
    saved
}

/// Clip size for a monitor: same as the monitor, or scaled to `height`
/// keeping the aspect ratio (even numbers, as encoders need).
pub fn output_size(m: &monitors::Monitor, height: u32) -> (i32, i32) {
    if height == 0 || height as i32 == m.height || m.height <= 0 {
        return (m.width, m.height);
    }
    let h = height as i32;
    let w = ((m.width as f64 * h as f64 / m.height as f64) / 2.0).round() as i32 * 2;
    (w, h)
}

/// The part of the monitor that's recorded, in pixels: (x, y, w, h).
pub fn area_px(s: &Settings, m: &monitors::Monitor) -> (i32, i32, i32, i32) {
    match s.capture_area {
        Some(a) => a.pixels(m.width, m.height),
        None => (0, 0, m.width, m.height),
    }
}

/// Clip size for these settings: the recorded area (or monitor), scaled to
/// the clip height. A recording area is never scaled up.
pub fn capture_size(s: &Settings, m: &monitors::Monitor) -> (i32, i32) {
    let (_, _, w, h) = area_px(s, m);
    if s.capture_area.is_some() && (s.output_height == 0 || s.output_height as i32 >= h) {
        return (w, h);
    }
    output_size(&monitors::Monitor { width: w, height: h, ..m.clone() }, s.output_height)
}

/// Compatibility capture's screen grabber. ddagrab (Desktop Duplication) can lose the
/// screen with 887a0026 (DXGI_ERROR_ACCESS_LOST) over and over: a friend's RX 9070 XT
/// with Ryzen graphics did every 10-60 s while gaming, 7-10 s of footage lost each
/// time. Windows Graphics Capture (ffmpeg's gfxcapture, what the native engine uses)
/// doesn't, so after LOSSES_TO_SWITCH losses close together the rest of the session
/// grabs with it. Not after one: a game taking the screen loses it once, ddagrab works
/// again when restarted, and gfxcapture can show Windows' yellow border (a friend's
/// Windows 11 23H2 did, though ffmpeg asks for none). If gfxcapture won't run, it's back
/// to ddagrab for good.
static GRABBER: AtomicU8 = AtomicU8::new(GRAB_DDA);
const GRAB_DDA: u8 = 0;
const GRAB_WGC: u8 = 1;
const GRAB_WGC_FAILED: u8 = 2;
#[cfg(test)]
static WGC_RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// A gfxcapture run that fails sooner than this after starting doesn't work here.
const WGC_TRIAL: Duration = Duration::from_secs(30);
/// When ddagrab lost the screen lately (within LOSS_WINDOW).
static LOSSES: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
const LOSSES_TO_SWITCH: usize = 3;
const LOSS_WINDOW: Duration = Duration::from_secs(600);

/// Notes a loss at `now`, forgets the old ones, and says how many are left.
fn count_loss(losses: &mut Vec<Instant>, now: Instant) -> usize {
    losses.retain(|t| now.duration_since(*t) < LOSS_WINDOW);
    losses.push(now);
    losses.len()
}

/// Did ddagrab lose the screen (rather than, say, a UAC prompt hanging it)?
fn lost_the_screen(log: &VecDeque<String>) -> bool {
    log.iter().any(|l| l.contains("887a0026") || l.contains("DDA ReleaseFrame failed"))
}

/// ddagrab lost the screen and has given up: no more video will come, so there's no use
/// waiting for the watchdog.
fn grabber_is_done(log: &VecDeque<String>) -> bool {
    lost_the_screen(log) && log.iter().any(|l| l.contains("Error during demuxing"))
}

/// Which grabber to use next, after a capture stopped or froze. `losses`: how many times
/// ddagrab lost the screen lately, this one included.
fn next_grabber(now: u8, wgc: bool, ran_for: Duration, losses: usize) -> u8 {
    match now {
        GRAB_WGC if wgc && ran_for < WGC_TRIAL => GRAB_WGC_FAILED,
        GRAB_DDA if !wgc && losses >= LOSSES_TO_SWITCH => GRAB_WGC,
        other => other,
    }
}

/// After a capture stopped or froze: switch grabbers if that's what it needs.
fn grabber_after_failure(wgc: bool, ran_for: Duration, log: &VecDeque<String>) {
    let now = GRABBER.load(Ordering::Relaxed);
    let losses = if !wgc && lost_the_screen(log) {
        count_loss(&mut LOSSES.lock().unwrap_or_else(|e| e.into_inner()), Instant::now())
    } else {
        0
    };
    let next = next_grabber(now, wgc, ran_for, losses);
    if next == now || GRABBER.compare_exchange(now, next, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    if next == GRAB_WGC {
        crate::diag::event("compatibility capture: Desktop Duplication keeps losing the screen (887a0026): Windows Graphics Capture for this session");
    } else {
        crate::log!("[rewind] Windows Graphics Capture failed {} s after starting: back to ddagrab", ran_for.as_secs());
    }
}

/// The ffmpeg source for the screen: ddagrab, or gfxcapture on this monitor's handle.
fn screen_source(s: &Settings, m: &monitors::Monitor, hmonitor: Option<u64>) -> String {
    let (ax, ay, aw, ah) = area_px(s, m);
    let cursor = if s.draw_cursor { 1 } else { 0 };
    match hmonitor {
        Some(h) => {
            let mut src = format!("gfxcapture=hmonitor={h}:max_framerate={}:capture_cursor={cursor}", s.fps);
            if s.capture_area.is_some() {
                let right = (m.width - ax - aw).max(0);
                let bottom = (m.height - ay - ah).max(0);
                src.push_str(&format!(":crop_left={}:crop_top={}:crop_right={right}:crop_bottom={bottom}", ax.max(0), ay.max(0)));
            }
            src
        }
        None => {
            let mut src = format!("ddagrab=output_idx={}:framerate={}:draw_mouse={cursor}", m.index, s.fps);
            if s.capture_area.is_some() {
                src.push_str(&format!(":offset_x={ax}:offset_y={ay}:video_size={aw}x{ah}"));
            }
            src
        }
    }
}

/// Don't judge a capture that has only just started.
const FREEZE_GRACE: Duration = Duration::from_secs(10);
/// Segments finish every 2 s; 3 missed in a row means the grabber is stuck.
const FREEZE_AFTER: Duration = Duration::from_secs(SEG_SECONDS as u64 * 3 + 1);

/// ffmpeg's last few lines, for the "capture froze" log line ("" none).
fn freeze_note(log: &VecDeque<String>) -> String {
    let last: Vec<&str> = log.iter().rev().map(|l| l.trim()).filter(|l| !l.is_empty()).take(3).collect();
    if last.is_empty() {
        return "; ffmpeg said nothing".into();
    }
    format!("; ffmpeg said: {}", last.into_iter().rev().collect::<Vec<_>>().join(" | "))
}

/// How long ago the running capture last finished a segment.
fn segment_age(r: &Running) -> Duration {
    match &r.ram {
        Some(ring) => ring.last_push.lock().unwrap_or_else(|e| e.into_inner()).elapsed(),
        None => fs::metadata(r.dir.join("list.txt"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .unwrap_or_else(|| r.started.elapsed()),
    }
}

fn segs_needed(buffer_seconds: u32) -> u32 {
    buffer_seconds.div_ceil(SEG_SECONDS) + 1
}

/// What the native engine reports back for the status panel.
struct NativeTick {
    running: bool,
    buffered: u32,
    ram_mb: u32,
    rec_secs: Option<u32>,
}

/// One supervisor step for the native engine.
#[allow(clippy::too_many_arguments)]
fn supervise_native(
    s: &Settings,
    window: Option<native::window::WindowId>,
    picked: Option<&monitors::Monitor>,
    sig: &str,
    want: bool,
    native: &Arc<Mutex<NativeState>>,
    status: &Arc<Mutex<Status>>,
    root: &Path,
    retry_at: &mut Instant,
) -> NativeTick {
    // 1. Is the running pipeline still healthy and still what's wanted?
    {
        let mut n = native.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(run) = n.run.as_ref() {
            let problem: Option<Option<String>> = if !want {
                Some(None)
            } else if run.sig != sig {
                crate::diag::event("restarting native capture: settings or displays/devices changed");
                Some(None)
            } else if window.is_some_and(|id| id.dimensions().is_none()) {
                Some(Some("Selected app window is unavailable. Restore it to resume capture.".into()))
            } else if let Some(e) = run.p.failed() {
                Some(Some(format!("Capture restarted: {e}")))
            } else if run.started.elapsed() > FREEZE_GRACE && run.p.frame_age() > Duration::from_secs(3) {
                Some(Some("Capture froze and was restarted automatically.".into()))
            } else {
                None
            };
            if let Some(err) = problem {
                let run = n.run.take();
                drop(n);
                drop(run); // stops the thread; an open recording part is closed
                if let Some(e) = err {
                    crate::diag::event(&format!("main capture: {e}"));
                    let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
                    st.last_error = Some(e);
                    st.restarts += 1;
                    *retry_at = Instant::now() + Duration::from_secs(1);
                }
            }
        }
    }

    // On the backup capture, and the game that needed it is over: start over the normal way.
    // Never while recording, streaming or saving a clip. The buffers stay (`runs`).
    #[cfg(windows)]
    if window.is_none() && want && let Some(m) = picked {
        let (running, recording) = {
            let n = native.lock().unwrap_or_else(|e| e.into_inner());
            (n.run.is_some(), n.rec.is_some())
        };
        let busy = recording || crate::stream::hub().wanted().is_some() || saves_in_progress() > 0;
        if running && native::comeback::step(&m.name, busy) {
            let mut n = native.lock().unwrap_or_else(|e| e.into_inner());
            let run = if n.rec.is_none() { n.run.take() } else { None };
            drop(n);
            drop(run);
        }
    }

    // 2. Start one if needed.
    let need_start = want && Instant::now() >= *retry_at && native.lock().unwrap_or_else(|e| e.into_inner()).run.is_none();
    if need_start && let Some(m) = picked {
        // The game's window, recorded only while the screen capture can't see the game:
        // the same size and name as the screen's, so the footage before it joins on.
        let auto = window.is_some() && native::window::selected().is_none();
        let (w, h) = match window {
            Some(id) if !auto => {
                let Some((width, height)) = id.dimensions() else {
                    status.lock().unwrap_or_else(|e| e.into_inner()).last_error = Some("Restore the selected app window or choose another source in Live.".into());
                    *retry_at = Instant::now() + Duration::from_secs(1);
                    return NativeTick { running: false, buffered: 0, ram_mb: 0, rec_secs: native.lock().unwrap_or_else(|e| e.into_inner()).rec.as_ref().map(|r| r.started.elapsed().as_secs() as u32) };
                };
                let (width, height) = output_size(&monitors::Monitor { width, height, ..m.clone() }, s.output_height);
                ((width & !1).max(2), (height & !1).max(2))
            }
            _ => capture_size(s, m),
        };
        // Native recording parts also use the format key as a filename.
        let source = window.filter(|_| !auto).map_or_else(|| "screen".to_owned(), |id| format!("window-{}-{}", id.pid, id.handle));
        let key = format!("{w}x{h}_{}_{}_{source}", s.encoder, s.fps);
        match native::pipeline::Pipeline::start_source(s, m, w as u32, h as u32, key.clone(), window) {
            Ok(p) => {
                let mut n = native.lock().unwrap_or_else(|e| e.into_inner());
                if native::window::source() != window {
                    return NativeTick { running: false, buffered: 0, ram_mb: 0, rec_secs: None };
                }
                n.failures = 0;
                if n.runs.last().is_some_and(|b| b.key != key) {
                    n.runs.clear(); // different format: older footage can't be joined
                }
                n.runs.push(p.buffers.clone());
                while n.runs.len() > 3 {
                    n.runs.remove(0);
                }
                let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
                st.monitor = Some(m.label());
                (st.width, st.height) = (w, h);
                st.audio = p.labels.clone();
                st.audio_error = p.audio_error.clone();
                drop(st);
                n.run = Some(NativeRun { p, window, auto, sig: sig.to_string(), started: Instant::now(), recording_part: None });
            }
            Err(e) => {
                let mut n = native.lock().unwrap_or_else(|e| e.into_inner());
                n.failures += 1;
                if n.failures >= NATIVE_MAX_FAILURES {
                    n.gave_up_at = Some(Instant::now());
                }
                if auto {
                    // Didn't start on the game's window: back to the screen, and no count against it.
                    n.failures -= 1;
                    native::window::set_auto(None);
                }
                let msg = if n.failures >= NATIVE_MAX_FAILURES && window.is_none() {
                    format!("Native capture couldn't start ({e}). Using compatibility capture instead.")
                } else {
                    format!("Native capture couldn't start: {e}")
                };
                crate::diag::event(&msg);
                status.lock().unwrap_or_else(|e| e.into_inner()).last_error = Some(msg);
                *retry_at = Instant::now() + Duration::from_secs(2);
            }
        }
    }

    // 3. Recording: a fresh pipeline joins a recording in progress as a new
    //    part; stop it automatically when the disk runs low.
    let mut n = native.lock().unwrap_or_else(|e| e.into_inner());
    let mut auto_stop: Option<String> = None;
    let NativeState { run, rec, .. } = &mut *n;
    if let Some(rec) = rec.as_mut() {
        if let Some(run) = run.as_mut()
            && run.recording_part.is_none()
            && run.p.begin_recording(&rec.tmp, rec.next_part).is_ok()
        {
            run.recording_part = Some(rec.next_part);
            rec.next_part += 1;
        }
        if rec.last_disk_check.elapsed() > Duration::from_secs(5) {
            rec.last_disk_check = Instant::now();
            if let Err(e) = check_space(&rec.tmp, MIN_FREE_FOR_RECORDING) {
                auto_stop = Some(format!("Recording stopped: {e}"));
            }
        }
    }
    if let Some(why) = auto_stop {
        let r = n.rec.take().unwrap();
        if let Some(run) = n.run.as_mut()
            && run.recording_part.take().is_some()
        {
            run.p.end_recording();
        }
        drop(n);
        native::pipeline::mux_recording_parts(&r.tmp);
        let result = finalize(&r.tmp, &r.out, root);
        let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(files) = result {
            st.finished_recordings.extend(files);
        }
        st.recording_error = Some(why);
        n = native.lock().unwrap_or_else(|e| e.into_inner());
    }

    // 4. Numbers for the status panel.
    let newest_key = n.runs.last().map(|b| b.key.clone());
    let mut frames = 0usize;
    let mut bytes = 0usize;
    let mut fps = s.fps.max(1);
    for b in n.runs.iter().rev() {
        let v = b.video.lock().unwrap_or_else(|e| e.into_inner());
        bytes += v.packets.iter().map(|p| p.data.len()).sum::<usize>();
        if Some(&b.key) == newest_key.as_ref() {
            frames += v.packets.len();
            fps = v.fps.max(1);
        }
        drop(v);
        bytes += b.audio.iter().map(|t| t.ring.lock().unwrap_or_else(|e| e.into_inner()).bytes()).sum::<usize>();
    }
    NativeTick {
        running: n.run.is_some(),
        buffered: ((frames as u32) / fps).min(s.buffer_seconds),
        ram_mb: (bytes / (1024 * 1024)) as u32,
        rec_secs: n.rec.as_ref().map(|r| r.started.elapsed().as_secs() as u32),
    }
}

fn supervise(
    settings: Arc<Mutex<Settings>>,
    status: Arc<Mutex<Status>>,
    gens: Arc<Mutex<Vec<Gen>>>,
    rec: Arc<Mutex<Option<Recording>>>,
    native: Arc<Mutex<NativeState>>,
    root: PathBuf,
    rx: Receiver<Cmd>,
) {
    let mut cur: Option<Running> = None;
    let mut gen_no = 0u32;
    let mut retry_at = Instant::now();

    loop {
        let mut s = settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // "auto", or a choice this GPU can't encode, becomes what it can (AV1 needs an RTX 40,
        // a Radeon RX 7000 or an Intel Arc).
        s.encoder = crate::encoders::effective(&s.encoder).to_string();
        s.split_apps = s.extra(s.split_apps);
        // Back on compatibility capture for a while: try native again (never mid-recording).
        {
            let mut n = native.lock().unwrap_or_else(|e| e.into_inner());
            if n.failures >= NATIVE_MAX_FAILURES && n.gave_up_at.is_some_and(|t| t.elapsed() >= NATIVE_RETRY) && rec.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                crate::log!("[rewind] trying native capture again");
                n.failures = NATIVE_MAX_FAILURES - 1; // one try; a failure waits another NATIVE_RETRY
                n.gave_up_at = None;
            }
        }
        // The native engine is NVENC's: AMD, Intel and other GPUs record with the FFmpeg engine.
        native::window::end_auto_if_left();
        let window = native::window::source();
        let use_native = s.capture_engine == "native" && crate::encoders::is_nvenc()
            && (window.is_some() || native.lock().unwrap_or_else(|e| e.into_inner()).failures < NATIVE_MAX_FAILURES);
        let recording = rec.lock().unwrap_or_else(|e| e.into_inner()).is_some() || native.lock().unwrap_or_else(|e| e.into_inner()).rec.is_some();
        // A recording or a live stream keeps capture running even if the replay buffer is paused.
        let want = s.buffer_enabled || recording || crate::stream::hub().wanted().is_some();
        let mons = monitors::list();
        let picked = monitors::pick(&s.monitor_mode, &s.fixed_monitor, &s.fixed_monitor_id, &mons);
        let devices = if s.desktop_audio || s.mic_enabled { audio::default_devices() } else { (None, None) };
        // Anything in here changing means "restart capture" (incl. a new default headset).
        let sig = format!(
            "{}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}",
            s.buffer_in_ram,
            mons,
            picked.as_ref().map(|m| m.index),
            s.encoder,
            s.quality,
            s.fps,
            s.draw_cursor,
            s.buffer_seconds * 10_000 + s.output_height,
            s.desktop_audio,
            s.discord_track,
            s.mic_enabled,
            s.mic_mono,
            s.mic_device,
            devices,
            s.capture_area,
            s.split_apps,
        );
        // Compatibility capture draws the camera with FFmpeg at a fixed place: a new
        // place or size (or the camera opening, which gives its shape) starts it afresh.
        // The native engine follows such changes live.
        let sig = format!("{sig}|{window:?}");
        // Its mic is cleaned as it's recorded too (the native engine does it as a clip is saved).
        let sig = if use_native { sig } else { format!("{sig}|{:?}|{}", compat_camera(&s), s.mic_clean) };

        // Native engine (default): run it and skip the FFmpeg engine entirely.
        let native_tick = if use_native || window.is_some() {
            if let Some(r) = cur.take() {
                stop(r);
            }
            Some(supervise_native(&s, window, picked.as_ref(), &sig, want && use_native, &native, &status, &root, &mut retry_at))
        } else {
            let mut n = native.lock().unwrap_or_else(|e| e.into_inner());
            if n.run.is_some() || !n.runs.is_empty() {
                n.run = None;
                n.runs.clear();
            }
            None
        };

        if !use_native && window.is_none() && let Some(r) = cur.as_mut() {
            match r.child.try_wait() {
                Ok(Some(code)) => {
                    let log = r.log.lock().unwrap_or_else(|e| e.into_inner());
                    grabber_after_failure(r.wgc, r.started.elapsed(), &log);
                    let tail: Vec<String> = log.iter().rev().take(3).rev().cloned().collect();
                    let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
                    st.last_error = Some(if ffmpeg::note_blocked(&code) { ffmpeg::BLOCKED.into() } else { format!("ffmpeg stopped ({code}). {}", tail.join(" ")) });
                    crate::diag::event(&format!("capture stopped: {}", st.last_error.as_deref().unwrap_or_default()));
                    st.restarts += 1;
                    drop(st);
                    drop(log);
                    cur = None;
                    retry_at = Instant::now() + Duration::from_secs(2);
                }
                Ok(None) if !want || r.sig != sig => {
                    crate::log!("[rewind] restarting capture: settings or displays/devices changed");
                    stop(cur.take().unwrap())
                }
                // The screen was lost (a game took it): start again at once.
                Ok(None) if !r.wgc && grabber_is_done(&r.log.lock().unwrap_or_else(|e| e.into_inner())) => {
                    {
                        let log = r.log.lock().unwrap_or_else(|e| e.into_inner());
                        crate::diag::event(&format!("capture lost the screen, restarting{}", freeze_note(&log)));
                        grabber_after_failure(r.wgc, r.started.elapsed(), &log);
                    }
                    let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
                    st.last_error = Some("Windows took the screen from the capture for a moment, and it was restarted automatically.".into());
                    st.restarts += 1;
                    drop(st);
                    stop(cur.take().unwrap());
                    retry_at = Instant::now() + Duration::from_secs(1);
                }
                // Watchdog: ffmpeg is alive but no new video is coming out
                // (e.g. a UAC prompt / lock screen hung the screen grabber).
                // Restart it rather than keep re-saving old footage.
                Ok(None) if r.started.elapsed() > FREEZE_GRACE && segment_age(r) > FREEZE_AFTER => {
                    let age = segment_age(r).as_secs();
                    // What ffmpeg said last, so a log shows why (a friend's AMD PC froze
                    // every few seconds and the log couldn't say).
                    let said = freeze_note(&r.log.lock().unwrap_or_else(|e| e.into_inner()));
                    crate::diag::event(&format!("capture froze (no new video for {age} s), restarting{said}"));
                    grabber_after_failure(r.wgc, r.started.elapsed(), &r.log.lock().unwrap_or_else(|e| e.into_inner()));
                    let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
                    st.last_error = Some(format!("Capture froze for {age} s and was restarted automatically."));
                    st.restarts += 1;
                    st.freezes += 1;
                    drop(st);
                    stop(cur.take().unwrap());
                    retry_at = Instant::now() + Duration::from_secs(1);
                }
                _ => {}
            }
        }

        if !use_native && window.is_none() && cur.is_none() && want && Instant::now() >= retry_at {
            match picked {
                Some(_) if ffmpeg::blocked() => {
                    status.lock().unwrap_or_else(|e| e.into_inner()).last_error = Some(ffmpeg::BLOCKED.into());
                    retry_at = Instant::now() + Duration::from_secs(5);
                }
                Some(m) => {
                    gen_no += 1;
                    let mut generation = Gen {
                        dir: root.join(format!("gen_{gen_no:04}")),
                        width: capture_size(&s, &m).0,
                        height: capture_size(&s, &m).1,
                        encoder: s.encoder.clone(),
                        fps: s.fps,
                        ram: None,
                    };
                    match spawn(&s, &m, &generation) {
                        Ok(sp) => {
                            generation.ram = sp.ram.clone();
                            let mut g = gens.lock().unwrap_or_else(|e| e.into_inner());
                            g.push(generation);
                            while g.len() > 4 {
                                let old = g.remove(0);
                                let _ = fs::remove_dir_all(&old.dir);
                            }
                            drop(g);
                            let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
                            st.monitor = Some(m.label());
                            (st.width, st.height) = capture_size(&s, &m);
                            st.audio = sp.labels;
                            st.audio_error = sp.audio_error;
                            cur = Some(Running {
                                child: sp.child,
                                sig: sig.clone(),
                                log: sp.log,
                                started: Instant::now(),
                                dir: gens.lock().unwrap_or_else(|e| e.into_inner()).last().map(|g| g.dir.clone()).unwrap_or_default(),
                                _audio: sp.audio,
                                ram: sp.ram,
                                wgc: sp.wgc,
                            });
                        }
                        Err(e) => {
                            status.lock().unwrap_or_else(|e| e.into_inner()).last_error = Some(e);
                            retry_at = Instant::now() + Duration::from_secs(3);
                        }
                    }
                }
                None => status.lock().unwrap_or_else(|e| e.into_inner()).last_error = Some("No monitor found.".into()),
            }
        }

        // Recording: pull finished segments out of the ring; stop on low disk.
        let mut rec_secs = 0;
        let mut auto_stopped: Option<(Recording, String)> = None;
        {
            let mut guard = rec.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(r) = guard.as_mut() {
                copy_new_segments(r, &gens.lock().unwrap_or_else(|e| e.into_inner()));
                rec_secs = r.started.elapsed().as_secs() as u32;
                if r.last_disk_check.elapsed() > Duration::from_secs(5) {
                    r.last_disk_check = Instant::now();
                    if let Err(e) = check_space(&r.tmp, MIN_FREE_FOR_RECORDING) {
                        auto_stopped = Some((guard.take().unwrap(), format!("Recording stopped: {e}")));
                    }
                }
            }
        }
        if let Some((r, why)) = auto_stopped {
            let result = finalize(&r.tmp, &r.out, &root);
            let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(files) = result {
                st.finished_recordings.extend(files);
            }
            st.recording_error = Some(why);
        }

        {
            let g = gens.lock().unwrap_or_else(|e| e.into_inner());
            trim_ram(&g, segs_needed(s.buffer_seconds) as usize + 1);
            let buffered = if cur.is_some() {
                let n = collect_segments(&g, usize::MAX).len() as u32;
                (n * SEG_SECONDS).min(s.buffer_seconds)
            } else {
                0
            };
            let ram_bytes: usize = g.iter().filter_map(|x| x.ram.as_ref()).map(|r| r.bytes()).sum();
            drop(g);
            let game = games::foreground_game();
            let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
            st.enabled = s.buffer_enabled;
            st.encoder = s.encoder.clone();
            st.fps = s.fps;
            st.buffer_seconds = s.buffer_seconds;
            st.game = game;
            match &native_tick {
                Some(t) => {
                    st.running = t.running;
                    st.buffered_seconds = t.buffered;
                    st.recording = t.rec_secs.is_some();
                    st.recording_seconds = t.rec_secs.unwrap_or(0);
                    st.in_ram = true;
                    st.buffer_mb = t.ram_mb;
                    st.engine = "native".into();
                }
                None => {
                    st.running = cur.is_some();
                    st.buffered_seconds = buffered;
                    st.recording = rec.lock().unwrap_or_else(|e| e.into_inner()).is_some();
                    st.recording_seconds = rec_secs;
                    st.in_ram = s.buffer_in_ram;
                    st.buffer_mb = (ram_bytes / (1024 * 1024)) as u32;
                    st.engine = "ffmpeg".into();
                }
            }
            if !st.running {
                st.monitor = None;
                st.audio.clear();
            }
        }

        match rx.recv_timeout(Duration::from_millis(1000)) {
            Ok(Cmd::Restart) => {
                // Only a real restart if something is running and nothing is recording.
                if !rec.lock().unwrap_or_else(|e| e.into_inner()).is_some()
                    && let Some(r) = cur.take()
                {
                    stop(r);
                }
                retry_at = Instant::now();
            }
            Ok(Cmd::Shutdown(done)) => {
                if let Some(r) = cur.take() {
                    stop(r);
                }
                native.lock().unwrap_or_else(|e| e.into_inner()).run = None;
                let _ = fs::remove_dir_all(&root);
                let _ = done.send(());
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(r) = cur.take() {
                    stop(r);
                }
                return;
            }
        }
    }
}

/// The camera's box in Compatibility capture: on, its shape known, where it goes.
fn compat_camera(s: &Settings) -> Option<(u64, u64, u64, u64, u64)> {
    if !s.camera_enabled {
        return None;
    }
    let a = crate::camera::aspect()?;
    let k = |v: f64| (v * 1000.0).round() as u64;
    Some((k(s.camera_x), k(s.camera_y), k(s.camera_size), k(a), s.camera_fill as u64))
}

/// The camera for FFmpeg: its box, BGRA with transparency, 30 times a second over a
/// local socket (the newest picture again when there's no new one, so FFmpeg never
/// waits). Returns the port and where the box goes on the `w` × `h` clip.
fn camera_feed(s: &Settings, w: i32, h: i32) -> Option<(u16, u32, u32, u32, u32)> {
    if !s.camera_enabled {
        return None;
    }
    // Ask for the camera, and give it a moment to open (its shape sets the box's).
    crate::camera::want(0, 0);
    let t = Instant::now();
    let aspect = loop {
        if let Some(a) = crate::camera::aspect() {
            break a;
        }
        if t.elapsed() > Duration::from_secs(3) {
            return None; // starts without it; the camera opening restarts capture with it
        }
        crate::camera::want(0, 0);
        thread::sleep(Duration::from_millis(50));
    };
    let l = crate::camera::layout()?;
    let (w, h) = (w as u32, h as u32);
    let bw = (((l.size * w as f64).round() as u32).max(16) & !1).min(w);
    let bh = (((bw as f64 / aspect).round() as u32).max(16) & !1).min(h);
    let bx = ((l.x * w as f64).round() as u32).min(w - bw);
    let by = ((l.y * h as f64).round() as u32).min(h - bh);
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let _ = listener.set_nonblocking(true);
    thread::Builder::new()
        .name("hindsight-camera-feed".into())
        .spawn(move || {
            // FFmpeg connects as it starts; give up if it never does.
            let t = Instant::now();
            let mut sock = loop {
                match listener.accept() {
                    Ok((c, _)) => break c,
                    Err(_) if t.elapsed() < Duration::from_secs(15) => thread::sleep(Duration::from_millis(20)),
                    Err(_) => return,
                }
            };
            let _ = sock.set_nonblocking(false);
            let _ = sock.set_nodelay(true);
            let mut last = vec![0u8; (bw * bh * 4) as usize]; // see-through until the first picture
            let start = Instant::now();
            for n in 0u64.. {
                let due = start + Duration::from_secs_f64(n as f64 / 30.0);
                let now = Instant::now();
                if due > now {
                    thread::sleep(due - now);
                }
                if let Some(b) = crate::camera::want(bw, bh) {
                    last.clone_from(&b.bgra);
                }
                if sock.write_all(&last).is_err() {
                    return; // FFmpeg stopped
                }
            }
        })
        .ok()?;
    Some((port, bx, by, bw, bh))
}

fn spawn(s: &Settings, m: &monitors::Monitor, generation: &Gen) -> Result<Spawned, String> {
    // RAM mode: ffmpeg sends each finished segment to us over localhost,
    // so the replay buffer never touches the disk.
    let ram = if s.buffer_in_ram {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let ring = Arc::new(RamRing {
            segs: Mutex::new(VecDeque::new()),
            cap: Mutex::new(segs_needed(s.buffer_seconds) as usize + 1),
            stop: AtomicBool::new(false),
            last_push: Mutex::new(Instant::now()),
        });
        let r = ring.clone();
        thread::spawn(move || serve_ram(listener, r));
        Some((ring, port))
    } else {
        fs::create_dir_all(&generation.dir).map_err(|e| e.to_string())?;
        None
    };

    // Audio first, so its sockets are listening when ffmpeg connects.
    let mut caps: Vec<(audio::Capture, &str, &str, String)> = Vec::new();
    let mut audio_errors = Vec::new();
    let desktop = if s.desktop_audio && s.discord_track { audio::Source::DesktopNoDiscord } else { audio::Source::Desktop };
    if s.desktop_audio {
        match audio::start(desktop, AUDIO_DELAY_SECS) {
            Ok(c) => {
                let label = format!("Desktop: {}", c.device);
                caps.push((c, "Desktop audio", "192k", label));
            }
            Err(e) => audio_errors.push(format!("Desktop audio: {e}")),
        }
    }
    if s.mic_enabled {
        match audio::start(audio::Source::Mic { device: s.mic_device.clone(), mono: s.mic_mono }, AUDIO_DELAY_SECS) {
            Ok(c) => {
                let label = format!("Mic{}: {}", if c.channels == 1 { " (mono)" } else { "" }, c.device);
                caps.push((c, "Microphone", "96k", label));
            }
            Err(e) => audio_errors.push(format!("Mic: {e}")),
        }
    }
    if s.desktop_audio && s.discord_track {
        match audio::start(audio::Source::Discord, AUDIO_DELAY_SECS) {
            Ok(c) => caps.push((c, "Discord audio", "160k", "Discord (own track)".to_string())),
            Err(e) => audio_errors.push(format!("Discord: {e}")),
        }
    }

    let per = segs_needed(s.buffer_seconds);
    let nvenc = crate::encoders::is_nvenc();
    let hmonitor = if GRABBER.load(Ordering::Relaxed) == GRAB_WGC {
        crate::native::gpu::find_output(&m.name).map(|(_, h, _)| h.0 as usize as u64)
    } else {
        None
    };
    if hmonitor.is_some() {
        crate::log!("[rewind] capture: Windows Graphics Capture on {}", m.name);
        #[cfg(test)]
        WGC_RUNS.fetch_add(1, Ordering::Relaxed);
    }
    let mut src = screen_source(s, m, hmonitor);
    let (_, _, aw, ah) = area_px(s, m);
    let (w, h) = capture_size(s, m);
    // The camera is laid over on the CPU, so with it the frames come off the GPU too.
    let camera = camera_feed(s, w, h);
    let to_cpu_format = if camera.is_some() { "bgra" } else { "nv12" };
    if (w, h) != (aw, ah) {
        // Native size stays 100% on the GPU. Other sizes are scaled on the CPU
        // (about 1-5% of a modern CPU): this FFmpeg's GPU scalers can't take
        // desktop-capture frames.
        src.push_str(&format!(",hwdownload,format=bgra,scale={w}:{h}:flags=bicubic,format={to_cpu_format}"));
    } else if !nvenc || camera.is_some() {
        // AMD, Intel and Windows' encoders take ordinary frames: copy them off the GPU
        // and convert to NV12 (the format they all take) on the CPU.
        src.push_str(&format!(",hwdownload,format=bgra,format={to_cpu_format}"));
    }
    let gop = (s.fps * SEG_SECONDS).to_string();
    let cq = s.quality.to_string();
    let seg = SEG_SECONDS.to_string();
    let wrap = (per + 4).to_string();
    let list_size = (per + 2).to_string();

    let mut cmd = ffmpeg::cmd("ffmpeg");
    if ram.is_none() {
        cmd.current_dir(&generation.dir);
    }
    cmd.args(["-hide_banner", "-loglevel", "warning", "-f", "lavfi", "-i", &src]);
    for (c, _, _, _) in &caps {
        // Raw PCM with a known format: skip ffmpeg's multi-second stream probing.
        cmd.args(["-probesize", "32", "-analyzeduration", "0"])
            .args(["-fflags", "nobuffer", "-f", "f32le"])
            .args(["-ar", &c.rate.to_string(), "-ac", &c.channels.to_string()])
            .args(["-i", &c.url]);
    }
    match camera {
        Some((port, bx, by, bw, bh)) => {
            let ci = caps.len() + 1;
            cmd.args(["-probesize", "32", "-analyzeduration", "0", "-fflags", "nobuffer"])
                .args(["-f", "rawvideo", "-pix_fmt", "bgra", "-video_size", &format!("{bw}x{bh}"), "-framerate", "30"])
                .args(["-i", &format!("tcp://127.0.0.1:{port}")]);
            // Both start at 0, so the camera's frames line up with the screen's as they arrive.
            cmd.args([
                "-filter_complex",
                &format!(
                    "[0:v]setpts=PTS-STARTPTS[s];[{ci}:v]setpts=PTS-STARTPTS[c];[s][c]overlay=x={bx}:y={by}:format=auto:eof_action=repeat:repeatlast=1,format=nv12[v]"
                ),
                "-map",
                "[v]",
            ]);
        }
        None => {
            cmd.args(["-map", "0:v"]);
        }
    }
    for (i, (_, title, bitrate, _)) in caps.iter().enumerate() {
        cmd.args(["-map", &format!("{}:a", i + 1)])
            .arg(format!("-b:a:{i}"))
            .arg(bitrate)
            .arg(format!("-metadata:s:a:{i}"))
            .arg(format!("title={title}"));
        if *title == "Microphone" && s.mic_clean != "off" {
            cmd.arg(format!("-filter:a:{i}")).arg(crate::audio_edit::clean_filter(s.mic_clean == "most"));
        }
    }
    if !caps.is_empty() {
        cmd.args(["-c:a", "aac", "-ar", "48000"]).args(crate::ffmpeg::AAC_SAFE);
    }
    cmd.args(crate::encoders::args(
        &s.encoder,
        crate::encoders::Rate::Quality(s.quality),
        crate::encoders::Speed::Live,
        &["-preset", "p4", "-tune", "hq", "-rc", "vbr", "-cq", &cq, "-b:v", "0"],
    ))
    .args(["-g", &gop]);
    if !nvenc {
        // Every segment must start on a keyframe; NVENC keeps to -g exactly, the others are told.
        cmd.args(["-force_key_frames", &format!("expr:gte(t,n_forced*{SEG_SECONDS})")]);
    }
    cmd
        .args(["-f", "segment", "-segment_time", &seg, "-segment_format", "matroska"])
        .args(["-reset_timestamps", "1"]);
    match &ram {
        Some((_, port)) => {
            cmd.arg(format!("tcp://127.0.0.1:{port}/seg_%05d.mkv"));
        }
        None => {
            cmd.args(["-segment_wrap", &wrap, "-segment_list", "list.txt"])
                .args(["-segment_list_size", &list_size, "-segment_list_type", "flat", "seg_%03d.mkv"]);
        }
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Could not start ffmpeg: {e}"))?;
    ffmpeg::adopt(&child);

    let log = Arc::new(Mutex::new(VecDeque::new()));
    if let Some(err) = child.stderr.take() {
        let log = log.clone();
        thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let mut q = log.lock().unwrap_or_else(|e| e.into_inner());
                q.push_back(line);
                if q.len() > 30 {
                    q.pop_front();
                }
            }
        });
    }
    let labels = caps.iter().map(|(_, _, _, l)| l.clone()).collect();
    Ok(Spawned {
        wgc: hmonitor.is_some(),
        child,
        log,
        audio: caps.into_iter().map(|(c, _, _, _)| c).collect(),
        labels,
        audio_error: if audio_errors.is_empty() { None } else { Some(audio_errors.join(" · ")) },
        ram: ram.map(|(r, _)| r),
    })
}

/// Ask ffmpeg to finish its current segment ("q"), then force it if needed.
fn stop(mut r: Running) {
    if let Some(mut stdin) = r.child.stdin.take() {
        let _ = stdin.write_all(b"q");
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = r.child.try_wait() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = r.child.kill();
    let _ = r.child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_gen(dir: &Path, w: i32) -> Gen {
        Gen { dir: dir.to_path_buf(), width: w, height: 1080, encoder: "av1".into(), fps: 60, ram: None }
    }

    fn file_name(s: &Seg) -> String {
        match s {
            Seg::File(p) => p.file_name().unwrap().to_string_lossy().into_owned(),
            Seg::Ram(_) => "<ram>".into(),
        }
    }

    #[test]
    fn the_games_own_window_can_be_clipped() {
        let id = native::window::WindowId { handle: 1, pid: 1 };
        assert!(!left_window(Some(id), true), "Record only the game");
        assert!(left_window(Some(id), false), "a window chosen in Live, then left");
        assert!(!left_window(None, false), "the screen");
    }

    #[test]
    fn watchdog_sees_a_frozen_capture() {
        // A "capture" that started 20 s ago and whose last segment is 9 s old.
        let ring = Arc::new(RamRing {
            segs: Mutex::new(VecDeque::new()),
            cap: Mutex::new(10),
            stop: AtomicBool::new(false),
            last_push: Mutex::new(Instant::now() - Duration::from_secs(9)),
        });
        // Any program that exits at once.
        let child = if cfg!(windows) { std::process::Command::new("cmd").args(["/c", "exit"]).spawn() } else { std::process::Command::new("true").spawn() }.unwrap();
        let r = Running {
            child,
            sig: String::new(),
            log: Arc::new(Mutex::new(VecDeque::new())),
            started: Instant::now() - Duration::from_secs(20),
            dir: PathBuf::new(),
            _audio: Vec::new(),
            ram: Some(ring.clone()),
            wgc: false,
        };
        assert!(r.started.elapsed() > FREEZE_GRACE && segment_age(&r) > FREEZE_AFTER, "frozen capture must trip the watchdog");
        // A healthy one (segment just arrived) must not.
        ring.push(1, vec![0]);
        assert!(segment_age(&r) < FREEZE_AFTER);
    }

    #[test]
    fn a_freeze_logs_what_ffmpeg_said_last() {
        let mut log = VecDeque::new();
        assert_eq!(freeze_note(&log), "; ffmpeg said nothing");
        for l in ["old", "", "  [Parsed_ddagrab_0] Failed to capture frame: -5  ", "Duplication lost", "AMF error"] {
            log.push_back(l.to_string());
        }
        assert_eq!(freeze_note(&log), "; ffmpeg said: [Parsed_ddagrab_0] Failed to capture frame: -5 | Duplication lost | AMF error");
    }

    #[test]
    fn output_size_keeps_aspect_and_even_numbers() {
        let mon = |w, h| monitors::Monitor { index: 0, name: "d".into(), id: String::new(), friendly: String::new(), x: 0, y: 0, width: w, height: h, primary: true };
        assert_eq!(output_size(&mon(1920, 1080), 0), (1920, 1080));
        assert_eq!(output_size(&mon(1920, 1080), 1080), (1920, 1080));
        assert_eq!(output_size(&mon(1920, 1080), 720), (1280, 720));
        assert_eq!(output_size(&mon(1920, 1080), 2160), (3840, 2160));
        assert_eq!(output_size(&mon(3840, 2160), 1440), (2560, 1440));
        assert_eq!(output_size(&mon(3440, 1440), 1080), (2580, 1080)); // ultrawide
        assert_eq!(output_size(&mon(1366, 768), 720), (1280, 720));
        // A recording area: its own size, never scaled up.
        let area = crate::settings::Area { x: 0.25, y: 0.0, w: 0.5, h: 1.0 };
        let s = Settings { capture_area: Some(area), ..Default::default() };
        assert_eq!(area_px(&s, &mon(1920, 1080)), (480, 0, 960, 1080));
        assert_eq!(capture_size(&s, &mon(1920, 1080)), (960, 1080));
        assert_eq!(capture_size(&Settings { output_height: 720, ..s.clone() }, &mon(1920, 1080)), (640, 720));
        assert_eq!(capture_size(&Settings { output_height: 1440, ..s }, &mon(1920, 1080)), (960, 1080));
    }

    #[test]
    fn ram_ring_caps_and_trims_across_generations() {
        let ring = |n: usize| {
            Arc::new(RamRing {
                segs: Mutex::new(VecDeque::new()),
                cap: Mutex::new(n),
                stop: AtomicBool::new(false),
                last_push: Mutex::new(Instant::now()),
            })
        };
        let (a, b) = (ring(10), ring(10));
        for i in 0..15 {
            a.push(i, vec![0u8; 100]);
        }
        assert_eq!(a.segs.lock().unwrap_or_else(|e| e.into_inner()).len(), 10, "ring keeps only its cap");
        for i in 0..6 {
            b.push(i, vec![0u8; 100]);
        }
        let mut g1 = mk_gen(Path::new("g1"), 1920);
        g1.ram = Some(a.clone());
        let mut g2 = mk_gen(Path::new("g2"), 1920);
        g2.ram = Some(b.clone());
        trim_ram(&[g1.clone(), g2.clone()], 8);
        assert_eq!(b.segs.lock().unwrap_or_else(|e| e.into_inner()).len(), 6, "newest generation kept whole");
        assert_eq!(a.segs.lock().unwrap_or_else(|e| e.into_inner()).len(), 2, "older one trimmed to fit");
        assert_eq!(collect_segments(&[g1.clone(), g2.clone()], usize::MAX).len(), 8);
        // A different-format generation in front frees the old ones.
        let mut g3 = mk_gen(Path::new("g3"), 2560);
        g3.ram = Some(ring(10));
        trim_ram(&[g1, g2, g3], 8);
        assert_eq!(a.segs.lock().unwrap_or_else(|e| e.into_inner()).len() + b.segs.lock().unwrap_or_else(|e| e.into_inner()).len(), 0);
    }

    #[test]
    fn collect_takes_newest_and_stops_at_format_change() {
        let base = std::env::temp_dir().join(format!("rewind-test-collect-{}", std::process::id()));
        let (a, b, c) = (base.join("a"), base.join("b"), base.join("c"));
        for (d, names) in [(&a, "x1\nx2\n"), (&b, "y1\ny2\ny3\n"), (&c, "z1\n")] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join("list.txt"), names).unwrap();
        }
        // a is 1440 wide (different format), b and c are 1920.
        let gens = vec![mk_gen(&a, 1440), mk_gen(&b, 1920), mk_gen(&c, 1920)];
        let all = collect_segments(&gens, usize::MAX);
        let names: Vec<String> = all.iter().map(file_name).collect();
        assert_eq!(names, ["y1", "y2", "y3", "z1"]);
        let two = collect_segments(&gens, 2);
        assert_eq!(two.len(), 2);
        assert_eq!(file_name(&two[1]), "z1");
        let _ = fs::remove_dir_all(&base);
    }

    /// Real capture on this PC: buffer → clip, recording, crash recovery.
    /// Run with: cargo test live_ -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_native() {
        live_run("native", true);
    }

    /// Record only the game: a clip and a recording while an app's window stands in for the screen.
    #[test]
    #[ignore]
    fn live_native_game_window() {
        let id = native::window::list().into_iter().find(|w| w.id.dimensions().is_some_and(|(w, h)| w > 600 && h > 400)).expect("an app window open").id;
        native::window::set_game_only(true);
        native::window::set_auto(Some(id));
        live_run("native", true);
        assert_eq!(native::window::auto(), Some(id), "the window was recorded all along");
        native::window::set_auto(None);
        native::window::set_game_only(false);
    }

    #[test]
    #[ignore]
    fn live_ffmpeg_ram_buffer() {
        live_run("ffmpeg", true);
    }

    #[test]
    #[ignore]
    fn live_ffmpeg_disk_buffer() {
        live_run("ffmpeg", false);
    }

    /// Compatibility capture after the switch: Windows Graphics Capture, end to end.
    #[test]
    #[ignore]
    fn live_ffmpeg_windows_graphics_capture() {
        GRABBER.store(GRAB_WGC, Ordering::Relaxed);
        let before = WGC_RUNS.load(Ordering::Relaxed);
        let ran = std::panic::catch_unwind(|| live_run("ffmpeg", true));
        let state = GRABBER.swap(GRAB_DDA, Ordering::Relaxed);
        ran.unwrap();
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        assert!(WGC_RUNS.load(Ordering::Relaxed) > before, "never captured with gfxcapture");
        assert_eq!(state, GRAB_WGC, "gfxcapture was given up on");
    }

    #[test]
    fn ddagrab_is_unchanged_and_gfxcapture_crops_the_area() {
        let m = monitors::Monitor { index: 1, name: String::new(), id: String::new(), friendly: String::new(), x: 0, y: 0, width: 2560, height: 1440, primary: true };
        let s = Settings { fps: 60, draw_cursor: true, ..Default::default() };
        assert_eq!(screen_source(&s, &m, None), "ddagrab=output_idx=1:framerate=60:draw_mouse=1");
        assert_eq!(screen_source(&s, &m, Some(42)), "gfxcapture=hmonitor=42:max_framerate=60:capture_cursor=1");
        let s = Settings { capture_area: Some(crate::settings::Area { x: 0.25, y: 0.25, w: 0.5, h: 0.5 }), draw_cursor: false, ..s };
        let (ax, ay, aw, ah) = area_px(&s, &m);
        assert_eq!(screen_source(&s, &m, None), format!("ddagrab=output_idx=1:framerate=60:draw_mouse=0:offset_x={ax}:offset_y={ay}:video_size={aw}x{ah}"));
        let wgc = screen_source(&s, &m, Some(42));
        assert!(wgc.ends_with(&format!(":crop_left={ax}:crop_top={ay}:crop_right={}:crop_bottom={}", 2560 - ax - aw, 1440 - ay - ah)), "{wgc}");
    }

    #[test]
    fn only_a_screen_lost_again_and_again_switches_to_windows_graphics_capture() {
        let log = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<VecDeque<String>>();
        let lost = log(&["[Parsed_ddagrab_0 @ 0001] AcquireNextFrame failed: 887a0026", "EOF timestamp not reliable"]);
        let release = log(&["[Parsed_ddagrab_0 @ 0001] DDA ReleaseFrame failed!"]);
        let uac = log(&["something else"]);
        let long = Duration::from_secs(600);
        let short = Duration::from_secs(5);
        assert!(lost_the_screen(&lost) && lost_the_screen(&release) && !lost_the_screen(&uac));
        // Restarted at once only when ddagrab has really stopped.
        assert!(!grabber_is_done(&lost) && !grabber_is_done(&uac));
        assert!(grabber_is_done(&log(&["[Parsed_ddagrab_0 @ 0001] AcquireNextFrame failed: 887a0026", "[in#0/lavfi @ 0002] Error during demuxing: Generic error in an external library"])));
        assert!(!grabber_is_done(&log(&["Error during demuxing: Generic error"])));
        // One loss (a game opening) keeps ddagrab, which never has a yellow border.
        assert_eq!(next_grabber(GRAB_DDA, false, long, 0), GRAB_DDA, "a freeze for another reason keeps ddagrab");
        assert_eq!(next_grabber(GRAB_DDA, false, long, 1), GRAB_DDA);
        assert_eq!(next_grabber(GRAB_DDA, false, long, LOSSES_TO_SWITCH), GRAB_WGC);
        let (mut seen, t) = (Vec::new(), Instant::now());
        assert_eq!([0, 30, 60].map(|s| count_loss(&mut seen, t + Duration::from_secs(s))), [1, 2, 3]);
        assert_eq!(count_loss(&mut seen, t + LOSS_WINDOW + Duration::from_secs(45)), 2, "old losses are forgotten");
        // gfxcapture failing straight away: back to ddagrab, and never again.
        assert_eq!(next_grabber(GRAB_WGC, true, short, 0), GRAB_WGC_FAILED);
        assert_eq!(next_grabber(GRAB_WGC_FAILED, false, long, LOSSES_TO_SWITCH), GRAB_WGC_FAILED);
        // gfxcapture failing after running a while: keep it, just restart.
        assert_eq!(next_grabber(GRAB_WGC, true, long, 0), GRAB_WGC);
        // A ddagrab run that was already going when the switch happened changes nothing.
        assert_eq!(next_grabber(GRAB_WGC, false, short, LOSSES_TO_SWITCH), GRAB_WGC);
    }

    #[test]
    fn a_recording_becomes_an_mp4_or_stays_an_mkv() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let base = std::env::temp_dir().join(format!("rewind-rec-mp4-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let record = |name: &str, codec: &str| {
            let rec = base.join(name);
            fs::create_dir_all(&rec).unwrap();
            for i in 0..2 {
                let args = ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x240:r=30:d=2", "-f", "lavfi", "-i", "sine=d=2", "-map", "0", "-map", "1", "-map", "1", "-metadata:s:a:0", "title=Desktop", "-metadata:s:a:1", "title=Microphone", "-c:a", "aac", "-c:v", codec];
                let mut args = ffmpeg::args(&args);
                args.push(rec.join(format!("{i:06}_a.mkv")).into());
                ffmpeg::run("ffmpeg", &args).unwrap();
            }
            let files = finalize(&rec, &base.join(format!("{name}.mp4")), &base.join("scratch")).unwrap();
            assert!(!rec.exists() && files.len() == 1);
            files[0].clone()
        };
        let mp4 = record("good", "mpeg4");
        let p = crate::library::probe(&mp4).unwrap();
        assert!(mp4.ends_with("good.mp4") && (3.8..4.3).contains(&p.duration), "{mp4} {}", p.duration);
        assert_eq!(crate::library::track_titles(&mp4), ["Desktop", "Microphone"]);
        // Video an MP4 can't hold: nothing is lost.
        let mkv = record("odd", "huffyuv");
        assert!(mkv.ends_with("odd.mkv") && !base.join("odd.mp4").exists());
        assert!((3.8..4.3).contains(&crate::library::probe(&mkv).unwrap().duration));
        let _ = fs::remove_dir_all(&base);
    }

    /// The real recorder with the real camera drawn in (needs a camera), on both engines,
    /// with the blurred background and a border: the clip keeps its frame rate and the
    /// border is where the box goes. Only one-pixel rows along the border are read.
    /// Prints the test folder (it holds camera footage) for removing afterwards.
    #[test]
    #[ignore]
    fn live_native_with_camera() {
        live_camera("native");
    }

    #[test]
    #[ignore]
    fn live_ffmpeg_with_camera() {
        live_camera("ffmpeg");
    }

    /// Clips that don't repeat, on real capture: a full clip, one 8 s later (the last clip
    /// made longer: the buffer reaches back far enough), and one 12 s after that (only
    /// what's new). Prints how long each came out.
    /// cargo test live_no_repeat -- --ignored --nocapture --test-threads=1
    #[test]
    #[ignore]
    fn live_no_repeat() {
        use crate::no_repeat::{plan, Plan};
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let base = std::env::temp_dir().join(format!("rewind-test-norepeat-{}", std::process::id()));
        let clips = base.join("clips");
        let s = Settings { clips_dir: clips.to_string_lossy().into(), buffer_seconds: 20, capture_engine: "native".into(), ..Default::default() };
        let engine = Engine::start(Arc::new(Mutex::new(s)), base.join("buffer"));
        let t = Instant::now();
        while engine.status().buffered_seconds < 20 {
            assert!(t.elapsed() < Duration::from_secs(60), "buffer never filled: {:?}", engine.status().last_error);
            thread::sleep(Duration::from_millis(250));
        }
        // Let the extra seconds fill too.
        thread::sleep(Duration::from_secs(16));
        let reach = engine.reach(20);
        assert_eq!(reach, 20 + crate::native::pipeline::KEEP_EXTRA - 2);
        fs::create_dir_all(clips.join("Desktop")).unwrap();
        let len = |p: &std::path::Path| crate::library::probe(&p.to_string_lossy()).unwrap().duration;

        let a = clips.join("Desktop").join("a.mkv");
        let at_a = Instant::now();
        engine.save_clip(20, &a).unwrap();
        println!("first clip: {:.2} s", len(&a));

        thread::sleep(Duration::from_secs(8));
        let gap = at_a.elapsed().as_secs_f64();
        let p = plan(20, Some((gap, 20, true)), reach);
        let Plan::Extend(n) = p else { panic!("{gap:.1} s later should make it longer, got {p:?}") };
        let joined = crate::no_repeat::joining_path(&a);
        let at_b = Instant::now();
        engine.save_clip(n, &joined).unwrap();
        fs::rename(&joined, &a).unwrap();
        let la = len(&a);
        println!("{gap:.1} s later: made longer to {n} s, came out {la:.2} s");
        assert!(la >= n as f64 - 0.5 && la <= n as f64 + 1.5, "{la:.2} s for {n} s");

        thread::sleep(Duration::from_secs(12));
        let gap = at_b.elapsed().as_secs_f64();
        let p = plan(20, Some((gap, n, true)), reach);
        let Plan::NewPart(m) = p else { panic!("{gap:.1} s later should keep only what's new, got {p:?}") };
        let c = clips.join("Desktop").join("c.mkv");
        engine.save_clip(m, &c).unwrap();
        let lc = len(&c);
        println!("{gap:.1} s later: only what's new, {m} s, came out {lc:.2} s (overlap {:.2} s)", lc - gap);
        assert!(lc >= gap - 0.5 && lc <= gap + 2.0, "{lc:.2} s for a {gap:.1} s gap");
        engine.shutdown();
        let _ = fs::remove_dir_all(&base);
    }

    /// Real capture on this PC streamed live to a local RTMP server (FFmpeg listening)
    /// while the replay buffer runs: the stream has its own size and bitrate, one mixed
    /// sound track, and a clip still saves mid-stream.
    /// cargo test live_stream -- --ignored --nocapture --test-threads=1
    #[test]
    #[ignore]
    fn live_stream_from_real_capture() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let base = std::env::temp_dir().join(format!("rewind-test-stream-{}", std::process::id()));
        let clips = base.join("clips");
        let s = Settings { clips_dir: clips.to_string_lossy().into(), buffer_seconds: 20, capture_engine: "native".into(), ..Default::default() };
        let engine = Engine::start(Arc::new(Mutex::new(s)), base.join("buffer"));
        let t = Instant::now();
        while engine.status().buffered_seconds < 4 {
            assert!(t.elapsed() < Duration::from_secs(40), "buffer never filled: {:?}", engine.status().last_error);
            thread::sleep(Duration::from_millis(250));
        }
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        fs::create_dir_all(&base).unwrap();
        let got = base.join("got.flv");
        let mut server = crate::ffmpeg::cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-listen", "1", "-timeout", "30", "-f", "flv", "-i"])
            .arg(format!("rtmp://127.0.0.1:{port}/live/testkey"))
            .args(["-c", "copy"])
            .arg(&got)
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        thread::sleep(Duration::from_millis(800));
        let streamer = crate::stream::Streamer::new();
        let format = crate::stream::Format { codec: "h264", height: 720, fps: 30, kbps: 3000 };
        streamer
            .start(crate::stream::Target { platform: "custom".into(), url: format!("rtmp://127.0.0.1:{port}/live/testkey"), key: "testkey".into(), format })
            .unwrap();
        for _ in 0..10 {
            thread::sleep(Duration::from_secs(1));
            let st = streamer.status();
            println!("{} {}x{}@{} {} kbps lag {} ms dropped {} health {}", st.state, st.width, st.height, st.fps, st.kbps, st.lag_ms, st.dropped, st.health);
        }
        let st = streamer.status();
        assert_eq!(st.state, "live", "{:?}", st.error);
        assert_eq!((st.height, st.fps), (720, 30));
        assert!((1000..=6000).contains(&st.kbps), "upload {} kbps for a 3000 kbps stream", st.kbps);
        // The buffer keeps working while live.
        let clip = clips.join("Desktop").join("during-stream.mkv");
        engine.save_clip(4, &clip).unwrap();
        let c = crate::library::probe(&clip.to_string_lossy()).unwrap();
        println!("clip while live: {:.2}s {}x{}", c.duration, c.width, c.height);
        assert!(c.duration > 3.0);
        assert!(c.height > 720 || c.height == engine.status().height as i64, "clips keep their own size");
        streamer.stop();
        let end = Instant::now() + Duration::from_secs(10);
        while server.try_wait().ok().flatten().is_none() && Instant::now() < end {
            thread::sleep(Duration::from_millis(100));
        }
        let _ = server.kill();
        let p = crate::library::probe(&got.to_string_lossy()).expect("the server saved the stream");
        println!("received: {:.2}s {} {}x{} {:.1} fps, {} audio track(s)", p.duration, p.codec, p.width, p.height, p.fps, p.audio_tracks);
        assert_eq!(p.codec, "h264");
        assert_eq!(p.height, 720);
        assert_eq!(p.audio_tracks, 1);
        assert!((8.0..=13.0).contains(&p.duration), "received {:.2}s", p.duration);
        engine.shutdown();
        let _ = fs::remove_dir_all(&base);
    }

    fn live_camera(kind: &str) {
        crate::ffmpeg::init(None);
        crate::game_detect::init(std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.rewind.app").join("ai"));
        let base = std::env::temp_dir().join(format!("rewind-test-camera-{kind}-{}", std::process::id()));
        println!("test folder: {}", base.display());
        let clips = base.join("clips");
        let s = Settings {
            clips_dir: clips.to_string_lossy().into(),
            buffer_seconds: 20,
            capture_engine: kind.into(),
            camera_enabled: true,
            camera_border: true,
            camera_mirror: true,
            camera_background: "blur".into(),
            ..Default::default()
        };
        crate::camera::apply(&s);
        let engine = Engine::start(Arc::new(Mutex::new(s)), base.join("buffer"));
        let t = Instant::now();
        // Compatibility capture restarts once the camera has opened: wait for a buffer after that.
        thread::sleep(Duration::from_secs(4));
        while engine.status().buffered_seconds < 6 {
            assert!(t.elapsed() < Duration::from_secs(60), "buffer never filled: {:?}", engine.status().last_error);
            thread::sleep(Duration::from_millis(250));
        }
        assert!(crate::camera::aspect().is_some(), "camera never opened");
        assert_eq!(engine.status().engine, kind);
        println!("background note: {:?}", crate::camera::note());
        let clip = clips.join("Desktop").join("camera.mkv");
        engine.save_clip(4, &clip).unwrap();
        let out = crate::ffmpeg::cmd("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries", "stream=width,height,nb_read_frames", "-of", "csv=p=0"])
            .arg(&clip)
            .output()
            .unwrap();
        let info = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let p = crate::library::probe(&clip.to_string_lossy()).unwrap();
        println!("[{kind}] camera clip: {:.2}s, w,h,frames {info}", p.duration);
        let nums: Vec<f64> = info.split(',').filter_map(|v| v.parse().ok()).collect();
        assert!(nums[2] / p.duration > 55.0, "frame rate dropped: {info}");
        // The box's top edge, worked out as the engines do (x 0.76, y 0.71, 22% wide).
        let (cw, ch) = (nums[0], nums[1]);
        let bw = (((0.22 * cw).round() as u32).max(16) & !1) as f64;
        let bh = (((bw / crate::camera::aspect().unwrap()).round() as u32).max(16) & !1) as f64;
        let by = (0.71 * ch).round().min(ch - bh);
        let bx = (0.76 * cw).round().min(cw - bw);
        let row = |y: f64| {
            let o = crate::ffmpeg::cmd("ffmpeg")
                .args(["-v", "error", "-ss", "2", "-i"])
                .arg(&clip)
                .args(["-frames:v", "1", "-vf", &format!("crop={}:1:{}:{y},format=gray", (bw * 0.5) as u32, (bx + bw * 0.25) as u32), "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            o.stdout.iter().map(|v| *v as f64).sum::<f64>() / o.stdout.len().max(1) as f64
        };
        let edge = row(by + 1.0);
        println!("[{kind}] border row {edge:.0}");
        assert!(edge > 150.0, "no camera border at the box's top edge ({edge:.0})");
        engine.shutdown();
    }

    fn live_run(engine_kind: &str, in_ram: bool) {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let base = std::env::temp_dir().join(format!("rewind-test-live-{engine_kind}-{in_ram}-{}", std::process::id()));
        let clips = base.join("clips");
        let s = Settings {
            clips_dir: clips.to_string_lossy().into(),
            buffer_seconds: 20,
            buffer_in_ram: in_ram,
            capture_engine: engine_kind.into(),
            ..Default::default()
        };
        let engine = Engine::start(Arc::new(Mutex::new(s)), base.join("buffer"));
        let probe = |p: &Path| crate::library::probe(&p.to_string_lossy()).unwrap();

        // 1. Buffer fills.
        let t = Instant::now();
        while engine.status().buffered_seconds < 8 {
            assert!(t.elapsed() < Duration::from_secs(40), "buffer never filled: {:?}", engine.status().last_error);
            thread::sleep(Duration::from_millis(250));
        }
        let st = engine.status();
        println!("[{}] capturing {:?} {}x{} audio={:?} err={:?}", st.engine, st.monitor, st.width, st.height, st.audio, st.audio_error);
        assert_eq!(st.engine, engine_kind, "ran on the wrong engine: {:?}", st.last_error);

        // 2. Save a 6 s clip.
        let clip = clips.join("Desktop").join("clip.mkv");
        engine.save_clip(6, &clip).unwrap();
        let p = probe(&clip);
        println!("clip: {:.2}s {} audio tracks {}", p.duration, p.codec, p.audio_tracks);
        assert!((5.5..=8.5).contains(&p.duration), "clip length {}", p.duration);
        assert_eq!(p.codec, "av1");
        // The native engine puts all of them mixed first, when there are several ("All audio").
        assert_eq!(p.audio_tracks as usize, st.audio.len() + usize::from(engine_kind == "native" && st.audio.len() >= 2));

        // 3. Record ~7 s.
        let rec_out = clips.join("Desktop").join("recording.mp4");
        engine.start_recording(&rec_out).unwrap();
        assert!(engine.start_recording(&rec_out).is_err(), "no double start");
        thread::sleep(Duration::from_secs(7));
        assert!(engine.status().recording);
        let files = engine.stop_recording().unwrap();
        assert_eq!(files.len(), 1);
        let r = probe(Path::new(&files[0]));
        println!("recording: {:.2}s {} {} audio tracks {:?}", r.duration, r.codec, r.audio_tracks, crate::library::track_titles(&files[0]));
        assert!(files[0].ends_with("recording.mp4") && r.audio_tracks == p.audio_tracks, "{files:?}");
        ffmpeg::run("ffmpeg", &ffmpeg::args(&["-v", "error", "-xerror", "-i", &files[0], "-f", "null", "-"])).expect("plays through");
        // Never shorter than the time recorded (it may start up to ~1 s early).
        assert!((7.0..=11.5).contains(&r.duration), "recording length {}", r.duration);
        assert!(engine.stop_recording().is_err(), "no double stop");
        let leftovers = fs::read_dir(clips.join("Desktop")).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(RECORDING_DIR_PREFIX)).count();
        assert_eq!(leftovers, 0, "temp recording folder cleaned up");

        // RAM buffers must not have written the buffer to disk.
        if in_ram {
            let on_disk = fs::read_dir(base.join("buffer")).map(|d| d.count()).unwrap_or(0);
            println!("RAM mode: {on_disk} items in buffer folder, {} MB in memory", engine.status().buffer_mb);
            assert_eq!(on_disk, 0, "RAM buffer wrote to disk");
        }

        // 4. A crashed recording (pieces left behind) is recovered.
        let crashed = clips.join("Desktop").join(format!("{RECORDING_DIR_PREFIX}crash"));
        fs::create_dir_all(&crashed).unwrap();
        let expect = if engine_kind == "native" {
            // Start a recording, then "crash": abandon it without finishing.
            engine.start_recording(&crashed.with_extension("mkv")).unwrap();
            let tmp = engine.native.lock().unwrap_or_else(|e| e.into_inner()).rec.as_ref().unwrap().tmp.clone();
            thread::sleep(Duration::from_secs(4));
            let mut n = engine.native.lock().unwrap_or_else(|e| e.into_inner());
            n.rec = None;
            n.run = None; // the pipeline closes its files as the app would on exit
            drop(n);
            fs::remove_dir_all(&crashed).unwrap();
            fs::rename(&tmp, &crashed).unwrap();
            3.0..=5.5
        } else {
            let g = engine.gens.lock().unwrap_or_else(|e| e.into_inner()).last().cloned().unwrap();
            for (i, s) in segments_of(&g).iter().take(3).enumerate() {
                let dest = crashed.join(format!("{i:06}_{}.mkv", g.key()));
                match &s.seg {
                    Seg::File(p) => fs::copy(p, &dest).map(|_| ()).unwrap(),
                    Seg::Ram(d) => fs::write(&dest, d.as_slice()).unwrap(),
                }
            }
            5.0..=6.5
        };
        let recovered = recover_recordings(&clips, &base.join("scratch"));
        assert_eq!(recovered.len(), 1);
        let rv = probe(Path::new(&recovered[0]));
        println!("recovered: {:.2}s, {} audio tracks", rv.duration, rv.audio_tracks);
        assert!(expect.contains(&rv.duration), "recovered length {}", rv.duration);
        assert!(!crashed.exists());

        engine.shutdown();
        let _ = fs::remove_dir_all(&base);
    }
}
