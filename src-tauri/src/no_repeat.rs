//! Clips that don't repeat (Settings › Recording › "Don't repeat the last clip").
//!
//! Saving again soon after a clip only keeps what's new: the clip starts where the last
//! one ended. Saving again within `JOIN_UNDER` seconds makes the last clip longer instead
//! of a tiny new one. The new clip remembers which one it follows ("Continues …").

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// Saving again sooner than this (seconds) makes the last clip longer.
pub const JOIN_UNDER: f64 = 10.0;

/// The last clip saved: when the save was asked (the clip's end), where, how long.
#[derive(Clone, Debug)]
pub struct LastSave {
    pub at: Instant,
    pub path: PathBuf,
    pub seconds: u32,
    /// An auto clip (in the waiting folder), not one you saved
    pub auto: bool,
}

static LAST: Mutex<Option<LastSave>> = Mutex::new(None);

pub fn last() -> Option<LastSave> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_last(l: LastSave) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
}

/// What a save does.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Plan {
    /// As always: the last `n` seconds.
    Full(u32),
    /// Only what's new since the last clip: the last `n` seconds.
    NewPart(u32),
    /// Write the last clip again, `n` seconds long, over the old one.
    Extend(u32),
}

/// What to save when you want `want` seconds. `last`: seconds since the last clip's end,
/// that clip's length, and whether it can be made longer. `reach`: how far back the
/// buffer goes.
pub fn plan(want: u32, last: Option<(f64, u32, bool)>, reach: u32) -> Plan {
    let Some((gap, last_secs, can_extend)) = last else { return Plan::Full(want) };
    if gap.is_nan() || gap < 0.0 || gap >= want as f64 {
        return Plan::Full(want);
    }
    let gap_s = (gap.ceil() as u32).max(1);
    if gap < JOIN_UNDER {
        let joined = last_secs + gap_s;
        if can_extend && joined <= reach {
            return Plan::Extend(joined);
        }
        // Can't make it longer: a short clip, but not a tiny one.
        return Plan::NewPart((JOIN_UNDER as u32).min(want));
    }
    Plan::NewPart(gap_s)
}

/// Where the longer clip is written before it replaces the old one: hidden (a dot name),
/// next to it, so the library doesn't list it and the swap is a rename.
pub fn joining_path(old: &Path) -> PathBuf {
    let name = old.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    old.with_file_name(format!(".joining-{name}"))
}

// ---------- Which clip follows which ----------

const FILE: &str = "continues.json";

fn key(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Clip file name (lower case) → the file name of the clip it continues.
pub fn load(dir: &Path) -> HashMap<String, String> {
    fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Note that `clip` continues `prev`. Keeps the newest 2000.
pub fn note(dir: &Path, clip: &Path, prev: &Path) -> Result<(), String> {
    let mut m = load(dir);
    if m.len() >= 2000 {
        // Oldest first is unknown here; dropping any keeps the file small, and a lost
        // entry only hides a "Continues" tag.
        let drop: Vec<String> = m.keys().take(m.len() - 1999).cloned().collect();
        for k in drop {
            m.remove(&k);
        }
    }
    m.insert(key(clip), prev.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let tmp = dir.join(format!("{FILE}.tmp"));
    fs::write(&tmp, serde_json::to_vec(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dir.join(FILE)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_clip_and_old_clips_are_full_length() {
        assert_eq!(plan(120, None, 135), Plan::Full(120));
        assert_eq!(plan(120, Some((120.0, 120, true)), 135), Plan::Full(120));
        assert_eq!(plan(120, Some((500.0, 120, true)), 135), Plan::Full(120));
    }

    #[test]
    fn soon_after_keeps_only_whats_new() {
        assert_eq!(plan(120, Some((30.0, 120, true)), 135), Plan::NewPart(30));
        assert_eq!(plan(120, Some((30.2, 120, true)), 135), Plan::NewPart(31));
        assert_eq!(plan(120, Some((10.0, 120, false)), 135), Plan::NewPart(10));
        assert_eq!(plan(120, Some((119.5, 120, true)), 135), Plan::NewPart(120));
    }

    #[test]
    fn under_ten_seconds_makes_the_last_clip_longer() {
        assert_eq!(plan(120, Some((6.0, 120, true)), 135), Plan::Extend(126));
        assert_eq!(plan(120, Some((0.4, 120, true)), 135), Plan::Extend(121));
        assert_eq!(plan(60, Some((9.9, 60, true)), 75), Plan::Extend(70));
    }

    #[test]
    fn when_it_cant_grow_a_short_clip_not_a_tiny_one() {
        // Out of reach of the buffer, or not allowed (an auto clip, being uploaded).
        assert_eq!(plan(120, Some((6.0, 130, true)), 135), Plan::NewPart(10));
        assert_eq!(plan(120, Some((6.0, 120, false)), 135), Plan::NewPart(10));
        assert_eq!(plan(8, Some((3.0, 8, false)), 13), Plan::NewPart(8));
    }

    #[test]
    fn a_clock_going_back_saves_as_always() {
        assert_eq!(plan(120, Some((-1.0, 120, true)), 135), Plan::Full(120));
        assert_eq!(plan(120, Some((f64::NAN, 120, true)), 135), Plan::Full(120));
    }

    #[test]
    fn notes_which_clip_follows_which() {
        let dir = std::env::temp_dir().join(format!("hs-continues-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        note(&dir, Path::new("C:/c/Game/B.mkv"), Path::new("C:/c/Game/A clip.mkv")).unwrap();
        assert_eq!(load(&dir).get("b.mkv").map(String::as_str), Some("A clip.mkv"));
        assert_eq!(joining_path(Path::new("C:/c/Game/A.mkv")), PathBuf::from("C:/c/Game/.joining-A.mkv"));
        let _ = fs::remove_dir_all(&dir);
    }
}
