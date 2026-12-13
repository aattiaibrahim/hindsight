//! Live streaming to Twitch, YouTube, Kick or any RTMP(S) server.
//!
//! Anti-cheat safety: the stream is made from the very same capture as the replay
//! buffer (Windows Graphics Capture of the screen), never by injecting into or
//! hooking a game. Nothing here touches another process.
//!
//! How it works: the capture thread (native/pipeline.rs) takes each captured frame
//! (camera box already drawn on), scales it on the GPU and encodes it a second time
//! with NVENC at a steady bitrate, sharing the capture, colour conversion and camera
//! overlay with the buffer and recording. Those packets come here through the `Hub`.
//! A session thread pipes them into FFmpeg together with the sound (the same
//! in-memory audio the buffer keeps, mixed into one track); FFmpeg only packages
//! the video (no second video encode there), encodes the sound to AAC and sends it
//! as FLV over RTMP(S). A dropped connection is retried with growing pauses, and a
//! notice says so.
//!
//! The stream key is a secret (secrets.rs). It's only ever put into FFmpeg's
//! command line; it is never logged, and FFmpeg's own messages have it blanked out.

use crate::audio::AudioRing;
use serde::Serialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// What the capture thread encodes for the stream.
#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    /// "h264", "hevc" or "av1" (the last two only where the service takes them)
    pub codec: &'static str,
    /// Stream height; 0 = the same size as your clips
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
}

/// One capture run as the stream sees it (a new one after any capture restart).
pub struct RunInfo {
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    /// FFmpeg's name for the raw video ("h264", "hevc", "obu")
    pub raw_format: &'static str,
    /// When the run's stream frame 0 was captured, on the audio rings' clock.
    pub start: Instant,
    /// The sound: (title, ring), e.g. ("Microphone", …)
    pub tracks: Vec<(&'static str, Arc<Mutex<AudioRing>>)>,
}

struct Video {
    run: u64,
    /// Stream frame number within the run
    index: u64,
    key: bool,
    data: Vec<u8>,
}

/// Where the capture thread hands its stream packets over.
pub struct Hub {
    /// (stream number, format): a new number means a new stream, so a fresh encoder.
    want: Mutex<Option<(u64, Format)>>,
    epoch: AtomicU64,
    need_key: AtomicBool,
    tx: Mutex<Option<SyncSender<Video>>>,
    run: Mutex<Option<(u64, Arc<RunInfo>)>>,
    run_id: AtomicU64,
    /// Packets waiting to be sent (how far behind the connection is).
    queued: AtomicUsize,
    /// Frames thrown away because the connection couldn't keep up.
    dropped: AtomicU64,
    error: Mutex<Option<String>>,
    /// The mic in the stream mix (muting it here needs no restart).
    mic: AtomicBool,
}

/// Packets held for a slow connection before it's restarted: about 10 s at 60 fps.
const QUEUE: usize = 600;

pub fn hub() -> &'static Hub {
    static HUB: OnceLock<Hub> = OnceLock::new();
    HUB.get_or_init(|| Hub {
        want: Mutex::new(None),
        epoch: AtomicU64::new(0),
        need_key: AtomicBool::new(false),
        tx: Mutex::new(None),
        run: Mutex::new(None),
        run_id: AtomicU64::new(0),
        queued: AtomicUsize::new(0),
        dropped: AtomicU64::new(0),
        error: Mutex::new(None),
        mic: AtomicBool::new(true),
    })
}

impl Hub {
    /// What to encode for the stream right now, and which stream it's for (None: not streaming).
    pub fn wanted(&self) -> Option<(u64, Format)> {
        self.want.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Should the next stream frame be a keyframe? (Asked once per frame.)
    pub fn take_key_request(&self) -> bool {
        self.need_key.swap(false, Ordering::Relaxed)
    }
    /// A new run starts (first stream frame, or after a capture restart). Returns its id.
    pub fn begin_run(&self, info: RunInfo) -> u64 {
        let id = self.run_id.fetch_add(1, Ordering::SeqCst) + 1;
        *self.run.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, Arc::new(info)));
        id
    }
    /// One encoded stream frame. Never blocks the capture thread: if the connection
    /// is too far behind, the frame is dropped (and the session restarts the connection).
    pub fn send_video(&self, run: u64, index: u64, key: bool, data: Vec<u8>) {
        let tx = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        let Some(tx) = tx.as_ref() else { return };
        self.queued.fetch_add(1, Ordering::Relaxed);
        match tx.try_send(Video { run, index, key, data }) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.queued.fetch_sub(1, Ordering::Relaxed);
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    /// The capture thread couldn't make the stream's encoder.
    pub fn fail(&self, e: String) {
        crate::log!("[stream] encoder: {e}");
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
        *self.want.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    pub fn mic_on(&self) -> bool {
        self.mic.load(Ordering::Relaxed)
    }
    fn arm(&self, f: Format) -> Receiver<Video> {
        let (tx, rx) = sync_channel(QUEUE);
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.run.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.queued.store(0, Ordering::Relaxed);
        self.dropped.store(0, Ordering::Relaxed);
        *self.tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let epoch = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        *self.want.lock().unwrap_or_else(|e| e.into_inner()) = Some((epoch, f));
        rx
    }
    fn disarm(&self) {
        *self.want.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.tx.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.run.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    fn current_run(&self) -> Option<(u64, Arc<RunInfo>)> {
        self.run.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The stream's size for a recorded area of `aw` × `ah` whose clips come out at
/// `clip_w` × `clip_h`: the clips' size, or `height` keeping the shape (never
/// bigger than what's captured; even numbers, as encoders need).
pub fn stream_size(aw: u32, ah: u32, clip_w: u32, clip_h: u32, height: u32) -> (u32, u32) {
    if height == 0 || aw == 0 || ah == 0 {
        return (clip_w & !1, clip_h & !1);
    }
    let h = height.min(ah) & !1;
    let w = (((aw as f64 * h as f64 / ah as f64) / 2.0).round() as u32) * 2;
    (w.max(2), h.max(2))
}

/// Encode every `step`-th captured frame for a stream at `want` fps (60 → 30 is 2).
pub fn frame_step(capture_fps: u32, want: u32) -> u32 {
    if want == 0 || want >= capture_fps || capture_fps % want != 0 { 1 } else { capture_fps / want }
}

// ---------- Where to send it ----------

pub const PLATFORMS: &[&str] = &["twitch", "youtube", "kick", "custom"];
/// Kick shows each streamer their "Stream URL"; this is the one it gives out.
pub const KICK_DEFAULT: &str = "rtmps://fa723fc1b171.global-contribute.live-video.net/app";

/// The ingest server for a platform (`server` is used for Kick and Custom).
pub fn ingest(platform: &str, server: &str) -> String {
    match platform {
        "twitch" => "rtmps://live.twitch.tv:443/app".into(),
        "youtube" => "rtmps://a.rtmps.youtube.com:443/live2".into(),
        "kick" if server.trim().is_empty() => KICK_DEFAULT.into(),
        _ => server.trim().into(),
    }
}

/// Server + "/" + key: the address FFmpeg publishes to.
pub fn full_url(server: &str, key: &str) -> String {
    let (s, k) = (server.trim().trim_end_matches('/'), key.trim().trim_start_matches('/'));
    if k.is_empty() { s.to_string() } else { format!("{s}/{k}") }
}

pub fn platform_label(p: &str) -> &'static str {
    match p {
        "twitch" => "Twitch",
        "youtube" => "YouTube",
        "kick" => "Kick",
        _ => "Custom RTMP",
    }
}

/// The codecs a platform takes: Twitch and Kick only H.264; YouTube and your own server
/// also HEVC and AV1 (enhanced RTMP).
pub fn codec_for(platform: &str, codec: &str) -> &'static str {
    match (platform, codec) {
        ("youtube" | "custom", "hevc") => "hevc",
        ("youtube" | "custom", "av1") => "av1",
        _ => "h264",
    }
}

/// (tls, host, port) of an rtmp:// or rtmps:// address.
pub fn parse_server(url: &str) -> Result<(bool, String, u16), String> {
    let url = url.trim();
    let (tls, rest) = if let Some(r) = url.strip_prefix("rtmps://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("rtmp://") {
        (false, r)
    } else {
        return Err("The server address has to start with rtmp:// or rtmps://".into());
    };
    let hostport = rest.split('/').next().unwrap_or("");
    if hostport.is_empty() {
        return Err("The server address is missing its host name.".into());
    }
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().map_err(|_| format!("“{p}” isn't a port number."))?),
        None => (hostport.to_string(), if tls { 443 } else { 1935 }),
    };
    if host.is_empty() {
        return Err("The server address is missing its host name.".into());
    }
    Ok((tls, host, port))
}

/// Hide the key in anything FFmpeg says (it may quote the address it failed on).
pub fn redact(line: &str, key: &str) -> String {
    let key = key.trim();
    if key.len() < 3 {
        return line.to_string();
    }
    line.replace(key, "••••")
}

/// What went wrong, in words, from FFmpeg's last messages (key already blanked out).
pub fn explain(tail: &str, host: &str) -> String {
    let t = tail.to_lowercase();
    if t.contains("badname") || t.contains("authenticat") || t.contains("unauthorized") || t.contains("403") || t.contains("server error") {
        "The server turned the stream down: check the stream key (Settings → Connections).".into()
    } else if t.contains("connection refused") {
        format!("{host} refused the connection: check the server address.")
    } else if t.contains("resolve") || t.contains("getaddrinfo") || t.contains("no such host") || t.contains("name or service") {
        format!("Couldn't find {host}: check your internet connection and the server address.")
    } else if t.contains("tls") || t.contains("certificate") || t.contains("handshake") {
        format!("The secure connection to {host} failed.")
    } else if t.contains("timed out") || t.contains("timeout") || t.contains("number -138") || t.contains("cannot open connection") || t.contains("error opening output") {
        format!("Couldn't connect to {host}: check the server address and your internet connection.")
    } else if t.contains("broken pipe") || t.contains("reset") || t.contains("i/o error") || t.contains("end of file") || t.contains("error writing") {
        format!("The connection to {host} dropped.")
    } else if tail.trim().is_empty() {
        format!("The connection to {host} stopped.")
    } else {
        tail.lines().last().unwrap_or("").trim().to_string()
    }
}

/// Pause before reconnect attempt `n` (1, 2, …): quick at first, then up to 20 s.
pub fn backoff(n: u32) -> Duration {
    Duration::from_secs([2, 3, 5, 8, 13, 20].get(n.saturating_sub(1) as usize).copied().unwrap_or(20))
}

/// After a drop, keep trying this long before ending the stream.
const RECONNECT_FOR: Duration = Duration::from_secs(180);

// ---------- Status ----------

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StreamStatus {
    /// "off" | "connecting" | "live" | "reconnecting" | "error"
    pub state: String,
    pub platform: String,
    /// The server's host name (never the key)
    pub server: String,
    /// Time since Go live
    pub seconds: u64,
    /// Measured upload, video and sound together
    pub kbps: u32,
    pub target_kbps: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: String,
    pub frames: u64,
    pub dropped: u64,
    /// How far behind the connection is
    pub lag_ms: u32,
    /// "good" | "fair" | "poor" (empty when not live)
    pub health: String,
    pub reconnects: u32,
    pub mic: bool,
    pub error: Option<String>,
}

/// How the connection is doing: how far behind it is, and frames lost in the last 10 s.
pub fn health(lag_ms: u32, recent_drops: u64) -> &'static str {
    if lag_ms > 2500 || recent_drops > 30 {
        "poor"
    } else if lag_ms > 700 || recent_drops > 0 {
        "fair"
    } else {
        "good"
    }
}

/// One `-progress` report from FFmpeg.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Progress {
    pub frame: u64,
    pub total_size: u64,
    /// How much of the stream has been sent, in µs of its own time
    pub out_time_us: u64,
    pub speed: f64,
    pub done: bool,
}

/// Feed one line of `-progress` output; true when a report is complete.
pub fn parse_progress(line: &str, p: &mut Progress) -> bool {
    let Some((k, v)) = line.trim().split_once('=') else { return false };
    let v = v.trim();
    match k {
        "frame" => p.frame = v.parse().unwrap_or(p.frame),
        "total_size" => p.total_size = v.parse().unwrap_or(p.total_size),
        "out_time_us" => p.out_time_us = v.parse().unwrap_or(p.out_time_us),
        "speed" => p.speed = v.trim_end_matches('x').trim().parse().unwrap_or(0.0),
        "progress" => {
            p.done = v == "end";
            return true;
        }
        _ => {}
    }
    false
}

/// kbit/s sent between two reports, by the stream's own clock (reports can arrive
/// bunched up, so the wall clock would be wrong).
pub fn send_rate(a: &Progress, b: &Progress) -> Option<u32> {
    let dt = b.out_time_us.checked_sub(a.out_time_us).filter(|d| *d >= 200_000)?;
    let bytes = b.total_size.checked_sub(a.total_size)?;
    Some((bytes as f64 * 8.0 / 1000.0 / (dt as f64 / 1e6)).round() as u32)
}

// ---------- The streamer ----------

/// Everything a stream needs. `key` is secret: it goes into `url` and nowhere else.
#[derive(Clone)]
pub struct Target {
    pub platform: String,
    pub url: String,
    pub key: String,
    pub format: Format,
}

impl std::fmt::Debug for Target {
    // Never print the key or the address with it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Target {{ platform: {}, format: {:?} }}", self.platform, self.format)
    }
}

struct Session {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    child: Arc<Mutex<Option<Child>>>,
}

/// The app's one streamer.
pub fn streamer() -> &'static Streamer {
    static S: OnceLock<Streamer> = OnceLock::new();
    S.get_or_init(Streamer::new)
}

#[derive(Default)]
pub struct Streamer {
    status: Arc<Mutex<StreamStatus>>,
    session: Mutex<Option<Session>>,
    notices: Arc<Mutex<Vec<(bool, String)>>>,
    started: Arc<Mutex<Option<Instant>>>,
}

impl Streamer {
    pub fn new() -> Streamer {
        let s = Streamer::default();
        s.status.lock().unwrap_or_else(|e| e.into_inner()).state = "off".into();
        s
    }

    pub fn status(&self) -> StreamStatus {
        let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if st.state == "live" || st.state == "reconnecting" || st.state == "connecting" {
            st.seconds = self.started.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed().as_secs()).unwrap_or(0);
        }
        st.mic = hub().mic_on();
        st
    }

    /// Streaming (or trying to: connecting, reconnecting)?
    pub fn is_on(&self) -> bool {
        matches!(self.status.lock().unwrap_or_else(|e| e.into_inner()).state.as_str(), "connecting" | "live" | "reconnecting")
    }

    /// Notices for the interface (a dropped connection, back live, …): (is_error, text).
    pub fn take_notices(&self) -> Vec<(bool, String)> {
        std::mem::take(&mut self.notices.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn set_mic(&self, on: bool) {
        hub().mic.store(on, Ordering::Relaxed);
    }

    pub fn start(&self, t: Target) -> Result<(), String> {
        parse_server(&t.url)?;
        let mut slot = self.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = slot.as_ref()
            && s.thread.as_ref().is_some_and(|h| !h.is_finished())
        {
            return Err("Already live.".into());
        }
        if let Some(mut old) = slot.take() {
            old.stop.store(true, Ordering::SeqCst);
            if let Some(h) = old.thread.take() {
                let _ = h.join();
            }
        }
        let host = parse_server(&t.url).map(|x| x.1).unwrap_or_default();
        crate::log!("[stream] going live on {} ({host}): {:?}", platform_label(&t.platform), t.format);
        {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            *st = StreamStatus {
                state: "connecting".into(),
                platform: t.platform.clone(),
                server: host,
                target_kbps: t.format.kbps,
                codec: t.format.codec.into(),
                fps: t.format.fps,
                ..Default::default()
            };
        }
        *self.started.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        let rx = hub().arm(t.format.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let (st, notes, stop2, child2) = (self.status.clone(), self.notices.clone(), stop.clone(), child.clone());
        let thread = thread::Builder::new()
            .name("hindsight-stream".into())
            .spawn(move || {
                session(&t, &st, &notes, &stop2, &child2, rx);
                hub().disarm();
            })
            .map_err(|e| e.to_string())?;
        *slot = Some(Session { stop, thread: Some(thread), child });
        Ok(())
    }

    /// End the stream (sends what's queued, then closes the connection).
    pub fn stop(&self) {
        let Some(mut s) = self.session.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        s.stop.store(true, Ordering::SeqCst);
        hub().disarm();
        let deadline = Instant::now() + Duration::from_secs(4);
        while s.thread.as_ref().is_some_and(|h| !h.is_finished()) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
        // Still stuck (a write waiting on a dead connection): end FFmpeg, which frees it.
        if s.thread.as_ref().is_some_and(|h| !h.is_finished())
            && let Some(c) = s.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        {
            let _ = c.kill();
        }
        if let Some(h) = s.thread.take() {
            let _ = h.join();
        }
        let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if st.state != "error" {
            st.state = "off".into();
        }
        st.health.clear();
        st.lag_ms = 0;
        st.kbps = 0;
        crate::log!("[stream] ended");
    }
}

/// One connection: FFmpeg publishing to the server, fed by us.
struct Conn {
    stdin: Option<ChildStdin>,
    stop_audio: Arc<AtomicBool>,
    /// When the first video frame written was captured; the sound starts there.
    audio_start: Arc<Mutex<Option<Instant>>>,
    progress: Arc<Mutex<(Progress, Instant, u32)>>,
    log: Arc<Mutex<Vec<String>>>,
    feeders: Vec<JoinHandle<()>>,
    run: u64,
    info: Arc<RunInfo>,
    waiting_key: bool,
    connected_at: Option<Instant>,
}

/// FFmpeg's arguments for a run (`url` holds the key: never log these).
pub fn ffmpeg_args(info: &RunInfo, ports: &[u16], url: &str) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "warning", "-nostats", "-progress", "pipe:1", "-stats_period", "1"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut push = |v: &[&str]| a.extend(v.iter().map(|s| s.to_string()));
    // A tiny probe: the first frame carries everything FFmpeg needs (it would otherwise
    // hold the stream back for seconds while it reads ahead).
    push(&["-probesize", "32", "-analyzeduration", "0"]);
    // Raw H.264 carries no timestamps, and FFmpeg holds such packets back until the input
    // ends. Arrival times let them through at once; setts below gives each frame its exact
    // time (N / fps), so the arrival jitter never reaches the stream.
    push(&["-use_wallclock_as_timestamps", "1"]);
    push(&["-f", info.raw_format, "-framerate", &info.fps.to_string(), "-i", "pipe:0"]);
    for ((_, ring), port) in info.tracks.iter().zip(ports) {
        let (rate, ch) = {
            let r = ring.lock().unwrap_or_else(|e| e.into_inner());
            (r.rate, r.channels)
        };
        push(&["-probesize", "32", "-analyzeduration", "0", "-f", "f32le"]);
        push(&["-ar", &rate.to_string(), "-ac", &ch.to_string(), "-i", &format!("tcp://127.0.0.1:{port}")]);
    }
    let n = info.tracks.len();
    let mix = match n {
        0 => {
            push(&["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]);
            "[1:a]aresample=48000[a]".to_string()
        }
        1 => "[1:a]aresample=48000,aformat=channel_layouts=stereo[a]".to_string(),
        _ => {
            let ins: String = (1..=n).map(|i| format!("[{i}:a]aresample=48000,aformat=channel_layouts=stereo[i{i}];")).collect();
            let refs: String = (1..=n).map(|i| format!("[i{i}]")).collect();
            format!("{ins}{refs}amix=inputs={n}:duration=longest:normalize=0[a]")
        }
    };
    push(&["-filter_complex", &mix, "-map", "0:v", "-map", "[a]"]);
    // Raw video has no timestamps: frame N is at N / fps (capture runs at a steady rate).
    push(&["-c:v", "copy", "-bsf:v", &format!("setts=ts=N/({}*TB)", info.fps.max(1))]);
    push(&["-c:a", "aac", "-b:a", "160k", "-ar", "48000", "-ac", "2"]);
    push(&crate::ffmpeg::AAC_SAFE);
    push(&["-flvflags", "no_duration_filesize", "-rw_timeout", "15000000", "-f", "flv", url]);
    a
}

impl Conn {
    fn open(t: &Target, run: u64, info: Arc<RunInfo>, child_slot: &Arc<Mutex<Option<Child>>>) -> Result<Conn, String> {
        let mut listeners = Vec::new();
        for _ in &info.tracks {
            let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
            listeners.push(l);
        }
        let ports: Vec<u16> = listeners.iter().map(|l| l.local_addr().map(|a| a.port()).unwrap_or(0)).collect();
        let mut cmd = crate::ffmpeg::cmd("ffmpeg");
        cmd.args(ffmpeg_args(&info, &ports, &t.url));
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Could not start FFmpeg: {e}"))?;
        crate::ffmpeg::adopt(&child);
        let stdin = child.stdin.take();
        let progress = Arc::new(Mutex::new((Progress::default(), Instant::now(), 0u32)));
        if let Some(out) = child.stdout.take() {
            let p = progress.clone();
            thread::spawn(move || {
                let mut cur = Progress::default();
                // Over the last ~3 s (keyframes every 2 s make single seconds jumpy).
                let mut recent: std::collections::VecDeque<Progress> = std::collections::VecDeque::new();
                let mut kbps = 0;
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if parse_progress(&line, &mut cur) {
                        if let Some(k) = recent.front().and_then(|l| send_rate(l, &cur)) {
                            kbps = k;
                        }
                        recent.push_back(cur.clone());
                        if recent.len() > 3 {
                            recent.pop_front();
                        }
                        *p.lock().unwrap_or_else(|e| e.into_inner()) = (cur.clone(), Instant::now(), kbps);
                    }
                }
            });
        }
        let log = Arc::new(Mutex::new(Vec::new()));
        if let Some(err) = child.stderr.take() {
            let (log, key) = (log.clone(), t.key.clone());
            thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    let line = redact(&line, &key);
                    let mut q = log.lock().unwrap_or_else(|e| e.into_inner());
                    q.push(line);
                    if q.len() > 20 {
                        q.remove(0);
                    }
                }
            });
        }
        *child_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);

        let stop_audio = Arc::new(AtomicBool::new(false));
        let audio_start: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        let mut feeders = Vec::new();
        for ((title, ring), l) in info.tracks.iter().cloned().zip(listeners) {
            let (stop, start) = (stop_audio.clone(), audio_start.clone());
            feeders.push(thread::spawn(move || feed_audio(l, title, ring, start, stop)));
        }
        hub().need_key.store(true, Ordering::Relaxed);
        Ok(Conn { stdin, stop_audio, audio_start, progress, log, feeders, run, info, waiting_key: true, connected_at: None })
    }

    /// Write one frame. Err when the pipe to FFmpeg is broken.
    fn write(&mut self, v: &Video) -> Result<bool, ()> {
        if v.run != self.run {
            return Ok(false);
        }
        if self.waiting_key {
            if !v.key {
                return Ok(false);
            }
            self.waiting_key = false;
            let at = self.info.start + Duration::from_secs_f64(v.index as f64 / self.info.fps.max(1) as f64);
            *self.audio_start.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
        }
        let Some(stdin) = self.stdin.as_mut() else { return Err(()) };
        stdin.write_all(&v.data).map_err(|_| ())?;
        Ok(true)
    }

    fn tail(&self) -> String {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).join("\n")
    }

    /// Close the inputs so FFmpeg sends what it has and ends; then make sure it has.
    fn finish(mut self, child_slot: &Arc<Mutex<Option<Child>>>, wait: Duration) {
        drop(self.stdin.take());
        self.stop_audio.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + wait;
        loop {
            let mut slot = child_slot.lock().unwrap_or_else(|e| e.into_inner());
            let Some(c) = slot.as_mut() else { break };
            match c.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    *slot = None;
                    break;
                }
                Ok(None) if Instant::now() >= deadline => {
                    let _ = c.kill();
                    let _ = c.wait();
                    *slot = None;
                    break;
                }
                Ok(None) => {}
            }
            drop(slot);
            thread::sleep(Duration::from_millis(50));
        }
        for f in self.feeders.drain(..) {
            let _ = f.join();
        }
    }
}

/// Send one sound track to FFmpeg, in step with the video: from the moment of the
/// first video frame sent, as it arrives in the ring (the mic as silence while muted).
fn feed_audio(l: TcpListener, title: &'static str, ring: Arc<Mutex<AudioRing>>, start: Arc<Mutex<Option<Instant>>>, stop: Arc<AtomicBool>) {
    let _ = l.set_nonblocking(true);
    let t = Instant::now();
    let mut sock: TcpStream = loop {
        if stop.load(Ordering::Relaxed) || t.elapsed() > Duration::from_secs(30) {
            return;
        }
        match l.accept() {
            Ok((s, _)) => break s,
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    };
    let _ = sock.set_nonblocking(false);
    let _ = sock.set_write_timeout(Some(Duration::from_secs(20)));
    let start = loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if let Some(s) = *start.lock().unwrap_or_else(|e| e.into_inner()) {
            break s;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let mut written: u64 = 0;
    let is_mic = title == "Microphone";
    while !stop.load(Ordering::Relaxed) {
        let pcm = {
            let r = ring.lock().unwrap_or_else(|e| e.into_inner());
            let until = r.end_time().min(Instant::now());
            let want = if until > start { ((until - start).as_secs_f64() * r.rate as f64) as u64 } else { 0 };
            if want <= written {
                Vec::new()
            } else {
                let from = start + Duration::from_secs_f64(written as f64 / r.rate as f64);
                let n = (want - written).min(r.rate as u64); // at most a second at a time
                written += n;
                r.slice(from, n as usize)
            }
        };
        if pcm.is_empty() {
            thread::sleep(Duration::from_millis(15));
            continue;
        }
        let muted = is_mic && !hub().mic_on();
        let bytes: Vec<u8> = if muted { vec![0u8; pcm.len() * 4] } else { pcm.iter().flat_map(|s| s.to_le_bytes()).collect() };
        if sock.write_all(&bytes).is_err() {
            return;
        }
    }
}

fn note(notes: &Arc<Mutex<Vec<(bool, String)>>>, err: bool, text: String) {
    crate::log!("[stream] {text}");
    notes.lock().unwrap_or_else(|e| e.into_inner()).push((err, text));
}

/// The life of one stream: connect, send, reconnect after drops, until stopped.
fn session(
    t: &Target,
    status: &Arc<Mutex<StreamStatus>>,
    notes: &Arc<Mutex<Vec<(bool, String)>>>,
    stop: &Arc<AtomicBool>,
    child: &Arc<Mutex<Option<Child>>>,
    rx: Receiver<Video>,
) {
    let host = parse_server(&t.url).map(|x| x.1).unwrap_or_default();
    let fatal = |why: String| {
        note(notes, true, format!("Stream ended: {why}"));
        let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
        st.state = "error".into();
        st.error = Some(why);
        st.health.clear();
        st.kbps = 0;
    };
    let h = hub();
    let mut attempts: u32 = 0;
    let mut ever_live = false;
    let mut dropped_at: Option<Instant> = None;
    let mut written: u64 = 0;

    'connect: loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        // Wait for capture to hand over its first frames.
        let wait_from = Instant::now();
        let (run, info) = loop {
            if stop.load(Ordering::SeqCst) {
                break 'connect;
            }
            if let Some(e) = h.error.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                fatal(format!("the stream's encoder couldn't start ({e})."));
                break 'connect;
            }
            if let Some(r) = h.current_run() {
                break r;
            }
            if wait_from.elapsed() > Duration::from_secs(15) {
                fatal("capture didn't start. Check Settings → Recording (streaming needs Native capture on an NVIDIA GPU).".into());
                break 'connect;
            }
            while rx.try_recv().is_ok() {
                h.queued.fetch_sub(1, Ordering::Relaxed);
            }
            thread::sleep(Duration::from_millis(50));
        };
        {
            let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
            (st.width, st.height, st.fps) = (info.width, info.height, info.fps);
            if st.state != "reconnecting" {
                st.state = "connecting".into();
            }
        }
        let mut conn = match Conn::open(t, run, info.clone(), child) {
            Ok(c) => c,
            Err(e) => {
                fatal(e);
                break;
            }
        };
        let mut last_drops = h.dropped.load(Ordering::Relaxed);
        let mut drop_window: Vec<(Instant, u64)> = Vec::new();
        let mut broke: Option<String> = None;
        loop {
            if stop.load(Ordering::SeqCst) {
                // Send what's queued (briefly), then close cleanly.
                let until = Instant::now() + Duration::from_millis(500);
                while Instant::now() < until {
                    match rx.try_recv() {
                        Ok(v) => {
                            h.queued.fetch_sub(1, Ordering::Relaxed);
                            if conn.write(&v).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                conn.finish(child, Duration::from_secs(3));
                break 'connect;
            }
            // Capture restarted (display or sound devices changed): reconnect with it.
            if h.current_run().is_some_and(|(id, _)| id != conn.run) {
                crate::log!("[stream] capture restarted; reconnecting with it");
                conn.finish(child, Duration::from_secs(2));
                continue 'connect;
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(v) => {
                    h.queued.fetch_sub(1, Ordering::Relaxed);
                    match conn.write(&v) {
                        Ok(true) => written += 1,
                        Ok(false) => {}
                        Err(()) => broke = Some(String::new()),
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => broke = Some("stopped".into()),
            }
            if broke.is_none()
                && let Some(c) = child.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
                && let Ok(Some(_)) = c.try_wait()
            {
                broke = Some(String::new());
            }
            // Way behind: the upload can't keep up. Start afresh rather than lag further.
            let queued = h.queued.load(Ordering::Relaxed);
            let fps = info.fps.max(1) as usize;
            if broke.is_none() && queued > fps * 8 {
                broke = Some("Your upload couldn't keep up with the stream's bitrate.".into());
            }
            // Numbers for the Live page.
            let (p, at, kbps) = conn.progress.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let drops = h.dropped.load(Ordering::Relaxed);
            let now = Instant::now();
            drop_window.push((now, drops.saturating_sub(last_drops)));
            last_drops = drops;
            drop_window.retain(|(t, _)| now - *t < Duration::from_secs(10));
            let recent: u64 = drop_window.iter().map(|(_, d)| d).sum();
            let lag_ms = (queued * 1000 / fps) as u32;
            let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
            if p.total_size > 0 && conn.connected_at.is_none() {
                conn.connected_at = Some(at);
                if ever_live {
                    drop(st);
                    note(notes, false, format!("Back live on {}.", platform_label(&t.platform)));
                    st = status.lock().unwrap_or_else(|e| e.into_inner());
                } else {
                    crate::log!("[stream] live");
                }
                ever_live = true;
                attempts = 0;
                dropped_at = None;
            }
            if conn.connected_at.is_some() {
                st.state = "live".into();
                st.error = None;
                st.kbps = if at.elapsed() < Duration::from_secs(4) { kbps } else { 0 };
                st.health = health(lag_ms, recent).into();
            }
            st.frames = written;
            st.dropped = drops;
            st.lag_ms = lag_ms;
            drop(st);
            if let Some(why) = broke.take() {
                let tail = conn.tail();
                let why = if why.is_empty() { explain(&tail, &host) } else { why };
                let was_live = conn.connected_at.is_some();
                conn.finish(child, Duration::from_secs(1));
                if stop.load(Ordering::SeqCst) {
                    break 'connect;
                }
                // Never got on air at all: most likely the key or the address.
                if !ever_live && attempts >= 1 {
                    fatal(why);
                    break 'connect;
                }
                let since = *dropped_at.get_or_insert_with(Instant::now);
                if since.elapsed() > RECONNECT_FOR {
                    fatal(format!("couldn't reconnect ({why})"));
                    break 'connect;
                }
                attempts += 1;
                {
                    let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
                    st.state = "reconnecting".into();
                    st.reconnects += u32::from(was_live);
                    st.error = Some(why.clone());
                    st.health = "poor".into();
                    st.kbps = 0;
                }
                if was_live || ever_live {
                    note(notes, true, format!("Stream connection dropped: {why} Reconnecting…"));
                }
                // Wait, throwing away what piles up meanwhile.
                let until = Instant::now() + backoff(attempts);
                while Instant::now() < until && !stop.load(Ordering::SeqCst) {
                    while rx.try_recv().is_ok() {
                        h.queued.fetch_sub(1, Ordering::Relaxed);
                        h.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                continue 'connect;
            }
        }
    }
}

// ---------- Connection test ----------

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub ok: bool,
    pub server: String,
    /// Time to connect, in ms
    pub ms: u32,
    /// The key was tried for real (Twitch's bandwidth test)
    pub key_checked: bool,
    /// Upload the test kept up with, kbit/s
    pub upload_kbps: Option<u32>,
    pub message: String,
}

/// The RTMP handshake (C0+C1, then S0+S1+S2 back): proves an RTMP server answers.
pub fn rtmp_handshake(sock: &mut TcpStream) -> Result<(), String> {
    let _ = sock.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(5)));
    let mut c = vec![0u8; 1537];
    c[0] = 3;
    for (i, b) in c[9..].iter_mut().enumerate() {
        *b = (i * 31 % 251) as u8;
    }
    sock.write_all(&c).map_err(|e| e.to_string())?;
    let mut s = vec![0u8; 1 + 1536 * 2];
    sock.read_exact(&mut s).map_err(|_| "It answered, but not as an RTMP server.".to_string())?;
    if s[0] != 3 {
        return Err("It answered, but not as an RTMP server.".into());
    }
    // C2 echoes S1.
    sock.write_all(&s[1..1537]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Can this PC reach the server? Twitch also checks the key and the upload (its
/// bandwidth test mode, which never shows on the channel). Elsewhere a real publish
/// could start a broadcast, so the key is checked when you go live.
pub fn test(platform: &str, server: &str, key: &str, kbps: u32) -> TestResult {
    let mut r = TestResult::default();
    let (tls, host, port) = match parse_server(server) {
        Ok(x) => x,
        Err(e) => {
            r.message = e;
            return r;
        }
    };
    r.server = host.clone();
    let addrs: Vec<_> = match (host.as_str(), port).to_socket_addrs() {
        Ok(a) => a.collect(),
        Err(_) => {
            r.message = format!("Couldn't find {host}. Check your internet connection and the address.");
            return r;
        }
    };
    let t = Instant::now();
    let mut sock = None;
    for a in &addrs {
        if let Ok(s) = TcpStream::connect_timeout(a, Duration::from_secs(5)) {
            sock = Some(s);
            break;
        }
    }
    let Some(mut sock) = sock else {
        r.message = format!("{host} didn't answer on port {port}. A firewall may be blocking it.");
        return r;
    };
    r.ms = t.elapsed().as_millis() as u32;
    if !tls && let Err(e) = rtmp_handshake(&mut sock) {
        r.message = e;
        return r;
    }
    drop(sock);
    if platform == "twitch" && !key.trim().is_empty() {
        r.key_checked = true;
        match bandwidth_test(&full_url(server, &format!("{}?bandwidthtest=true", key.trim())), key, kbps) {
            Ok(got) => {
                r.upload_kbps = Some(got);
                r.ok = got as f64 >= kbps as f64 * 0.9;
                r.message = if r.ok {
                    format!("Connected in {} ms. Your key works and your upload kept up with {:.1} Mbps.", r.ms, kbps as f64 / 1000.0)
                } else {
                    format!("Your key works, but the upload only managed {:.1} of {:.1} Mbps. Pick a lower bitrate.", got as f64 / 1000.0, kbps as f64 / 1000.0)
                };
            }
            Err(e) => r.message = explain(&e, &host),
        }
        return r;
    }
    r.ok = true;
    r.message = format!(
        "{host} answered in {} ms{}. The key is checked when you go live.",
        r.ms,
        if tls { " (secure connection)" } else { "" }
    );
    r
}

/// Publish 6 s of a test picture at `kbps`; returns the upload rate achieved.
fn bandwidth_test(url: &str, key: &str, kbps: u32) -> Result<u32, String> {
    let k = kbps.to_string();
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-stats_period", "1", "-re"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    a.extend(["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "6"].map(String::from));
    a.extend(crate::encoders::args(
        "h264",
        crate::encoders::Rate::Bitrate { kbps: kbps as u64, max_kbps: kbps as u64, buf_kbps: kbps as u64 },
        crate::encoders::Speed::Live,
        &["-preset", "p4", "-rc", "cbr", "-b:v", &format!("{k}k"), "-maxrate", &format!("{k}k"), "-bufsize", &format!("{k}k")],
    ));
    a.extend(["-g", "60", "-c:a", "aac", "-b:a", "128k", "-f", "flv", url].map(String::from));
    let out = crate::ffmpeg::cmd("ffmpeg").args(&a).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(redact(&String::from_utf8_lossy(&out.stderr), key));
    }
    let mut p = Progress::default();
    let mut rates = Vec::new();
    let mut last: Option<u64> = None;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if parse_progress(line, &mut p) {
            if let Some(b) = last
                && p.total_size > b
            {
                rates.push(((p.total_size - b) * 8 / 1000) as u32);
            }
            last = Some(p.total_size);
        }
    }
    // The steady part (the first second fills buffers).
    rates.sort_unstable();
    Ok(rates.get(rates.len() / 2).copied().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_built_and_read() {
        assert_eq!(ingest("twitch", "ignored"), "rtmps://live.twitch.tv:443/app");
        assert_eq!(ingest("kick", ""), KICK_DEFAULT);
        assert_eq!(ingest("kick", " rtmps://my.kick/app "), "rtmps://my.kick/app");
        assert_eq!(ingest("custom", "rtmp://127.0.0.1/live"), "rtmp://127.0.0.1/live");
        assert_eq!(full_url("rtmp://h/app/", " live_123 "), "rtmp://h/app/live_123");
        assert_eq!(full_url("rtmp://h/app", ""), "rtmp://h/app");
        assert_eq!(parse_server("rtmp://127.0.0.1/live").unwrap(), (false, "127.0.0.1".into(), 1935));
        assert_eq!(parse_server("rtmps://a.rtmps.youtube.com:443/live2").unwrap(), (true, "a.rtmps.youtube.com".into(), 443));
        assert_eq!(parse_server("rtmps://x.net/app").unwrap(), (true, "x.net".into(), 443));
        assert_eq!(parse_server("rtmp://host:1936/app/key").unwrap(), (false, "host".into(), 1936));
        assert!(parse_server("http://twitch.tv").is_err());
        assert!(parse_server("rtmp:///app").is_err());
        assert!(parse_server("rtmp://h:port/app").is_err());
    }

    #[test]
    fn only_codecs_the_service_takes() {
        assert_eq!(codec_for("twitch", "av1"), "h264");
        assert_eq!(codec_for("kick", "hevc"), "h264");
        assert_eq!(codec_for("youtube", "av1"), "av1");
        assert_eq!(codec_for("custom", "hevc"), "hevc");
        assert_eq!(codec_for("youtube", "nonsense"), "h264");
    }

    #[test]
    fn stream_size_keeps_shape_and_never_upscales() {
        assert_eq!(stream_size(1920, 1080, 1920, 1080, 0), (1920, 1080));
        assert_eq!(stream_size(1920, 1080, 1920, 1080, 720), (1280, 720));
        assert_eq!(stream_size(2560, 1440, 2560, 1440, 1080), (1920, 1080));
        assert_eq!(stream_size(1920, 1080, 1920, 1080, 1440), (1920, 1080));
        assert_eq!(stream_size(3440, 1440, 2580, 1080, 1080), (2580, 1080));
        let (w, h) = stream_size(1366, 768, 1366, 768, 720);
        assert_eq!((w % 2, h % 2, h), (0, 0, 720));
        assert_eq!(frame_step(60, 30), 2);
        assert_eq!(frame_step(60, 60), 1);
        assert_eq!(frame_step(144, 60), 1);
        assert_eq!(frame_step(120, 30), 4);
    }

    #[test]
    fn the_key_never_shows_in_messages() {
        let key = "live_123456_SeCrEt";
        let line = "[flv] rtmps://live.twitch.tv:443/app/live_123456_SeCrEt: I/O error";
        let r = redact(line, key);
        assert!(!r.contains("SeCrEt") && r.contains("••••"));
        let t = Target { platform: "twitch".into(), url: full_url("rtmps://x/app", key), key: key.into(), format: Format { codec: "h264", height: 1080, fps: 60, kbps: 6000 } };
        assert!(!format!("{t:?}").contains("SeCrEt"));
        assert!(explain(&r, "live.twitch.tv").contains("dropped"));
        assert!(explain("Server error: NetStream.Publish.BadName", "h").contains("stream key"));
        assert!(explain("Connection refused", "h").contains("refused"));
        assert!(explain("Failed to resolve hostname x", "h").contains("Couldn't find"));
        assert!(explain("Error opening output files: Error number -138 occurred", "h").contains("Couldn't connect to h"));
    }

    #[test]
    fn reconnects_back_off_and_health_reads_the_numbers() {
        assert_eq!(backoff(1), Duration::from_secs(2));
        assert!(backoff(3) > backoff(2));
        assert_eq!(backoff(40), Duration::from_secs(20));
        assert_eq!(health(100, 0), "good");
        assert_eq!(health(1200, 0), "fair");
        assert_eq!(health(100, 3), "fair");
        assert_eq!(health(3000, 0), "poor");
        assert_eq!(health(100, 60), "poor");
        let a = Progress { total_size: 1_000_000, out_time_us: 2_000_000, ..Default::default() };
        let b = Progress { total_size: 1_750_000, out_time_us: 3_000_000, ..Default::default() };
        assert_eq!(send_rate(&a, &b), Some(6000));
        assert_eq!(send_rate(&b, &a), None, "never backwards");
    }

    #[test]
    fn progress_reports_are_read() {
        let mut p = Progress::default();
        let text = "frame=120\nfps=60.00\nbitrate=6012.3kbits/s\ntotal_size=1500000\nout_time_us=2000000\nspeed=1.01x\nprogress=continue\n";
        let mut done = 0;
        for l in text.lines() {
            done += parse_progress(l, &mut p) as u32;
        }
        assert_eq!(done, 1);
        assert_eq!(p, Progress { frame: 120, total_size: 1500000, out_time_us: 2_000_000, speed: 1.01, done: false });
        assert!(parse_progress("progress=end", &mut p) && p.done);
    }

    #[test]
    fn ffmpeg_mixes_every_track_into_one_and_sends_flv() {
        let ring = |c| Arc::new(Mutex::new(AudioRing::new_for_test(48000, c, Instant::now(), 5)));
        let mk = |tracks| RunInfo { fps: 60, width: 1920, height: 1080, raw_format: "h264", start: Instant::now(), tracks };
        let a = ffmpeg_args(&mk(vec![("Desktop audio", ring(2)), ("Microphone", ring(1))]), &[5000, 5001], "rtmp://h/app/k");
        let s = a.join(" ");
        assert!(s.contains("-f h264 -framerate 60 -i pipe:0"));
        assert!(s.contains("tcp://127.0.0.1:5000") && s.contains("tcp://127.0.0.1:5001"));
        assert!(s.contains("amix=inputs=2"));
        assert!(s.contains("-c:v copy") && s.contains("-c:a aac"));
        assert!(s.ends_with("-f flv rtmp://h/app/k"));
        let none = ffmpeg_args(&mk(vec![]), &[], "rtmp://h/app/k").join(" ");
        assert!(none.contains("anullsrc") && !none.contains("amix"));
    }

    /// A tiny RTMP server that only does the handshake: the test passes against it,
    /// and fails against something that isn't RTMP.
    #[test]
    fn connection_test_does_the_rtmp_handshake() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut c = vec![0u8; 1537];
            s.read_exact(&mut c).unwrap();
            let mut reply = vec![3u8];
            reply.extend(vec![7u8; 1536]);
            reply.extend_from_slice(&c[1..]);
            s.write_all(&reply).unwrap();
            let mut c2 = vec![0u8; 1536];
            let _ = s.read_exact(&mut c2);
        });
        let r = test("custom", &format!("rtmp://127.0.0.1:{port}/live"), "", 6000);
        assert!(r.ok, "{}", r.message);
        assert!(!r.key_checked);

        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
        });
        let r = test("custom", &format!("rtmp://127.0.0.1:{port}/live"), "", 6000);
        assert!(!r.ok);
        assert!(test("custom", "ftp://x", "", 6000).message.contains("rtmp://"));
    }


    /// `secs` of 30 fps H.264 (keyframe every second) split into frames, as the capture
    /// thread hands them over. None without FFmpeg's h264_nvenc (no NVIDIA GPU).
    fn h264_frames(dir: &std::path::Path, secs: u32) -> Option<Vec<(bool, Vec<u8>)>> {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return None;
        }
        let _ = std::fs::create_dir_all(dir);
        let raw = dir.join("in.h264");
        let made = crate::ffmpeg::cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30", "-t", &secs.to_string()])
            .args(["-c:v", "h264_nvenc", "-g", "30", "-bf", "0", "-b:v", "1500k", "-f", "h264"])
            .arg(&raw)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            println!("no h264_nvenc here: skipped");
            return None;
        }
        let data = std::fs::read(&raw).unwrap();
        // Split the Annex B stream into frames at each frame's first slice.
        let mut frames: Vec<(bool, Vec<u8>)> = Vec::new();
        let mut i = 0;
        let mut cur: Vec<u8> = Vec::new();
        let mut cur_key = false;
        let mut has_slice = false;
        while i + 4 < data.len() {
            let sc = if data[i..].starts_with(&[0, 0, 0, 1]) { 4 } else if data[i..].starts_with(&[0, 0, 1]) { 3 } else { 0 };
            if sc > 0 {
                let t = data[i + sc] & 0x1f;
                let first_mb = data.get(i + sc + 1).is_some_and(|b| b & 0x80 != 0);
                let starts_frame = matches!(t, 7 | 9) || ((t == 1 || t == 5) && first_mb && has_slice);
                if starts_frame && has_slice {
                    frames.push((cur_key, std::mem::take(&mut cur)));
                    cur_key = false;
                    has_slice = false;
                }
                if t == 5 || t == 7 {
                    cur_key = true;
                }
                if t == 1 || t == 5 {
                    has_slice = true;
                }
                cur.extend_from_slice(&data[i..i + sc]);
                i += sc;
                continue;
            }
            cur.push(data[i]);
            i += 1;
        }
        cur.extend_from_slice(&data[i..]);
        frames.push((cur_key, cur));
        assert!(frames.len() as u32 >= secs * 30 - 5, "split into {} frames", frames.len());
        Some(frames)
    }

    /// A local RTMP server: FFmpeg listening on `port`, saving what arrives to `out`.
    fn rtmp_server(port: u16, out: &std::path::Path) -> Child {
        let c = crate::ffmpeg::cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-listen", "1", "-timeout", "30", "-f", "flv", "-i"])
            .arg(format!("rtmp://127.0.0.1:{port}/live/testkey"))
            .args(["-c", "copy"])
            .arg(out)
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        thread::sleep(Duration::from_millis(800));
        c
    }

    fn wait_exit(c: &mut Child, secs: u64) {
        let end = Instant::now() + Duration::from_secs(secs);
        while c.try_wait().ok().flatten().is_none() && Instant::now() < end {
            thread::sleep(Duration::from_millis(100));
        }
        let _ = c.kill();
    }

    /// Plays frames into the hub in real time with their sound, as capture would.
    struct Player {
        t0: Instant,
        desk: Arc<Mutex<AudioRing>>,
        mic: Arc<Mutex<AudioRing>>,
        pushed: usize,
        run: u64,
    }

    impl Player {
        fn start() -> Player {
            let t0 = Instant::now();
            let desk = Arc::new(Mutex::new(AudioRing::new_for_test(48000, 2, t0, 30)));
            let mic = Arc::new(Mutex::new(AudioRing::new_for_test(48000, 1, t0, 30)));
            let run = hub().begin_run(RunInfo {
                fps: 30,
                width: 640,
                height: 360,
                raw_format: "h264",
                start: t0,
                tracks: vec![("Desktop audio", desk.clone()), ("Microphone", mic.clone())],
            });
            Player { t0, desk, mic, pushed: 0, run }
        }
        /// Frame `n`, at its time: a tone on the desktop track, the mic silent.
        fn play(&mut self, n: usize, (key, f): &(bool, Vec<u8>)) {
            let due = self.t0 + Duration::from_secs_f64(n as f64 / 30.0);
            while Instant::now() < due {
                thread::sleep(Duration::from_millis(2));
            }
            let want = ((Instant::now() - self.t0).as_secs_f64() * 48000.0) as usize;
            if want > self.pushed {
                let k = want - self.pushed;
                let p = self.pushed;
                let tone: Vec<f32> = (0..k)
                    .flat_map(|j| {
                        let v = ((p + j) as f32 * 440.0 * std::f32::consts::TAU / 48000.0).sin() * 0.3;
                        [v, v]
                    })
                    .collect();
                self.desk.lock().unwrap_or_else(|e| e.into_inner()).push_for_test(&tone);
                self.mic.lock().unwrap_or_else(|e| e.into_inner()).push_for_test(&vec![0.0; k]);
                self.pushed = want;
            }
            hub().send_video(self.run, n as u64, *key, f.clone());
        }
    }

    fn local_target(port: u16) -> Target {
        Target {
            platform: "custom".into(),
            url: full_url(&format!("rtmp://127.0.0.1:{port}/live"), "testkey"),
            key: "testkey".into(),
            format: Format { codec: "h264", height: 0, fps: 30, kbps: 1500 },
        }
    }

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    /// The whole sending side against a real RTMP server (FFmpeg listening locally):
    /// H.264 frames and two sound tracks go in, an FLV with video and sound comes out.
    /// Needs FFmpeg and an NVIDIA GPU (the frames are made with h264_nvenc).
    #[test]
    fn streams_to_a_local_rtmp_server() {
        let dir = std::env::temp_dir().join(format!("hindsight-stream-test-{}", std::process::id()));
        let Some(frames) = h264_frames(&dir, 6) else { return };
        let port = free_port();
        let got = dir.join("got.flv");
        let mut server = rtmp_server(port, &got);

        let streamer = Streamer::new();
        streamer.start(local_target(port)).unwrap();
        assert!(hub().wanted().is_some(), "capture is asked for stream frames");
        let mut player = Player::start();
        for (n, f) in frames.iter().enumerate() {
            player.play(n, f);
            // Mid-stream: on air, with live numbers (not only once it ends).
            if n == 120 {
                let st = streamer.status();
                println!("at 4 s: {st:?}");
                assert_eq!(st.state, "live", "{:?}", st.error);
                assert!(st.kbps > 500, "upload rate shows while live: {}", st.kbps);
                assert_eq!(st.health, "good");
            }
        }
        let st = streamer.status();
        println!("status: {st:?}");
        assert_eq!(st.state, "live", "{:?}", st.error);
        assert_eq!(st.dropped, 0);
        streamer.stop();
        assert_eq!(streamer.status().state, "off");
        assert!(hub().wanted().is_none(), "capture stops encoding for the stream");
        wait_exit(&mut server, 10);
        let p = crate::library::probe(&got.to_string_lossy()).expect("the server saved the stream");
        println!("received: {:.2}s {} audio tracks {}", p.duration, p.codec, p.audio_tracks);
        assert_eq!(p.codec, "h264");
        assert_eq!(p.audio_tracks, 1, "one mixed sound track");
        assert!((4.0..=7.0).contains(&p.duration), "received {:.2}s", p.duration);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The server goes away mid-stream and comes back: the stream says so, retries,
    /// and is live again on its own, with a notice each way.
    #[test]
    fn reconnects_after_the_connection_drops() {
        let dir = std::env::temp_dir().join(format!("hindsight-stream-reconnect-{}", std::process::id()));
        let Some(frames) = h264_frames(&dir, 14) else { return };
        let port = free_port();
        let mut first = rtmp_server(port, &dir.join("first.flv"));
        let streamer = Streamer::new();
        streamer.start(local_target(port)).unwrap();
        let mut player = Player::start();
        let mut second: Option<Child> = None;
        let mut saw_reconnecting = false;
        for (n, f) in frames.iter().enumerate() {
            player.play(n, f);
            match n {
                // 3 s in: the connection drops.
                90 => {
                    assert_eq!(streamer.status().state, "live");
                    let _ = first.kill();
                }
                // The server is back 2 s later.
                150 => second = Some(rtmp_server(port, &dir.join("second.flv"))),
                _ => {}
            }
            saw_reconnecting |= streamer.status().state == "reconnecting";
        }
        let st = streamer.status();
        println!("after the drop: {st:?}");
        assert!(saw_reconnecting, "showed that it was reconnecting");
        assert_eq!(st.state, "live", "live again: {:?}", st.error);
        assert_eq!(st.reconnects, 1);
        let notices = streamer.take_notices();
        println!("notices: {notices:?}");
        assert!(notices.iter().any(|(err, t)| *err && t.contains("dropped")), "a notice that it dropped");
        assert!(notices.iter().any(|(err, t)| !*err && t.contains("Back live")), "a notice that it's back");
        streamer.stop();
        let mut second = second.unwrap();
        wait_exit(&mut second, 10);
        let p = crate::library::probe(&dir.join("second.flv").to_string_lossy()).expect("the second server got the stream");
        println!("after reconnecting: {:.2}s", p.duration);
        assert!(p.duration > 4.0, "the stream carried on: {:.2}s", p.duration);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A server that never accepts (wrong address): the stream ends with a reason
    /// instead of retrying for ever, and capture is no longer asked for frames.
    #[test]
    fn a_server_that_never_answers_ends_the_stream() {
        let dir = std::env::temp_dir().join(format!("hindsight-stream-noserver-{}", std::process::id()));
        let Some(frames) = h264_frames(&dir, 2) else { return };
        let port = free_port(); // nothing listens here
        let streamer = Streamer::new();
        streamer.start(local_target(port)).unwrap();
        let t0 = Instant::now();
        let mut player = Player::start();
        let mut n = 0;
        while streamer.status().state != "error" && t0.elapsed() < Duration::from_secs(20) {
            player.play(n, &frames[n % frames.len()]);
            n += 1;
        }
        let _ = std::fs::remove_dir_all(&dir);
        let st = streamer.status();
        println!("{st:?}");
        assert_eq!(st.state, "error");
        assert!(st.error.as_deref().is_some_and(|e| e.contains("refused") || e.contains("connect")), "{:?}", st.error);
        assert!(hub().wanted().is_none());
        streamer.stop();
        assert_eq!(streamer.status().state, "error", "the reason stays shown");
    }
}
