//! Clips that share some footage: saved twice in a row, so the second starts before the
//! first ends, or a short one inside a longer one. (Whole copies are `duplicates` and
//! `lookalike`.)
//!
//! When a clip was saved is its end, so the dates and lengths say which could overlap.
//! Dates can be wrong (a copied file), so each pair is then checked: the sound has to be
//! the same all through the part they'd share, and so do the pictures. A song playing in
//! two clips fails the pictures, a loading screen fails the sound. Answers are kept in app
//! data, by name, size and date, so a pair is only read once, also after a move to the NAS.

use crate::library::ClipFile;
use crate::{library, lookalike, replay_fix};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Shared seconds, by the dates, worth a look. (Under about 13 the sound can't place it.)
const SHARED: f64 = 5.0;
/// A clip near this many others by date has the date it was copied, not when it was saved.
/// shortcut: overlaps among such clips aren't found, use the date in the name if it matters.
const CROWD: usize = 8;

/// `second` starts `lead` seconds into `first`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Shared {
    pub lead: f64,
    /// `first` is the first of the two that were asked about
    pub in_order: bool,
    /// Recorded with the same settings, so they can be joined
    pub joins: bool,
}

#[derive(Debug)]
pub struct Pair<'a> {
    pub a: &'a ClipFile,
    pub b: &'a ClipFile,
    key: String,
}

fn key(c: &ClipFile) -> String {
    format!("{}|{}|{}", c.name.to_lowercase(), c.size, c.modified)
}

/// Pairs of the same game that could share footage by their dates. `clips`: with lengths.
pub fn candidates(clips: &[(ClipFile, f64)]) -> Vec<Pair<'_>> {
    let end = |c: &(ClipFile, f64)| c.0.modified as f64 / 1000.0;
    let mut by_start: Vec<&(ClipFile, f64)> = clips.iter().filter(|c| c.1 >= SHARED).collect();
    by_start.sort_by(|a, b| (end(a) - a.1).total_cmp(&(end(b) - b.1)));
    let mut pairs = Vec::new();
    let mut near: HashMap<&str, usize> = HashMap::new();
    for (i, a) in by_start.iter().enumerate() {
        for b in &by_start[i + 1..] {
            if end(b) - b.1 > end(a) - SHARED {
                break;
            }
            if a.0.folder.eq_ignore_ascii_case(&b.0.folder) && end(b).min(end(a)) - (end(b) - b.1) >= SHARED {
                *near.entry(&a.0.path).or_default() += 1;
                *near.entry(&b.0.path).or_default() += 1;
                pairs.push((&a.0, &b.0));
            }
        }
    }
    pairs
        .into_iter()
        .filter(|(a, b)| near[a.path.as_str()] <= CROWD && near[b.path.as_str()] <= CROWD)
        .map(|(a, b)| Pair { a, b, key: format!("{}\n{}", key(a), key(b)) })
        .collect()
}

/// The pictures are the same through the shared part. Two recorders can keep picture and
/// sound a little apart, so a bit earlier and later counts too. Three in five is plenty:
/// the sound already matched all through, and two different scenes match in none.
fn same_pictures(first: &str, second: &str, lead: f64, shared: f64) -> bool {
    let at: Vec<f64> = (1..=8).map(|i| shared * i as f64 / 9.0).collect();
    let Some(b) = lookalike::frames(second, &at) else { return false };
    [0.0, -0.1, 0.1, -0.2, 0.2, -0.3, 0.3].into_iter().any(|off| {
        let lead = lead + off;
        let there: Vec<f64> = at.iter().map(|t| t + lead).collect();
        lookalike::frames(first, &there).is_some_and(|a| {
            let (telling, alike) = lookalike::alike(&a.into_iter().map(|(t, f)| (t - lead, f)).collect(), &b);
            telling >= 3 && alike * 5 >= telling * 3
        })
    })
}

fn look(a: &str, b: &str, lens: (f64, f64)) -> Result<Option<Shared>, String> {
    let Some(lead) = replay_fix::same_recording(a, b)? else { return Ok(None) };
    let (first, second, len, other) = if lead >= 0.0 { (a, b, lens.0, lens.1) } else { (b, a, lens.1, lens.0) };
    let shared = (len - lead.abs()).min(other);
    if !same_pictures(first, second, lead.abs(), shared) {
        return Ok(None);
    }
    Ok(Some(Shared { lead: lead.abs(), in_order: lead >= 0.0, joins: library::can_join(first, second) }))
}

type Known = HashMap<String, Option<Shared>>;

fn load(file: &Path) -> Known {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Check the pairs not looked at yet, until `stop`; then what's known about all of them.
/// `progress` gets (pairs read, pairs to read).
pub fn find<'a>(file: &Path, pairs: Vec<Pair<'a>>, lens: &HashMap<&str, f64>, progress: &mut dyn FnMut(usize, usize), stop: &dyn Fn() -> bool) -> Vec<(Pair<'a>, Shared)> {
    let mut known = load(file);
    let todo: Vec<&Pair> = pairs.iter().filter(|p| !known.contains_key(&p.key)).collect();
    progress(0, todo.len());
    for (i, p) in todo.iter().enumerate() {
        let len = |c: &ClipFile| lens.get(c.path.as_str()).copied().unwrap_or(0.0);
        let Some(got) = crate::background::run(stop, || look(&p.a.path, &p.b.path, (len(p.a), len(p.b)))) else { break };
        match got {
            Ok(s) => {
                known.insert(p.key.clone(), s);
            }
            // Can't be read (no sound, damaged): not asked again. Gone (the NAS is off): next time.
            Err(_) if Path::new(&p.a.path).exists() && Path::new(&p.b.path).exists() => {
                known.insert(p.key.clone(), None);
            }
            Err(e) => crate::log!("[rewind] couldn't compare two clips: {e}"),
        }
        let tmp = file.with_extension("tmp");
        if serde_json::to_string(&known).is_ok_and(|t| std::fs::write(&tmp, t).is_ok()) {
            let _ = std::fs::rename(&tmp, file);
        }
        progress(i + 1, todo.len());
    }
    pairs.into_iter().filter_map(|p| Some((known.get(&p.key).copied().flatten()?, p))).map(|(s, p)| (p, s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(name: &str, folder: &str, end: i64, len: f64) -> (ClipFile, f64) {
        let c = ClipFile { path: format!(r"C:\V\{folder}\{name}.mkv"), name: name.into(), folder: folder.into(), size: 1, modified: end * 1000, external: false, location: "local", on_nas: false, source: String::new() };
        (c, len)
    }

    #[test]
    fn only_clips_that_could_overlap() {
        let clips = [
            clip("first", "Valorant", 1000, 120.0),
            clip("second", "Valorant", 1060, 120.0),
            clip("inside", "Valorant", 990, 20.0),
            clip("after", "Valorant", 1300, 120.0),
            clip("other game", "CS2", 1000, 120.0),
        ];
        let got: Vec<(&str, &str)> = candidates(&clips).iter().map(|p| (p.a.name.as_str(), p.b.name.as_str())).collect();
        assert_eq!(got, [("first", "second"), ("first", "inside"), ("second", "inside")]);
        // Copied all at once: the dates say nothing.
        let copied: Vec<_> = (0..20).map(|i| clip(&i.to_string(), "Valorant", 1000, 60.0)).collect();
        assert!(candidates(&copied).is_empty());
    }

    /// The real library's pairs: the lengths and dates from the app's data, read only.
    #[test]
    #[ignore]
    fn real_library() {
        crate::ffmpeg::init(None);
        let pairs = std::fs::read_to_string(std::env::var("HINDSIGHT_PAIRS").unwrap()).unwrap();
        for l in pairs.lines() {
            let f: Vec<&str> = l.split('\t').collect();
            let t = std::time::Instant::now();
            let got = look(f[0], f[1], (f[2].parse().unwrap(), f[3].parse().unwrap()));
            println!("{:?} in {} ms | {} | {}", got, t.elapsed().as_millis(), f[0], f[1]);
        }
    }
}
