//! The same clip under another name: Medal's copy of a Hindsight clip, an export
//! someone renamed, a clip moved into another folder and saved again, a compressed
//! copy for Discord. They differ byte for byte and by name, so `duplicates` misses them.
//!
//! Only clips of the same length (within half a second) are compared. Each is
//! looked at by its pictures: a tiny grey frame at set moments (1 s, 3 s, 6 s, ...
//! from its start), taken at that exact moment, so a re-encode or another format of
//! the same recording shows the same pictures there while two different clips don't.
//! They're the same clip only when nearly every moment with something on screen
//! matches (black screens and fades say nothing). Each clip's pictures are kept in
//! app data, so it's only read once.

use crate::ffmpeg::OutputTied;
use std::collections::HashMap;
use std::path::Path;

const W: usize = 32;
const H: usize = 18;
const N: usize = W * H;
/// Mean grey difference (0-255) under which two tiny frames are the same picture: the
/// same moment re-encoded differs by ~0-4, two different moments of a game by 20-90.
const SAME: f64 = 12.0;
/// Frames flatter than this (black, a fade, a plain loading screen) say nothing.
const FLAT: f64 = 6.0;
/// And the same picture has the same shapes in the same places: its light and dark
/// line up (correlation). Two different dark scenes are close in brightness, so they
/// pass SAME, but their shapes don't line up at all (about 0); copies are 0.64 and up.
const SHAPES: f64 = 0.6;
/// The moments looked at, in seconds from the start (those before the clip's end).
const MOMENTS: [f64; 12] = [1.0, 3.0, 6.0, 10.0, 15.0, 21.0, 28.0, 36.0, 45.0, 60.0, 80.0, 110.0];

/// Two lengths close enough to be the same clip (another format or encode).
pub fn same_length(a: f64, b: f64) -> bool {
    a > 0.0 && b > 0.0 && (a - b).abs() <= 0.5_f64.max(a.max(b) * 0.005)
}

/// The moments looked at in a clip of this length.
pub fn moments(duration: f64) -> Vec<f64> {
    MOMENTS.iter().copied().filter(|t| *t < duration - 0.5).collect()
}

pub(crate) type Frames = Vec<(f64, Vec<u8>)>;

/// The tiny grey frames at `times`, all from one FFmpeg run (each moment is its own
/// seek into the file, stacked into one picture), or one run each if that fails.
pub(crate) fn frames(path: &str, times: &[f64]) -> Option<Frames> {
    if times.is_empty() {
        return None;
    }
    if let Some(all) = frames_once(path, times) {
        return Some(times.iter().copied().zip(all.chunks_exact(N).map(|c| c.to_vec())).collect());
    }
    let out: Frames = times.iter().filter_map(|t| Some((*t, frames_once(path, &[*t])?))).collect();
    (!out.is_empty()).then_some(out)
}

fn frames_once(path: &str, times: &[f64]) -> Option<Vec<u8>> {
    let mut c = crate::ffmpeg::cmd("ffmpeg");
    c.args(["-hide_banner", "-nostats", "-loglevel", "error"]);
    for t in times {
        // One thread each: with a decoder per moment, the usual one per core took 700 MB.
        c.args(["-threads", "1", "-ss", &format!("{t:.3}"), "-an", "-sn", "-i"]).arg(path);
    }
    let one = |i: usize| format!("[{i}:v:0]scale={W}:{H}:flags=area,format=gray,setpts=PTS-STARTPTS[a{i}]");
    let graph = if times.len() == 1 {
        one(0).replace("[a0]", "[o]")
    } else {
        let parts: Vec<String> = (0..times.len()).map(one).collect();
        let ins: String = (0..times.len()).map(|i| format!("[a{i}]")).collect();
        format!("{};{ins}vstack=inputs={}[o]", parts.join(";"), times.len())
    };
    c.args(["-filter_complex", &graph, "-map", "[o]", "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"]);
    let o = c.output_tied().ok()?;
    (o.status.success() && o.stdout.len() == N * times.len()).then_some(o.stdout)
}

fn diff(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum::<u64>() as f64 / N as f64
}

fn mean(a: &[u8]) -> f64 {
    a.iter().map(|x| *x as f64).sum::<f64>() / a.len() as f64
}

fn spread(a: &[u8]) -> f64 {
    let m = mean(a);
    (a.iter().map(|x| (*x as f64 - m).powi(2)).sum::<f64>() / a.len() as f64).sqrt()
}

/// How well the light and dark of two frames line up: 1 the same shapes, 0 unrelated.
fn correlation(a: &[u8], b: &[u8]) -> f64 {
    let (ma, mb, sa, sb) = (mean(a), mean(b), spread(a), spread(b));
    if sa == 0.0 || sb == 0.0 {
        return 0.0;
    }
    a.iter().zip(b).map(|(x, y)| (*x as f64 - ma) * (*y as f64 - mb)).sum::<f64>() / a.len() as f64 / sa / sb
}

/// The same picture: close in brightness and the same shapes.
fn same_picture(a: &[u8], b: &[u8]) -> bool {
    diff(a, b) < SAME && correlation(a, b) >= SHAPES
}

/// The same pictures at the moments both have: at least three with something on
/// screen, and (allowing for a stray frame) four in five of them alike.
fn same_pictures(a: &Frames, b: &Frames) -> bool {
    let (telling, alike) = alike(a, b);
    telling >= 3 && alike * 5 >= telling * 4
}

/// Of the moments both have, how many have something on screen, and how many of those match.
pub(crate) fn alike(a: &Frames, b: &Frames) -> (usize, usize) {
    let (mut telling, mut alike) = (0, 0);
    for (t, fa) in a {
        let Some((_, fb)) = b.iter().find(|(u, _)| (u - t).abs() < 0.01) else { continue };
        if spread(fa) < FLAT && spread(fb) < FLAT {
            continue;
        }
        telling += 1;
        if same_picture(fa, fb) {
            alike += 1;
        }
    }
    (telling, alike)
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Entry {
    size: u64,
    modified: i64,
    /// (moment, frame as hex); empty if it couldn't be read.
    frames: Vec<(f64, String)>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn stamp(path: &str) -> Option<(u64, i64)> {
    let m = std::fs::metadata(path).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
    Some((m.len(), t))
}

fn load(file: &Path) -> HashMap<String, Entry> {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(file: &Path, m: &HashMap<String, Entry>) {
    if let Ok(t) = serde_json::to_string(m) {
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, t).is_ok() {
            let _ = std::fs::rename(&tmp, file);
        }
    }
}

/// Sets (2+ paths) of clips that are the same clip by their pictures. `clips` is
/// (path, length in seconds); `skip` says two paths are already in a set together
/// (an exact copy, say), so they aren't read for that. Reads only clips that have
/// another of their length. `progress` gets (clips read, clips to read); stops early
/// when `stop` says so: what was read is kept for next time, and the clips already read
/// are still compared.
pub fn find(
    file: &Path,
    clips: &[(String, f64)],
    skip: &dyn Fn(&str, &str) -> bool,
    progress: &mut dyn FnMut(usize, usize),
    stop: &dyn Fn() -> bool,
) -> Vec<Vec<String>> {
    // Pairs worth comparing: the same length, not already known to be the same clip.
    let mut by_len: Vec<&(String, f64)> = clips.iter().filter(|(_, d)| *d > 2.0).collect();
    by_len.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut pairs = Vec::new();
    for (i, a) in by_len.iter().enumerate() {
        for b in &by_len[i + 1..] {
            if !same_length(a.1, b.1) {
                break;
            }
            if !a.0.eq_ignore_ascii_case(&b.0) && !skip(&a.0, &b.0) {
                pairs.push((a.0.as_str(), b.0.as_str(), a.1.min(b.1)));
            }
        }
    }
    if pairs.is_empty() {
        progress(0, 0);
        return Vec::new();
    }
    // Each clip's pictures, read once (kept while its size and date stay the same).
    let mut cache = load(file);
    let mut need: Vec<(&str, f64)> = Vec::new();
    for (a, b, _) in &pairs {
        for p in [*a, *b] {
            if !need.iter().any(|(q, _)| *q == p) {
                let len = clips.iter().find(|(q, _)| q == p).map(|c| c.1).unwrap_or(0.0);
                need.push((p, len));
            }
        }
    }
    let todo: Vec<(&str, f64, (u64, i64))> = need
        .iter()
        .filter_map(|(p, len)| {
            let st = stamp(p)?;
            let fresh = cache.get(*p).is_some_and(|e| (e.size, e.modified) == st);
            (!fresh).then_some((*p, *len, st))
        })
        .collect();
    // Pictures of a file that changed since aren't its pictures anymore.
    for (p, ..) in &todo {
        cache.remove(*p);
    }
    let total = todo.len();
    progress(0, total);
    for (i, (p, len, (size, modified))) in todo.iter().enumerate() {
        let Some(f) = crate::background::run(stop, || frames(p, &moments(*len)).unwrap_or_default()) else { break };
        cache.insert(p.to_string(), Entry { size: *size, modified: *modified, frames: f.iter().map(|(t, b)| (*t, hex(b))).collect() });
        if (i + 1) % 10 == 0 {
            save(file, &cache);
        }
        progress(i + 1, total);
    }
    save(file, &cache);
    let read = |p: &str| -> Frames { cache.get(p).map(|e| e.frames.iter().filter_map(|(t, h)| Some((*t, unhex(h)?))).collect()).unwrap_or_default() };
    let mut got: HashMap<&str, Frames> = HashMap::new();
    // Matching pairs joined into sets (a clip saved three times is one set).
    let mut sets: Vec<Vec<String>> = Vec::new();
    for (a, b, _) in pairs {
        let fa = got.entry(a).or_insert_with(|| read(a)).clone();
        let fb = got.entry(b).or_insert_with(|| read(b)).clone();
        if fa.is_empty() || fb.is_empty() || !same_pictures(&fa, &fb) {
            continue;
        }
        match sets.iter().position(|s| s.iter().any(|x| x == a || x == b)) {
            Some(i) => {
                for p in [a, b] {
                    if !sets[i].iter().any(|x| x == p) {
                        sets[i].push(p.to_string());
                    }
                }
            }
            None => sets.push(vec![a.to_string(), b.to_string()]),
        }
    }
    for s in &mut sets {
        s.sort();
    }
    sets
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame with some detail, different for each `seed`.
    fn frame(seed: u32) -> Vec<u8> {
        (0..N as u32).map(|i| ((i.wrapping_mul(2654435761) ^ seed.wrapping_mul(40503)) >> 7) as u8).collect()
    }

    fn clip(seeds: &[u32]) -> Frames {
        MOMENTS.iter().zip(seeds).map(|(t, s)| (*t, frame(*s))).collect()
    }

    #[test]
    fn the_same_clip_matches_even_slightly_changed() {
        let a = clip(&[1, 2, 3, 4, 5, 6]);
        // Re-encoded: every pixel a little off.
        let b: Frames = a.iter().map(|(t, f)| (*t, f.iter().map(|x| x.saturating_add(3)).collect())).collect();
        assert!(same_pictures(&a, &b));
        // One odd frame out of six (a frame that landed differently) is still fine.
        let mut c = a.clone();
        c[2].1 = frame(99);
        assert!(same_pictures(&a, &c));
    }

    #[test]
    fn different_clips_dont() {
        assert!(!same_pictures(&clip(&[1, 2, 3, 4, 5, 6]), &clip(&[11, 12, 13, 14, 15, 16])));
        // Half the same (the same lobby at the start) isn't enough.
        assert!(!same_pictures(&clip(&[1, 2, 3, 4, 5, 6]), &clip(&[1, 2, 3, 14, 15, 16])));
    }

    /// Some detail, but dark: values 0-23, so two different scenes are close in brightness.
    fn dark(seed: u32) -> Vec<u8> {
        frame(seed).iter().map(|x| x % 24).collect()
    }

    #[test]
    fn different_dark_scenes_dont_match() {
        let a: Frames = MOMENTS.iter().take(8).zip(1..).map(|(t, s)| (*t, dark(s))).collect();
        let b: Frames = MOMENTS.iter().take(8).zip(40..).map(|(t, s)| (*t, dark(s))).collect();
        assert!(spread(&a[0].1) > FLAT && diff(&a[0].1, &b[0].1) < SAME, "dark, and close in brightness");
        assert!(!same_pictures(&a, &b));
        // The same dark clip re-encoded still matches.
        let c: Frames = a.iter().map(|(t, f)| (*t, f.iter().map(|x| x + 1).collect())).collect();
        assert!(same_pictures(&a, &c));
    }

    #[test]
    fn black_screens_say_nothing() {
        let black: Frames = MOMENTS.iter().take(6).map(|t| (*t, vec![0u8; N])).collect();
        assert!(!same_pictures(&black, &black.clone()));
    }

    #[test]
    fn lengths_and_moments() {
        assert!(same_length(120.0, 120.4));
        assert!(!same_length(120.0, 121.0));
        assert!(same_length(600.0, 602.5));
        assert!(!same_length(0.0, 0.0));
        assert_eq!(moments(7.0), vec![1.0, 3.0, 6.0]);
        assert_eq!(moments(120.0).len(), 12);
    }

    #[test]
    fn hex_round_trips() {
        let f = frame(7);
        assert_eq!(unhex(&hex(&f)).unwrap(), f);
    }
}

#[cfg(test)]
mod real {
    /// Real clips: HINDSIGHT_LOOKALIKE = folder. Makes a renamed re-encode of its first
    /// clip, then checks it's found and that no two different clips are.
    #[test]
    #[ignore]
    fn find_real_lookalikes() {
        let Ok(dir) = std::env::var("HINDSIGHT_LOOKALIKE") else { return };
        crate::ffmpeg::init(None);
        let mut clips: Vec<(String, f64)> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path().to_string_lossy().to_string())
            .filter(|p| p.ends_with(".mp4") || p.ends_with(".mkv"))
            .map(|p| {
                let d = crate::library::probe(&p).map(|x| x.duration).unwrap_or(0.0);
                (p, d)
            })
            .collect();
        eprintln!("{} clips", clips.len());
        let src = clips.iter().filter(|c| c.1 > 8.0).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().clone();
        let copy = std::env::temp_dir().join("lookalike-renamed-reencode.mp4");
        let st = crate::ffmpeg::cmd("ffmpeg")
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i", &src.0, "-vf", "scale=1280:-2", "-c:v", "h264_nvenc", "-cq", "34", "-c:a", "aac"])
            .arg(&copy)
            .status()
            .unwrap();
        assert!(st.success());
        let cl = copy.to_string_lossy().to_string();
        let d = crate::library::probe(&cl).unwrap().duration;
        eprintln!("source {} ({:.2}s), copy {:.2}s", src.0, src.1, d);
        clips.push((cl.clone(), d));
        let cache = std::env::temp_dir().join("lookalike-test.json");
        let _ = std::fs::remove_file(&cache);
        let t = std::time::Instant::now();
        let sets = super::find(&cache, &clips, &|_, _| false, &mut |a, b| eprintln!("{a}/{b} {:?}", t.elapsed()), &|| false);
        eprintln!("{sets:#?} in {:?}", t.elapsed());
        assert!(sets.iter().any(|s| s.contains(&cl) && s.contains(&src.0)), "the re-encode is found");
        // And no two different clips look alike, whatever their lengths.
        let fr: Vec<(String, super::Frames)> = clips.iter().filter(|c| c.0 != cl).map(|c| (c.0.clone(), super::frames(&c.0, &super::moments(c.1)).unwrap_or_default())).collect();
        for (i, a) in fr.iter().enumerate() {
            for b in &fr[i + 1..] {
                let worst = a.1.iter().zip(&b.1).map(|(x, y)| super::diff(&x.1, &y.1)).fold(f64::MAX, f64::min);
                eprintln!("{} vs {}: closest frame {worst:.1}", a.0.rsplit('\\').next().unwrap(), b.0.rsplit('\\').next().unwrap());
                assert!(!super::same_pictures(&a.1, &b.1), "different clips");
            }
        }
        let fs = super::frames(&src.0, &super::moments(src.1)).unwrap();
        let fc = super::frames(&cl, &super::moments(d)).unwrap();
        let ds: Vec<String> = fs.iter().zip(&fc).map(|(x, y)| format!("{:.1}", super::diff(&x.1, &y.1))).collect();
        eprintln!("source vs re-encode, per moment: {ds:?}");
        let _ = std::fs::remove_file(&copy);
    }
}
