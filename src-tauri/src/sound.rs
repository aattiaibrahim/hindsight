//! Short confirmation sounds (like Medal's): one of SOUNDS when a clip or recording
//! is saved (you pick it in Settings), a falling two-note one when saving fails.
//!
//! The built-in sounds are generated in memory (no asset files). Your own (Settings →
//! Sound → Upload your own…) are cut to at most 2 seconds and kept as WAVs in the
//! app's "sounds" folder. All play with PlaySound, asynchronously, from one player
//! thread, so they never delay a save and quick repeats each play.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, mpsc};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FLAGS, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

const RATE: u32 = 48_000;

/// A 16-bit mono WAV of the given notes (Hz, milliseconds), each with a soft
/// attack and decay so it doesn't click.
fn wav(notes: &[(f32, u32)], volume: f32) -> Vec<u8> {
    let mut samples: Vec<i16> = Vec::new();
    for &(hz, ms) in notes {
        let n = (RATE * ms / 1000) as usize;
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let attack = (i as f32 / (RATE as f32 * 0.004)).min(1.0);
            let decay = (-(t * 1000.0 / ms as f32) * 3.0).exp();
            // A little second harmonic makes it sound like a bell, not a beep.
            let s = (std::f32::consts::TAU * hz * t).sin() + 0.25 * (std::f32::consts::TAU * hz * 2.0 * t).sin();
            samples.push((s / 1.25 * attack * decay * volume * i16::MAX as f32) as i16);
        }
    }
    pcm_wav(&samples)
}

fn pcm_wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes()); // bytes per second
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// The saved sounds to pick from: (id, name in Settings). The first one Hindsight
/// came with is "chime"; new installs get "warp".
pub const SOUNDS: [(&str, &str); 12] = [
    ("warp", "Warp blink"),
    ("chime", "Chime"),
    ("pop", "Bubble pop"),
    ("shutter", "Shutter"),
    ("rise", "Three-note rise"),
    ("glass", "Glass ding"),
    ("marimba", "Marimba"),
    ("whoosh", "Whoosh in"),
    ("sparkle", "Sparkle"),
    ("lockin", "Lock-in"),
    ("pluck", "Pluck"),
    ("blip", "Game blip"),
];
pub const DEFAULT: &str = "warp";

/// The original chime, exactly as it always was.
fn chime_wav() -> Vec<u8> {
    wav(&[(1046.5, 70), (1568.0, 140)], 0.22) // C6 → G6
}

/// Builds a sound out of tones, bells, noise and plucked strings laid over each other.
struct Mix(Vec<f32>);

#[derive(Clone, Copy)]
struct Tone {
    /// A square wave (retro) instead of a sine
    square: bool,
    /// How loud the octave above is, next to the note
    octave: f32,
    vol: f32,
    /// How fast it dies away: higher is shorter
    decay: f32,
    /// Slides to this pitch (Hz) over its length
    to: Option<f32>,
}
const SOFT: Tone = Tone { square: false, octave: 0.25, vol: 1.0, decay: 3.0, to: None };

/// Rises in 4 ms, then dies away over about `len / decay`, so nothing clicks.
fn envelope(t: f32, len: f32, decay: f32) -> f32 {
    if t < 0.004 { t / 0.004 } else { (-(t - 0.004) / (len / decay)).exp() }
}

impl Mix {
    fn new() -> Self {
        Mix(vec![0.0; RATE as usize])
    }
    fn at(&mut self, i: usize, v: f32) {
        if let Some(s) = self.0.get_mut(i) {
            *s += v;
        }
    }
    fn tone(&mut self, start: f32, hz: f32, len: f32, o: Tone) {
        let (n, s0) = ((len * 1.6 * RATE as f32) as usize, (start * RATE as f32) as usize);
        let mut phase = 0.0f32;
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let f = match o.to {
                Some(to) => hz * (to / hz).powf((t / len).min(1.0)),
                None => hz,
            };
            phase += f / RATE as f32;
            let w = |p: f32| {
                let s = (std::f32::consts::TAU * p).sin();
                if o.square { s.signum() } else { s }
            };
            let v = w(phase) + o.octave * w(phase * 2.0);
            self.at(s0 + i, v * o.vol * envelope(t, len, o.decay));
        }
    }
    /// A bell's partials (not whole multiples), the higher ones dying away sooner.
    fn bell(&mut self, start: f32, hz: f32, len: f32) {
        for (m, a) in [(1.0, 1.0), (2.76, 0.35), (5.4, 0.15), (8.9, 0.06)] {
            let l = if m > 1.0 { len / (m / 1.6) } else { len };
            self.tone(start, hz * m, l, Tone { octave: 0.0, vol: a, decay: 4.0, ..SOFT });
        }
    }
    /// Noise through a band-pass filter (sliding from `hz` to `to`): clicks and swooshes.
    fn noise(&mut self, start: f32, len: f32, hz: f32, to: Option<f32>, q: f32, vol: f32) {
        self.filtered(start, len, hz, to, q, vol, false);
    }
    /// The same, swelling up over `len` and stopping sharply: air rushing in.
    fn rush(&mut self, start: f32, len: f32, hz: f32, to: f32, q: f32, vol: f32) {
        self.filtered(start, len, hz, Some(to), q, vol, true);
    }
    #[allow(clippy::too_many_arguments)]
    fn filtered(&mut self, start: f32, len: f32, hz: f32, to: Option<f32>, q: f32, vol: f32, swell: bool) {
        let (n, s0) = ((len * 1.6 * RATE as f32) as usize, (start * RATE as f32) as usize);
        let mut seed = 0x9E37_79B9u32;
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0, 0.0, 0.0);
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let x = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let f = to.map_or(hz, |to| hz * (to / hz).powf((t / len).min(1.0)));
            // A band-pass biquad (RBJ's cookbook), 0 dB at its middle.
            let w = std::f32::consts::TAU * f / RATE as f32;
            let alpha = w.sin() / (2.0 * q);
            let a0 = 1.0 + alpha;
            let y = (alpha * x - alpha * x2 + 2.0 * w.cos() * y1 - (1.0 - alpha) * y2) / a0;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            let env = if swell {
                if t < len { (t / len).powi(2) } else { (1.0 - (t - len) / 0.006).max(0.0) }
            } else {
                envelope(t, len, 4.0)
            };
            self.at(s0 + i, y * vol * env);
        }
    }
    /// A plucked string (Karplus-Strong): noise in a loop that softens each time round.
    fn pluck(&mut self, start: f32, hz: f32, len: f32) {
        let (n, s0) = ((len * RATE as f32) as usize, (start * RATE as f32) as usize);
        let p = (RATE as f32 / hz).round() as usize;
        let mut seed = 0x1234_5677u32;
        let mut buf: Vec<f32> = (0..p)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as f32 / u32::MAX as f32 * 2.0 - 1.0
            })
            .collect();
        for i in 0..n {
            let j = i % p;
            let v = buf[j];
            buf[j] = 0.5 * (v + buf[(j + 1) % p]) * 0.996;
            // Faded out over its last 30 ms instead of cut off.
            let fade = ((n - i) as f32 / (0.03 * RATE as f32)).min(1.0);
            self.at(s0 + i, v * 1.3 * fade);
        }
    }
    /// As a WAV, as loud at its peak as the chime, and no longer than it lasts.
    fn wav(self) -> Vec<u8> {
        let mut s = self.0;
        let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
        // The tail too quiet to hear goes.
        while s.len() > 1 && s.last().is_some_and(|v| v.abs() < peak * 0.003) {
            s.pop();
        }
        let k = 0.22 * i16::MAX as f32 / peak;
        pcm_wav(&s.iter().map(|v| (v * k) as i16).collect::<Vec<_>>())
    }
}

fn made(kind: &str) -> Vec<u8> {
    let mut m = Mix::new();
    match kind {
        "warp" => {
            // Air pulled inward, rising and brightening, then it lands: a low thump,
            // a crack and a bright ping that slides down.
            m.rush(0.0, 0.17, 700.0, 5200.0, 1.3, 1.2);
            m.tone(0.17, 190.0, 0.12, Tone { octave: 0.0, vol: 1.5, to: Some(70.0), ..SOFT });
            m.noise(0.17, 0.035, 7000.0, None, 1.0, 0.8);
            m.tone(0.17, 2349.3, 0.24, Tone { octave: 0.3, vol: 0.5, decay: 4.0, to: Some(1760.0), ..SOFT });
        }
        "pop" => m.tone(0.0, 520.0, 0.09, Tone { octave: 0.0, decay: 2.5, to: Some(1100.0), ..SOFT }),
        "shutter" => {
            m.noise(0.0, 0.035, 4200.0, None, 0.8, 1.4);
            m.noise(0.07, 0.05, 2600.0, None, 0.8, 1.1);
        }
        "rise" => {
            m.tone(0.0, 1046.5, 0.06, SOFT); // C6, E6, G6
            m.tone(0.06, 1318.5, 0.06, SOFT);
            m.tone(0.12, 1568.0, 0.18, SOFT);
        }
        "glass" => m.bell(0.0, 1318.5, 0.5),
        "marimba" => {
            for (hz, at) in [(784.0, 0.0), (1046.5, 0.09)] {
                m.tone(at, hz, 0.16, Tone { octave: 0.0, decay: 5.0, ..SOFT });
                m.tone(at, hz * 4.0, 0.05, Tone { octave: 0.0, vol: 0.25, decay: 5.0, ..SOFT });
            }
        }
        "whoosh" => {
            m.noise(0.0, 0.2, 500.0, Some(4000.0), 2.0, 0.9);
            m.tone(0.17, 1568.0, 0.12, Tone { vol: 0.7, ..SOFT });
        }
        "sparkle" => {
            for (i, hz) in [2093.0, 1568.0, 1318.5, 2093.0].into_iter().enumerate() {
                m.tone(i as f32 * 0.05, hz, 0.12, Tone { octave: 0.15, vol: 0.7, decay: 4.0, ..SOFT });
            }
        }
        "lockin" => {
            m.tone(0.0, 140.0, 0.14, Tone { octave: 0.0, vol: 2.2, to: Some(60.0), ..SOFT });
            m.noise(0.06, 0.03, 6000.0, None, 1.5, 0.9);
        }
        "pluck" => {
            m.pluck(0.0, 587.3, 0.35);
            m.pluck(0.08, 880.0, 0.45);
        }
        "blip" => {
            m.tone(0.0, 880.0, 0.06, Tone { square: true, octave: 0.0, vol: 0.35, decay: 2.0, ..SOFT });
            m.tone(0.06, 1760.0, 0.1, Tone { square: true, octave: 0.0, vol: 0.35, decay: 2.5, ..SOFT });
        }
        _ => return chime_wav(),
    }
    m.wav()
}

/// Each sound is made once, the first time it plays, and kept: PlaySound reads it
/// while it plays, after the call returns.
fn saved_wav(kind: &str) -> &'static [u8] {
    static MADE: std::sync::Mutex<Vec<(String, &'static [u8])>> = std::sync::Mutex::new(Vec::new());
    let kind = if SOUNDS.iter().any(|(id, _)| *id == kind) { kind } else { DEFAULT };
    let mut m = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, w)) = m.iter().find(|(k, _)| k == kind) {
        return w;
    }
    let w: &'static [u8] = Box::leak(made(kind).into_boxed_slice());
    m.push((kind.to_string(), w));
    w
}

fn failed_wav() -> &'static [u8] {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    W.get_or_init(|| wav(&[(392.0, 110), (261.6, 180)], 0.22)) // G4 → C4
}

/// A sound to play: one of ours, or a WAV read from a file.
enum Wav {
    Ours(&'static [u8]),
    Owned(Vec<u8>),
}

impl Wav {
    fn bytes(&self) -> &[u8] {
        match self {
            Wav::Ours(b) => b,
            Wav::Owned(b) => b,
        }
    }
}

/// One thread plays everything, newest first: PlaySound called from several threads
/// at once (quick clicks on Play) sometimes lost a sound. Each sound first stops the
/// one playing, so its buffer can go, and only the latest waiting one plays.
fn play(w: Wav) {
    static TX: OnceLock<Mutex<mpsc::Sender<Wav>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Wav>();
        let _ = std::thread::Builder::new().name("sound".into()).spawn(move || {
            let mut playing: Option<Wav> = None;
            while let Ok(mut next) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    next = newer;
                }
                // SND_MEMORY + SND_ASYNC reads the buffer while it plays: stop first
                // (that waits for it), and only then let the old buffer go.
                unsafe {
                    let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
                }
                let w = playing.insert(next);
                unsafe {
                    let _ = PlaySoundW(PCWSTR(w.bytes().as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
                }
            }
        });
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(w);
}

/// The saved sound picked in Settings (`kind`: one of SOUNDS, or "custom:name").
pub fn saved(kind: &str) {
    if let Some(b) = custom_path(kind).and_then(|p| std::fs::read(p).ok()).filter(|b| b.len() > 44 && &b[0..4] == b"RIFF") {
        return play(Wav::Owned(b));
    }
    play(Wav::Ours(saved_wav(kind)));
}

pub fn failed() {
    play(Wav::Ours(failed_wav()));
}

// ---------- your own sounds ----------

/// The longest your own sound can be, like Discord's soundboard.
pub const MAX_OWN_S: f64 = 2.0;
const OWN: &str = "custom:";
static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where your own sounds are kept (the app's data folder\sounds), once, at start.
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// Its file, for "custom:name" (a plain name only: no folders).
fn custom_path(kind: &str) -> Option<PathBuf> {
    let name = kind.strip_prefix(OWN)?;
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.contains("..") {
        return None;
    }
    Some(DIR.get()?.join(format!("{name}.wav")))
}

/// Your own sounds: ("custom:name", name), A–Z.
pub fn own_sounds() -> Vec<(String, String)> {
    let Some(dir) = DIR.get() else { return Vec::new() };
    let mut v: Vec<(String, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))).then(|| p.file_stem().map(|s| s.to_string_lossy().into_owned())).flatten()
        })
        .map(|n| (format!("{OWN}{n}"), n))
        .collect();
    v.sort_by_key(|(_, n)| n.to_lowercase());
    v
}

/// A file's sound as 16-bit mono at `rate`, from `start` (s) for `len` (s) or to its end
/// (up to 10 minutes). Any file ffmpeg reads: MP3, WAV, OGG, a video's sound...
fn decode(path: &Path, start: f64, len: Option<f64>, rate: u32) -> Result<Vec<i16>, String> {
    use crate::ffmpeg::OutputTied;
    let mut c = crate::ffmpeg::cmd("ffmpeg");
    c.args(["-v", "error", "-nostdin"]);
    if start > 0.0 {
        c.args(["-ss", &format!("{start:.3}")]);
    }
    c.args(["-t", &format!("{:.3}", len.unwrap_or(600.0))]);
    c.arg("-i").arg(path);
    c.args(["-vn", "-ac", "1", "-ar", &rate.to_string(), "-f", "s16le", "-"]);
    let o = c.output_tied().map_err(|e| e.to_string())?;
    if !o.status.success() {
        let err = String::from_utf8_lossy(&o.stderr);
        return Err(if err.contains("does not contain any stream") || err.contains("Output file") && err.contains("does not contain") {
            "That file has no sound.".into()
        } else {
            format!("Couldn't read that file's sound. {}", err.lines().last().unwrap_or_default())
        });
    }
    Ok(o.stdout.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

/// A file's length (s) and how loud it is along the way, for the trimmer (0..1, up to 240 bars).
pub fn peaks(path: &Path) -> Result<(f64, Vec<f32>), String> {
    const R: u32 = 4000;
    let s = decode(path, 0.0, None, R)?;
    if s.is_empty() {
        return Err("That file has no sound.".into());
    }
    let bars = 240.min(s.len());
    let per = s.len().div_ceil(bars);
    let mut v: Vec<f32> = s.chunks(per).map(|c| c.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0) as f32).collect();
    let top = v.iter().cloned().fold(1.0f32, f32::max);
    v.iter_mut().for_each(|x| *x /= top);
    Ok((s.len() as f64 / R as f64, v))
}

/// `len` seconds (2 at most) of a file from `start`, as a WAV: faded in and out so it
/// doesn't click, at `volume` (0..1; 0.5 is as loud as the built-in sounds).
pub fn cut(path: &Path, start: f64, len: f64, volume: f64) -> Result<Vec<u8>, String> {
    let len = len.clamp(0.05, MAX_OWN_S);
    let s = decode(path, start.max(0.0), Some(len), RATE)?;
    let n = s.len().min((MAX_OWN_S * RATE as f64) as usize);
    if n < (RATE / 50) as usize {
        return Err("There's no sound there. Pick another part.".into());
    }
    let peak = s[..n].iter().map(|x| x.unsigned_abs()).max().unwrap_or(0).max(1) as f64;
    if peak < 40.0 {
        return Err("That part is silent. Pick another part.".into());
    }
    let k = 0.44 * volume.clamp(0.0, 1.0) * i16::MAX as f64 / peak;
    let (fin, fout) = ((0.005 * RATE as f64) as usize, (0.03 * RATE as f64) as usize);
    let out: Vec<i16> = (0..n)
        .map(|i| {
            let f = ((i as f64 / fin as f64).min(1.0)).min(((n - i) as f64 / fout as f64).min(1.0));
            (s[i] as f64 * k * f).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16
        })
        .collect();
    Ok(pcm_wav(&out))
}

/// Hear a part before keeping it.
pub fn preview_cut(path: &Path, start: f64, len: f64, volume: f64) -> Result<(), String> {
    play(Wav::Owned(cut(path, start, len, volume)?));
    Ok(())
}

/// A name a file can have: letters, digits, spaces, dashes and underscores, 40 at most.
fn own_name(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let n: String = stem.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(40).collect();
    let n = n.trim().to_string();
    if n.is_empty() { "My sound".into() } else { n }
}

/// Keep a part of a file as your own sound; its "custom:name", for Settings.
pub fn add_own(path: &Path, start: f64, len: f64, volume: f64) -> Result<String, String> {
    let wav = cut(path, start, len, volume)?;
    let dir = DIR.get().ok_or("Hindsight isn't ready yet. Try again in a moment.")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let base = own_name(path);
    let name = (1..1000).map(|i| if i == 1 { base.clone() } else { format!("{base} {i}") }).find(|n| !dir.join(format!("{n}.wav")).exists()).ok_or("Too many sounds with that name.")?;
    std::fs::write(dir.join(format!("{name}.wav")), wav).map_err(|e| e.to_string())?;
    Ok(format!("{OWN}{name}"))
}

/// Delete one of your own sounds.
pub fn remove_own(kind: &str) -> Result<(), String> {
    let p = custom_path(kind).ok_or("That isn't one of your sounds.")?;
    match std::fs::remove_file(&p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Makes a file, cuts it with ffmpeg and keeps it; never plays anything.
    #[test]
    fn your_own_sound_is_two_seconds_at_most() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("hindsight-own-sound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.join("sounds"));
        // 3 s of a quiet tone, then 1 s of silence.
        let mut samples: Vec<i16> = (0..RATE * 3).map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 3000.0) as i16).collect();
        samples.extend(std::iter::repeat_n(0i16, RATE as usize));
        let src = d.join("My Ace! (final).wav");
        std::fs::write(&src, pcm_wav(&samples)).unwrap();
        let (len, bars) = peaks(&src).unwrap();
        assert!((len - 4.0).abs() < 0.05 && !bars.is_empty() && bars.iter().all(|b| (0.0..=1.0).contains(b)), "{len}");
        // Asked for 3 s: 2 s it is, louder than the file was, faded at both ends.
        let w = cut(&src, 0.5, 3.0, 0.5).unwrap();
        let n = (w.len() - 44) / 2;
        assert!(n <= (MAX_OWN_S * RATE as f64) as usize && n > RATE as usize, "{n}");
        let s: Vec<i16> = w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let peak = s.iter().map(|x| x.unsigned_abs()).max().unwrap();
        assert!((7000..7500).contains(&peak), "peak {peak}: 0.22 of full, like the built-in ones");
        assert!(s[0].unsigned_abs() < 200 && s[n - 1].unsigned_abs() < 200, "no click at the ends");
        assert!(cut(&src, 3.2, 0.5, 0.5).is_err(), "the silent end can't be a sound");
        // Kept under a plain name; a second one gets a number; removing one leaves the other.
        let a = add_own(&src, 0.0, 2.0, 0.5).unwrap();
        let b = add_own(&src, 1.0, 1.0, 0.5).unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("custom:My Ace final", "custom:My Ace final 2"));
        assert_eq!(own_sounds().iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), [a.as_str(), b.as_str()]);
        assert!(custom_path("custom:../x").is_none() && custom_path("custom:a\\b").is_none() && custom_path("chime").is_none());
        remove_own(&a).unwrap();
        assert_eq!(own_sounds().len(), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    // Builds the sounds only; never plays them (tests must stay silent).
    #[test]
    fn sounds_are_valid_short_wavs() {
        let all: Vec<&[u8]> = SOUNDS.iter().map(|(k, _)| saved_wav(k)).chain([failed_wav()]).collect();
        for (i, w) in all.into_iter().enumerate() {
            assert_eq!(&w[0..4], b"RIFF");
            assert_eq!(&w[8..16], b"WAVEfmt ");
            let data_len = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
            assert_eq!(w.len(), 44 + data_len);
            let secs = data_len as f32 / (RATE as f32 * 2.0);
            assert!(secs > 0.05 && secs < 1.0, "sound {i}: {secs} s");
            let peak = w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
            assert!(peak > 2000 && peak < i16::MAX as u16 / 3, "sound {i}: peak {peak}");
        }
        assert_eq!(saved_wav("chime"), &chime_wav()[..], "the original chime is unchanged");
        assert_eq!(saved_wav("no such sound"), saved_wav(DEFAULT));
        assert_eq!(saved_wav("custom:gone"), saved_wav(DEFAULT), "a removed own sound falls back to the default");
        assert!(SOUNDS.iter().any(|(k, _)| *k == DEFAULT));
        // Settings offers the same ones, by the same names.
        let api = include_str!("../../src/api.ts");
        let line = api.lines().find(|l| l.starts_with("export const SAVE_SOUNDS")).expect("SAVE_SOUNDS");
        let listed: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        let ours: Vec<&str> = SOUNDS.iter().flat_map(|(k, n)| [*k, *n]).collect();
        assert_eq!(listed, ours);
    }
}
