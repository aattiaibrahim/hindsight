//! A song's steady beat, for Montage's cuts on the beat: how fast it goes, where
//! the beats fall and which beat starts each bar (of four).
//!
//! The song is decoded at 4 kHz (drums and bass are all that's needed), turned into
//! "how much louder did it just get" every 10 ms, and the beat is the evenly spaced
//! comb that lines up with the most of those jumps.

use serde::Serialize;

/// Sample rate the song is decoded at.
const RATE: u32 = 4000;
/// Onset frames a second (10 ms each).
const FPS: f64 = 100.0;
/// The tempos looked at.
const MIN_BPM: f64 = 60.0;
const MAX_BPM: f64 = 190.0;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tempo {
    /// Beats a minute
    pub bpm: f64,
    /// The first beat, in seconds from the song's start (under one beat)
    pub first: f64,
    /// Which beat starts a bar: 0 = the first beat, 1 = the second, ... (0-3)
    pub bar_beat: u32,
    /// How clearly the beat stands out: the comb's score over its average across
    /// positions. A steady drum beat scores 3 and up; noise or speech under 2.
    pub confidence: f64,
}

/// The beat of the song at `path` (its first audio track). None: too short or silent.
pub fn of_file(path: &str) -> Result<Option<Tempo>, String> {
    Ok(of_samples(&crate::audio_edit::samples(path, 0, RATE)?, RATE))
}

/// Onset strength every 10 ms: how much the loudness rose (log energy, rises only).
fn onsets(samples: &[i16], rate: u32) -> Vec<f64> {
    let hop = ((rate as f64) / FPS).round().max(1.0) as usize;
    let energy: Vec<f64> = samples
        .chunks(hop)
        .map(|c| {
            let sum: f64 = c.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum();
            (sum / c.len() as f64 + 1e-10).ln()
        })
        .collect();
    let mut out = vec![0.0; energy.len()];
    for i in 1..energy.len() {
        out[i] = (energy[i] - energy[i - 1]).max(0.0);
    }
    out
}

/// Value at a fractional frame (linear between frames).
fn at(o: &[f64], x: f64) -> f64 {
    let i = x.floor() as usize;
    if i + 1 >= o.len() {
        return o.get(i).copied().unwrap_or(0.0);
    }
    let f = x - i as f64;
    o[i] * (1.0 - f) + o[i + 1] * f
}

/// The comb's score: the onsets at phase, phase + period, ... (averaged per beat).
fn comb(o: &[f64], period: f64, phase: f64) -> f64 {
    let mut sum = 0.0;
    let mut n = 0;
    let mut x = phase;
    while x < o.len() as f64 - 1.0 {
        sum += at(o, x);
        n += 1;
        x += period;
    }
    if n == 0 { 0.0 } else { sum / n as f64 }
}

pub fn of_samples(samples: &[i16], rate: u32) -> Option<Tempo> {
    let o = onsets(samples, rate);
    // At least 8 seconds of music.
    if o.len() < (8.0 * FPS) as usize || o.iter().all(|&x| x <= 0.0) {
        return None;
    }
    let n = o.len();
    // 1. Rough period: autocorrelation, with a little help from twice the lag (so a
    // beat isn't taken for its own offbeat) and a gentle lean towards ~120 BPM.
    let min_lag = (60.0 * FPS / MAX_BPM).floor() as usize;
    let max_lag = (60.0 * FPS / MIN_BPM).ceil() as usize;
    let ac = |lag: usize| -> f64 {
        if lag >= n {
            return 0.0;
        }
        let s: f64 = (0..n - lag).map(|i| o[i] * o[i + lag]).sum();
        s / (n - lag) as f64
    };
    let mut best = (0usize, f64::MIN);
    for lag in min_lag..=max_lag {
        let bpm = 60.0 * FPS / lag as f64;
        let lean = (-0.5 * ((bpm / 120.0).log2() / 1.0).powi(2)).exp();
        let score = (ac(lag) + 0.5 * ac(lag * 2)) * lean;
        if score > best.1 {
            best = (lag, score);
        }
    }
    let lag = best.0 as f64;
    // 2. Exact period and phase: the comb that lines up best over the whole song.
    let mut top = (lag, 0.0, f64::MIN);
    let mut p = lag - 1.0;
    while p <= lag + 1.0 {
        let mut ph = 0.0;
        while ph < p {
            let s = comb(&o, p, ph);
            if s > top.2 {
                top = (p, ph, s);
            }
            ph += 0.5;
        }
        p += 0.01;
    }
    let (period, phase, score) = top;
    // How much it stands out from the comb at other positions.
    let mut total = 0.0;
    let mut count = 0;
    let mut ph = 0.0;
    while ph < period {
        total += comb(&o, period, ph);
        count += 1;
        ph += 0.5;
    }
    let mean = total / count.max(1) as f64;
    let confidence = if mean > 0.0 { score / mean } else { 0.0 };
    // 3. Which beat starts a bar: the one of every four that hits hardest.
    let bar_beat = (0..4u32)
        .max_by(|&a, &b| {
            let s = |k: u32| comb(&o, period * 4.0, phase + period * k as f64);
            s(a).partial_cmp(&s(b)).unwrap()
        })
        .unwrap_or(0);
    Some(Tempo { bpm: 60.0 * FPS / period, first: phase / FPS, bar_beat, confidence })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A click track: `bpm`, starting at `first` s, every fourth click (from `accent`)
    /// louder, over a little noise.
    fn clicks(bpm: f64, first: f64, accent: usize, secs: f64) -> Vec<i16> {
        let n = (secs * RATE as f64) as usize;
        let mut s: Vec<i16> = (0..n).map(|i| (((i * 7919) % 200) as i16) - 100).collect();
        let beat = 60.0 / bpm;
        let mut k = 0;
        loop {
            let t = first + k as f64 * beat;
            let i0 = (t * RATE as f64) as usize;
            if i0 >= n {
                break;
            }
            let amp = if k % 4 == accent { 20000.0 } else { 9000.0 };
            for j in 0..200.min(n - i0) {
                let decay = (-(j as f64) / 40.0).exp();
                s[i0 + j] = (amp * decay * if j % 2 == 0 { 1.0 } else { -1.0 }) as i16;
            }
            k += 1;
        }
        s
    }

    #[test]
    fn finds_the_beat_of_a_click_track() {
        for (bpm, first, accent) in [(128.0, 0.37, 0), (90.0, 0.1, 2), (140.0, 0.0, 1), (100.0, 0.52, 3)] {
            let t = of_samples(&clicks(bpm, first, accent, 60.0), RATE).unwrap();
            assert!((t.bpm - bpm).abs() < 0.3, "{bpm}: got {t:?}");
            let beat = 60.0 / bpm;
            let off = (t.first - first).rem_euclid(beat);
            assert!(off < 0.015 || beat - off < 0.015, "{bpm}: first beat {t:?}");
            // The accented beat starts the bar.
            let first_beat_index = ((first - t.first) / beat).round() as i64; // t.first is beat 0
            let accent_index = (first_beat_index + accent as i64).rem_euclid(4) as u32;
            assert_eq!(t.bar_beat, accent_index, "{bpm}: {t:?}");
            assert!(t.confidence > 3.0, "{bpm}: {t:?}");
        }
    }

    /// Something like a song: kick on 1 and 3, snare on 2 and 4, hi-hats on every
    /// eighth, a bass note on some offbeats, and a pad underneath.
    fn drum_loop(bpm: f64, first: f64, secs: f64) -> Vec<i16> {
        let n = (secs * RATE as f64) as usize;
        let r = RATE as f64;
        let mut x: u32 = 99;
        let mut noise = move || {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            ((x >> 16) as f64 / 32768.0) - 1.0
        };
        let mut s = vec![0f64; n];
        for (i, v) in s.iter_mut().enumerate() {
            *v = 0.05 * (i as f64 / r * 2.0 * std::f64::consts::PI * 220.0).sin() + 0.02 * noise();
        }
        let eighth = 60.0 / bpm / 2.0;
        let mut k = 0usize;
        loop {
            let t = first + k as f64 * eighth;
            let i0 = (t * r) as usize;
            if i0 >= n {
                break;
            }
            let beat = k / 2;
            let on = k % 2 == 0;
            for j in 0..(0.25 * r) as usize {
                if i0 + j >= n {
                    break;
                }
                let tt = j as f64 / r;
                let mut add = 0.12 * noise() * (-tt / 0.01).exp(); // hi-hat
                if on && beat % 2 == 0 {
                    add += 0.7 * (2.0 * std::f64::consts::PI * 55.0 * tt).sin() * (-tt / 0.08).exp(); // kick
                }
                if on && beat % 2 == 1 {
                    add += 0.4 * noise() * (-tt / 0.05).exp(); // snare
                }
                if !on && k % 6 == 3 {
                    add += 0.25 * (2.0 * std::f64::consts::PI * 110.0 * tt).sin() * (-tt / 0.15).exp(); // bass
                }
                s[i0 + j] += add;
            }
            k += 1;
        }
        s.iter().map(|v| (v.clamp(-1.0, 1.0) * 30000.0) as i16).collect()
    }

    #[test]
    fn finds_the_beat_of_a_drum_loop() {
        for (bpm, first) in [(128.0, 0.2), (95.0, 0.05), (150.0, 0.31), (174.0, 0.0)] {
            let t = of_samples(&drum_loop(bpm, first, 90.0), RATE).unwrap();
            // 174 may come out as half time (87): cuts every bar are then every two.
            let found = if (t.bpm * 2.0 - bpm).abs() < 0.5 { t.bpm * 2.0 } else { t.bpm };
            assert!((found - bpm).abs() < 0.3, "{bpm}: {t:?}");
            let beat = 60.0 / t.bpm;
            let off = (t.first - first).rem_euclid(beat);
            assert!(off < 0.02 || beat - off < 0.02, "{bpm}: on the beat, not the offbeat: {t:?}");
            assert!(t.confidence > 2.5, "{bpm}: {t:?}");
        }
    }

    /// Prints the beat of real files (TEMPO_FILES, separated by |), to check by ear.
    #[test]
    #[ignore]
    fn real_files() {
        crate::ffmpeg::init(None);
        for f in std::env::var("TEMPO_FILES").unwrap_or_default().split('|').filter(|f| !f.is_empty()) {
            println!("{f}: {:?}", of_file(f));
        }
    }

    #[test]
    fn no_beat_in_silence_or_a_short_sound() {
        assert_eq!(of_samples(&vec![0i16; 30 * RATE as usize], RATE), None);
        assert_eq!(of_samples(&clicks(120.0, 0.0, 0, 5.0), RATE), None);
    }

    #[test]
    fn noise_has_no_clear_beat() {
        let mut x: u32 = 12345;
        let s: Vec<i16> = (0..30 * RATE as usize)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                ((x >> 16) as i16) / 4
            })
            .collect();
        if let Some(t) = of_samples(&s, RATE) {
            assert!(t.confidence < 2.0, "{t:?}");
        }
    }
}
