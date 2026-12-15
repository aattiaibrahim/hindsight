//! Short confirmation sounds (like Medal's): one of SOUNDS when a clip or recording
//! is saved (you pick it in Settings), a falling two-note one when saving fails.
//!
//! The sounds are generated in memory (no asset files) and played with
//! PlaySound, asynchronously, so they never delay a save.

use std::sync::OnceLock;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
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
/// came with is "chime"; new installs, and everyone who never picked, get "rise".
pub const SOUNDS: [(&str, &str); 11] = [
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
pub const DEFAULT: &str = "rise";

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
            self.at(s0 + i, y * vol * envelope(t, len, 4.0));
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

fn play(bytes: &'static [u8]) {
    // SND_MEMORY + SND_ASYNC needs the buffer to outlive playback: it's static.
    unsafe {
        let _ = PlaySoundW(PCWSTR(bytes.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// The saved sound picked in Settings (`kind`, one of SOUNDS).
pub fn saved(kind: &str) {
    play(saved_wav(kind));
}

pub fn failed() {
    play(failed_wav());
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(SOUNDS.iter().any(|(k, _)| *k == DEFAULT));
        // Settings offers the same ones, by the same names.
        let api = include_str!("../../src/api.ts");
        let line = api.lines().find(|l| l.starts_with("export const SAVE_SOUNDS")).expect("SAVE_SOUNDS");
        let listed: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        let ours: Vec<&str> = SOUNDS.iter().flat_map(|(k, n)| [*k, *n]).collect();
        assert_eq!(listed, ours);
    }
}
