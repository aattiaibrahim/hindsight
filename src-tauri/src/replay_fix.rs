//! A clip whose picture froze still has its sound. The match's replay, recorded later, has
//! the picture: this finds where the two line up by the game's sound, and puts that
//! picture and the clip's own sound together in a new clip.
//!
//! Both are matched in two steps: how much louder it got every 5 ms finds the likely
//! offsets, then the sound itself is compared second by second at each. Valorant plays some
//! sounds the same in every match (the buy phase, jingles), so only loud seconds count and
//! they have to be spread out.

use crate::{ffmpeg, library};
use serde::{Deserialize, Serialize};
use std::path::Path;

const RATE: usize = 4000;
/// Samples in each step of the loudness curve (5 ms).
const HOP: usize = 20;
const STEPS: f64 = (RATE / HOP) as f64;
/// The piece of the replay looked for at a time, and how far apart the pieces are.
const PIECE: usize = 10 * RATE / HOP;
const EVERY: usize = 3 * RATE / HOP;
/// How far around a likely offset the sound is compared.
const AROUND: usize = RATE * 8 / 100;
/// A second is the same sound from here on (unrelated ones stay under 0.2).
const SAME: f32 = 0.35;
/// Longer files aren't a clip and its replay.
const LONGEST: usize = 600;

/// Where a replay's recording lines up with a frozen clip.
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Match {
    /// The clip's time minus the replay's, in seconds.
    pub offset: f64,
    /// The part of the replay that has the clip's moment, in its own seconds.
    pub from: f64,
    pub to: f64,
}

/// The track with the game's own sound (the replay has no voices).
fn game_track(path: &str) -> usize {
    library::track_titles(path).iter().position(|t| t.to_lowercase().contains("desktop") || t.eq_ignore_ascii_case("game")).unwrap_or(0)
}

fn sound(path: &str) -> Result<Vec<f32>, String> {
    track_sound(path, game_track(path))
}

/// A track's sound, as the change from sample to sample: shots and steps stand out from
/// music and hum.
fn track_sound(path: &str, track: usize) -> Result<Vec<f32>, String> {
    let s = crate::audio_edit::samples(path, track as u32, RATE as u32)?;
    Ok(std::iter::once(0.0).chain(s.windows(2).map(|w| w[1] as f32 - w[0] as f32)).collect())
}

fn power(a: &[f32]) -> f32 {
    a.iter().map(|x| x * x).sum()
}

/// How much louder it got at each step.
fn rises(a: &[f32]) -> Vec<f32> {
    let mut before = 0.0;
    a.chunks_exact(HOP)
        .map(|c| {
            let now = (1.0 + (power(c) / HOP as f32).sqrt()).ln();
            let up = (now - before).max(0.0);
            before = now;
            up
        })
        .collect()
}

/// The power a loud second has: a tenth as loud as the recording's loud parts.
fn loud(a: &[f32]) -> f32 {
    let mut all: Vec<f32> = a.chunks_exact(RATE).map(power).collect();
    all.sort_by(f32::total_cmp);
    all.get(all.len() * 9 / 10).copied().unwrap_or(0.0) * 0.01
}

/// Offsets worth a closer look, likeliest first.
fn likely(replay: &[f32], clip: &[f32]) -> Vec<f64> {
    let (r, c) = (rises(replay), rises(clip));
    let mut groups: Vec<(f64, f32)> = Vec::new();
    if c.len() < PIECE {
        return Vec::new();
    }
    // Sums up to each step, for the mean and spread of any stretch.
    let (mut sum, mut squares) = (vec![0f64], vec![0f64]);
    for x in &c {
        sum.push(sum.last().unwrap() + *x as f64);
        squares.push(squares.last().unwrap() + (*x as f64).powi(2));
    }
    for t in (0..r.len().saturating_sub(PIECE - 1)).step_by(EVERY) {
        let mean = r[t..t + PIECE].iter().sum::<f32>() / PIECE as f32;
        let piece: Vec<f32> = r[t..t + PIECE].iter().map(|x| x - mean).collect();
        let own = power(&piece);
        if own < 1e-6 {
            continue;
        }
        let mut score: Vec<f32> = (0..=c.len() - PIECE)
            .map(|o| {
                let dot: f32 = piece.iter().zip(&c[o..o + PIECE]).map(|(x, y)| x * y).sum();
                let s = sum[o + PIECE] - sum[o];
                let spread = (squares[o + PIECE] - squares[o] - s * s / PIECE as f64).max(0.0) as f32;
                dot / ((own * spread).sqrt() + 1e-9)
            })
            .collect();
        for _ in 0..3 {
            let Some((at, best)) = score.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
            if best <= 0.0 {
                break;
            }
            let offset = (at as f64 - t as f64) / STEPS;
            match groups.iter_mut().find(|g| (g.0 - offset).abs() < 0.1) {
                Some(g) => g.1 += best * best,
                None => groups.push((offset, best * best)),
            }
            let end = (at + 40).min(score.len());
            score[at.saturating_sub(40)..end].fill(-1.0);
        }
    }
    groups.sort_by(|a, b| b.1.total_cmp(&a.1));
    groups.into_iter().take(6).map(|g| g.0).collect()
}

struct Hit {
    second: usize,
    offset: f64,
    loud: bool,
}

/// The replay's seconds that are the same sound in the clip at about `offset`.
fn hits(replay: &[f32], clip: &[f32], offset: f64) -> Vec<Hit> {
    let (loud_r, loud_c) = (loud(replay), loud(clip));
    let mut out = Vec::new();
    for (second, a) in replay.chunks_exact(RATE).enumerate() {
        let at = ((second as f64 + offset) * RATE as f64).round() - AROUND as f64;
        let own = power(a);
        if at < 0.0 || own / (RATE as f32) < 4.0 {
            continue;
        }
        let at = at as usize;
        let Some(b) = clip.get(at..at + RATE + 2 * AROUND) else { continue };
        let there = power(&b[AROUND..AROUND + RATE]);
        let (mut best, mut best_at) = (0f32, 0);
        for d in 0..=2 * AROUND {
            let w = &b[d..d + RATE];
            let (dot, other) = a.iter().zip(w).fold((0f32, 0f32), |(p, q), (x, y)| (p + x * y, q + y * y));
            let same = dot.abs() / ((own * other).sqrt() + 1.0);
            if same > best {
                (best, best_at) = (same, d);
            }
        }
        if best > SAME {
            out.push(Hit { second, offset: offset + (best_at as f64 - AROUND as f64) / RATE as f64, loud: own >= loud_r && there >= loud_c });
        }
    }
    out
}

fn line_up(replay: &[f32], clip: &[f32]) -> Option<Match> {
    let secs = |a: &[f32]| a.len() as f64 / RATE as f64;
    if replay.len() > LONGEST * RATE || clip.len() > LONGEST * RATE {
        return None;
    }
    let (_, all) = likely(replay, clip)
        .into_iter()
        .map(|o| hits(replay, clip, o))
        .filter_map(|h| {
            let loud: Vec<usize> = h.iter().filter(|x| x.loud).map(|x| x.second).collect();
            (loud.len() >= 6 && loud[loud.len() - 1] - loud[0] >= 15).then_some((loud.len(), h))
        })
        .max_by_key(|(n, _)| *n)?;
    // The replay's sounds shift a little: the offset most of them share.
    let near = |o: f64| all.iter().filter(|x| (x.offset - o).abs() < 0.004).count();
    let offset = all.iter().max_by_key(|x| near(x.offset))?.offset;
    // A little before and after what matched, where there's still both.
    let from = (all.first()?.second as f64 - 3.0).max(0.0).max(-offset);
    let to = (all.last()?.second as f64 + 5.0).min(secs(replay)).min(secs(clip) - offset);
    Some(Match { offset, from, to })
}

/// Seconds with a sound of their own in `b`, from `lead` s into `a`.
fn audible(a: &[f32], b: &[f32], lead: f64) -> usize {
    b.chunks_exact(RATE).enumerate().filter(|(s, c)| (0.0..a.len() as f64 / RATE as f64 - 1.1).contains(&(*s as f64 + lead - 0.1)) && power(c) / RATE as f32 >= 4.0).count()
}

/// How far into `a` the clip `b` starts (under 0: before it), when they're the same
/// recording all through the part they share, not just alike for a while.
fn same_all_through(a: &[f32], b: &[f32]) -> Option<f64> {
    if a.len().max(b.len()) > LONGEST * RATE {
        return None;
    }
    likely(b, a).into_iter().find_map(|o| {
        let h = hits(b, a, o);
        let near = |o: f64| h.iter().filter(|x| (x.offset - o).abs() < 0.004).count();
        let lead = h.iter().max_by_key(|x| near(x.offset))?.offset;
        let same = near(lead);
        (same >= 8 && same * 10 >= audible(a, b, lead) * 9).then_some(lead)
    })
}

/// How far into `a` the clip `b` starts, by their sound; None: they share nothing.
pub fn same_recording(a: &str, b: &str) -> Result<Option<f64>, String> {
    let (ta, tb) = (game_track(a), game_track(b));
    let found = same_all_through(&track_sound(a, ta)?, &track_sound(b, tb)?);
    if found.is_some() || (ta, tb) == (0, 0) {
        return Ok(found);
    }
    // The game's own track can be nearly silent: then everything together (the first track).
    Ok(same_all_through(&track_sound(a, 0)?, &track_sound(b, 0)?))
}

/// Where the replay recorded in `replay` has the moment of `clip`; None: it doesn't.
pub fn find(clip: &str, replay: &str) -> Result<Option<Match>, String> {
    Ok(line_up(&sound(replay)?, &sound(clip)?))
}

/// The replay's picture (copied as it is) with the clip's sound, every track of it, saved as
/// `out`. `later`: seconds the sound is moved by hand. The new clip gets the frozen one's dates.
pub fn combine(clip: &str, replay: &str, m: Match, later: f64, out: &Path) -> Result<String, String> {
    let shift = m.offset - later;
    let earliest = m.from.max(-shift).max(0.0);
    // Copied video has to start on a keyframe.
    let mut a = ffmpeg::args(&["-v", "error", "-select_streams", "v:0", "-skip_frame", "nokey", "-read_intervals", &format!("{:.3}%{:.3}", (earliest - 12.0).max(0.0), m.to), "-show_entries", "frame=pts_time", "-of", "csv=p=0"]);
    a.push(replay.into());
    let keys: Vec<f64> = ffmpeg::run("ffprobe", &a)?.lines().filter_map(|l| l.trim().trim_end_matches(',').parse().ok()).collect();
    let start = keys.iter().copied().find(|k| *k >= earliest - 0.001).filter(|k| *k < m.to - 1.0).ok_or("That video has no place to start from near the match.")?;
    let mut a = ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-ss", &format!("{:.4}", start + 0.001), "-i"]);
    a.push(replay.into());
    a.extend(ffmpeg::args(&["-ss", &format!("{:.4}", start + shift), "-i"]));
    a.push(clip.into());
    a.extend(ffmpeg::args(&["-map", "0:v:0", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-t", &format!("{:.3}", m.to - start)]));
    a.extend(library::keep_track_names(clip));
    a.push(out.into());
    let made = library::finish(a, out.to_path_buf())?;
    // The originals may be deleted once this is saved: it has to really play.
    if let Err(e) = library::verify_output(out, Some(m.to - start)) {
        let _ = std::fs::remove_file(out);
        return Err(e);
    }
    if let Some(d) = library::dates_of(Path::new(clip)) {
        library::set_dates(out, d);
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shots at uneven moments over a hum, from `seed`.
    fn game(seed: u32, secs: usize) -> Vec<f32> {
        let mut x = seed;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let mut level = 0f32;
        (0..secs * RATE)
            .map(|i| {
                if i % 400 == 0 && next() > 0.75 {
                    level = 3000.0;
                }
                level *= 0.998;
                next() * (level + 60.0)
            })
            .collect()
    }

    #[test]
    fn lines_up_a_replay() {
        let clip = game(7, 34);
        // Paused for 3 s, then the clip's moment from 6 s in, with some sound of its own.
        let other = game(99, 26);
        let mut replay = vec![0.0; 3 * RATE];
        replay.extend(clip[6 * RATE..30 * RATE].iter().zip(&other).map(|(a, b)| a * 0.4 + b * 0.05));
        let m = line_up(&replay, &clip).expect("the same moment");
        assert!((m.offset - 3.0).abs() < 0.002, "{m:?}");
        assert!(m.from <= 4.0 && m.to >= 25.0 && m.to <= 27.0, "{m:?}");
    }

    #[test]
    fn another_match_doesnt_line_up() {
        let clip = game(7, 30);
        assert!(line_up(&game(8, 25), &clip).is_none());
        // The same jingle in both: a few seconds isn't the match.
        let mut replay = game(8, 25);
        replay[5 * RATE..12 * RATE].copy_from_slice(&clip[10 * RATE..17 * RATE]);
        assert!(line_up(&replay, &clip).is_none());
        assert!(line_up(&[], &clip).is_none() && line_up(&clip, &[]).is_none());
    }

    #[test]
    fn clips_that_overlap() {
        let all = game(7, 60);
        let (a, b) = (&all[..40 * RATE], &all[22 * RATE..]);
        assert!((same_all_through(a, b).expect("18 s shared") - 22.0).abs() < 0.002);
        assert!((same_all_through(b, a).expect("the other way round") + 22.0).abs() < 0.002);
        assert!((same_all_through(&all, &all[9 * RATE..30 * RATE]).expect("inside") - 9.0).abs() < 0.002);
        // The same for a while, then something else: not one recording.
        let mut other = game(8, 38);
        other[..12 * RATE].copy_from_slice(&all[22 * RATE..34 * RATE]);
        assert!(same_all_through(a, &other).is_none());
        assert!(same_all_through(a, &game(9, 30)).is_none());
    }

    /// Real files: a frozen clip and its replay in, one clip out that lines up with both.
    #[test]
    fn puts_picture_and_sound_together() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("hindsight-replayfix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = |name: &str, s: &[f32]| {
            let f = dir.join(name);
            // The matcher looks at the change between samples, so the file holds their running sum.
            let mut v = 0f32;
            let raw: Vec<u8> = s.iter().flat_map(|x| { v = v * 0.95 + x; (v.clamp(-32000.0, 32000.0) as i16).to_le_bytes() }).collect();
            std::fs::write(&f, raw).unwrap();
            f.to_string_lossy().into_owned()
        };
        let clip_sound = game(7, 34);
        let clip_raw = wav("a.raw", &clip_sound);
        let replay_raw = wav("b.raw", &clip_sound[6 * RATE..30 * RATE]);
        let make = |raw: &str, name: &str, title: &str| {
            let f = dir.join(name).to_string_lossy().into_owned();
            let mut a = ffmpeg::args(&["-y", "-v", "error", "-f", "s16le", "-ar", "4000", "-ac", "1", "-i", raw, "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-map", "1:v", "-map", "0:a", "-map", "0:a", "-c:v", "mpeg4", "-g", "30", "-c:a", "aac", "-ar", "48000", "-shortest"]);
            a.extend(ffmpeg::args(&["-metadata:s:a:0", &format!("title={title}"), "-metadata:s:a:1", "title=Microphone", &f]));
            ffmpeg::run("ffmpeg", &a).unwrap();
            f
        };
        let clip = make(&clip_raw, "clip.mkv", "Desktop audio");
        let replay = make(&replay_raw, "replay.mkv", "Desktop audio");
        let m = find(&clip, &replay).unwrap().expect("the same moment");
        assert!((m.offset - 6.0).abs() < 0.03, "{m:?}");
        for later in [0.0, 0.2] {
            let out = dir.join(format!("out{later}.mkv"));
            let made = combine(&clip, &replay, m, later, &out).unwrap();
            assert_eq!(library::track_titles(&made), ["Desktop audio", "Microphone"]);
            // Its sound against the replay's, whose picture it has: the same moment, moved by hand or not.
            let start = m.from.ceil();
            let there = line_up(&sound(&made).unwrap(), &sound(&replay).unwrap()).expect("its own sound");
            assert!((there.offset - (start - later)).abs() < 0.03, "{later}: {there:?}, started at {start}");
        }
        assert_eq!(library::dates_of(Path::new(&clip)).unwrap().0.elapsed().unwrap().as_secs() / 60, library::dates_of(&dir.join("out0.mkv")).unwrap().0.elapsed().unwrap().as_secs() / 60);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two real clips: HINDSIGHT_FROZEN and HINDSIGHT_REPLAY, combined into HINDSIGHT_OUT if set.
    #[test]
    #[ignore]
    fn real_pair() {
        crate::ffmpeg::init(None);
        let (clip, replay) = (std::env::var("HINDSIGHT_FROZEN").unwrap(), std::env::var("HINDSIGHT_REPLAY").unwrap());
        let t = std::time::Instant::now();
        let m = find(&clip, &replay);
        println!("{m:?} in {} ms", t.elapsed().as_millis());
        if let (Ok(Some(m)), Ok(out)) = (m, std::env::var("HINDSIGHT_OUT")) {
            let made = combine(&clip, &replay, m, 0.0, Path::new(&out)).unwrap();
            println!("{:?} against the replay: {:?}", library::track_titles(&made), find(&made, &replay));
        }
    }
}
