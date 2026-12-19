//! Montage highlights without the screen-reading AI: the big moments in a clip by
//! its sound (gunfire bursts, explosions, you or your friends getting loud), where
//! you saved it (a replay ends where you pressed the key), and moments you marked
//! mid-game with the mark key. Seconds per clip, from the waveforms Studio caches.

use serde::Serialize;

use crate::audio_edit::Waveform;

/// Why a moment was picked. Several reasons can share one moment.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// A kill, from the exact times an auto clip saved (HINDSIGHT_KILLS).
    Kill,
    /// Pressed the mark key here.
    Marked,
    /// The replay was saved here (the end of a clip from the replay buffer).
    Saved,
    /// Several sharp, loud hits close together in the game sound.
    Gunfire,
    /// One big, long boom.
    Explosion,
    /// The microphone got much louder than usual (shouting).
    Mic,
    /// Discord got much louder than usual (friends shouting).
    Friends,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    /// The moment itself, seconds into the clip.
    pub at: f64,
    /// The part of the clip to use around it.
    pub start: f64,
    pub end: f64,
    pub reasons: Vec<Reason>,
    /// How strong a highlight it looks, for picking the best ones.
    pub score: f64,
}

/// What a track carries, from its name (Hindsight's, Medal's, OBS's…).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Game,
    Mic,
    Discord,
    Other,
}

pub fn roles(titles: &[String], tracks: usize) -> Vec<Role> {
    let named: Vec<Role> = (0..tracks)
        .map(|i| {
            let t = titles.get(i).map(|t| t.to_lowercase()).unwrap_or_default();
            if t.contains("mic") || t.contains("voice") {
                Role::Mic
            } else if t.contains("discord") {
                Role::Discord
            } else if t.contains("desktop") || t.contains("game") || t.contains("system") {
                Role::Game
            } else {
                Role::Other
            }
        })
        .collect();
    // No track named for the game (OBS's "Track 1", Medal's mix only): the first one is it,
    // unless it's the mic. An "All audio" mix (mic included) is only used when it's all there is.
    if !named.contains(&Role::Game) {
        let pick = (0..tracks).find(|&i| named[i] == Role::Other && !titles.get(i).is_some_and(|t| t.to_lowercase().contains("all")))
            .or_else(|| (0..tracks).find(|&i| named[i] == Role::Other));
        if let Some(i) = pick {
            let mut r = named;
            r[i] = Role::Game;
            return r;
        }
    }
    named
}

/// A level from the waveform (0–255 over -54..0 dBFS) in dB.
fn db(level: u8) -> f64 {
    level as f64 / 255.0 * 54.0 - 54.0
}

fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return -54.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[s.len() / 2]
}

/// Gunfire bursts and explosions in the game sound: (time, reason, strength).
pub fn game_events(w: &Waveform) -> Vec<(f64, Reason, f64)> {
    if w.step <= 0.0 || w.levels.len() < 10 {
        return Vec::new();
    }
    let d: Vec<f64> = w.levels.iter().map(|&l| db(l)).collect();
    let base = median(&d);
    // Hits: a jump of 9 dB or more over the last 0.15 s, well above the usual level.
    let mut hits: Vec<usize> = Vec::new();
    for i in 3..d.len() {
        let before = d[i - 3..i].iter().cloned().fold(f64::INFINITY, f64::min);
        if d[i] - before >= 9.0 && d[i] >= base + 10.0 && d[i] >= -26.0 && hits.last().is_none_or(|&h| i - h >= 2) {
            hits.push(i);
        }
    }
    let gap = (0.7 / w.step).round() as usize;
    let mut out = Vec::new();
    let mut i = 0;
    while i < hits.len() {
        let mut j = i;
        while j + 1 < hits.len() && hits[j + 1] - hits[j] <= gap {
            j += 1;
        }
        let (first, last) = (hits[i], hits[j]);
        let count = j - i + 1;
        let peak = d[first..=last.min(d.len() - 1)].iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        if count >= 3 {
            // The burst's middle is the moment.
            out.push(((first + last) as f64 / 2.0 * w.step, Reason::Gunfire, count as f64 + (peak - base) / 10.0));
        } else {
            // One boom that stays loud for half a second.
            let hold = d[first..].iter().take_while(|&&x| x >= base + 12.0).count() as f64 * w.step;
            if hold >= 0.5 && peak >= -14.0 {
                out.push((first as f64 * w.step, Reason::Explosion, 2.0 + hold + (peak - base) / 10.0));
            }
        }
        i = j + 1;
    }
    out
}

/// Stretches where a voice track is far louder than it usually is (shouting).
pub fn voice_events(w: &Waveform, reason: Reason) -> Vec<(f64, Reason, f64)> {
    if w.step <= 0.0 || w.levels.len() < 10 {
        return Vec::new();
    }
    let d: Vec<f64> = w.levels.iter().map(|&l| db(l)).collect();
    let base = median(&d).max(-50.0);
    let loud = |x: f64| x >= base + 18.0 && x >= -18.0;
    let need = (0.6 / w.step).ceil() as usize;
    let mut out = Vec::new();
    let mut i = 0;
    while i < d.len() {
        if !loud(d[i]) {
            i += 1;
            continue;
        }
        // Short dips (between words) don't end it.
        let mut j = i;
        let mut quiet = 0;
        while j + 1 < d.len() && quiet < 4 {
            j += 1;
            quiet = if loud(d[j]) { 0 } else { quiet + 1 };
        }
        let end = j - quiet;
        if end + 1 - i >= need {
            let peak = d[i..=end].iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            out.push((i as f64 * w.step, reason, 1.0 + (end + 1 - i) as f64 * w.step / 2.0 + (peak - base - 18.0) / 10.0));
        }
        i = end + 1;
    }
    out
}

/// Every moment in one clip, merged where they overlap, best first not implied
/// (in time order). `saved`: the clip came straight from a replay save.
/// `kills`: seconds from the start, from an auto clip.
pub fn moments(duration: f64, waves: &[Waveform], roles: &[Role], saved: bool, marks_from_end: &[f64], kills: &[f64]) -> Vec<Moment> {
    if !(duration.is_finite() && duration > 0.5) {
        return Vec::new();
    }
    let mut events: Vec<(f64, Reason, f64)> = Vec::new();
    for (w, r) in waves.iter().zip(roles) {
        match r {
            Role::Game => events.extend(game_events(w)),
            Role::Mic => events.extend(voice_events(w, Reason::Mic)),
            Role::Discord => events.extend(voice_events(w, Reason::Friends)),
            Role::Other => {}
        }
    }
    if saved {
        // The key is pressed just after the moment.
        events.push(((duration - 1.5).max(0.0), Reason::Saved, 4.0));
    }
    for m in marks_from_end {
        if m.is_finite() && *m >= 0.0 && *m <= duration + 2.0 {
            events.push(((duration - m).clamp(0.0, duration), Reason::Marked, 5.0));
        }
    }
    for k in kills {
        if k.is_finite() && *k >= 0.0 && *k <= duration {
            events.push((*k, Reason::Kill, 6.0));
        }
    }
    events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut out: Vec<Moment> = Vec::new();
    for (at, reason, strength) in events {
        // Some build-up before, a little after.
        let (start, end) = ((at - 4.0).max(0.0), (at + 3.0).min(duration));
        if let Some(last) = out.last_mut().filter(|m| start <= m.end - 1.0 && end - m.start <= 14.0) {
            last.end = last.end.max(end);
            if !last.reasons.contains(&reason) {
                last.reasons.push(reason);
            }
            if strength > last.score {
                last.at = at;
            }
            last.score += strength;
            continue;
        }
        out.push(Moment { at, start, end, reasons: vec![reason], score: strength });
    }
    for m in &mut out {
        m.reasons.sort();
        m.score = (m.score * 10.0).round() / 10.0;
    }
    out
}

/// Seconds-before-the-end of each mark, from the clip's HINDSIGHT_MARKS tag.
pub fn parse_marks(tag: &str) -> Vec<f64> {
    tag.split(',').filter_map(|s| s.trim().parse::<f64>().ok()).filter(|m| m.is_finite() && *m >= 0.0).collect()
}

/// Straight from a replay save: not a recording, not an edit (whose end isn't where
/// the key was pressed).
pub fn is_replay_save(name: &str) -> bool {
    let n = name.to_lowercase();
    !(n.contains(" recording") || n.contains("(trim") || n.contains("(cut") || n.contains("(montage") || n.starts_with("edits ") || n.contains("montage"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A waveform at 20 levels a second from (seconds, dB) stretches over a quiet bed.
    fn wave(len: f64, bed: f64, loud: &[(f64, f64, f64)]) -> Waveform {
        let step = 0.05;
        let n = (len / step) as usize;
        let lvl = |d: f64| (((d + 54.0) / 54.0).clamp(0.0, 1.0) * 255.0).round() as u8;
        let mut levels = vec![lvl(bed); n];
        for &(from, to, d) in loud {
            for (i, l) in levels.iter_mut().enumerate() {
                let t = i as f64 * step;
                if t >= from && t < to {
                    *l = lvl(d);
                }
            }
        }
        Waveform { step, levels }
    }

    #[test]
    fn a_burst_of_shots_is_gunfire_and_one_boom_is_an_explosion() {
        // Five shots 0.25 s apart at 20 s; one long boom at 40 s.
        let shots: Vec<(f64, f64, f64)> = (0..5).map(|k| (20.0 + k as f64 * 0.25, 20.1 + k as f64 * 0.25, -8.0)).collect();
        let mut loud = shots.clone();
        loud.push((40.0, 41.0, -6.0));
        let e = game_events(&wave(60.0, -40.0, &loud));
        assert_eq!(e.len(), 2, "{e:?}");
        assert_eq!(e[0].1, Reason::Gunfire);
        assert!((e[0].0 - 20.5).abs() < 0.3, "{e:?}");
        assert_eq!(e[1].1, Reason::Explosion);
        assert!((e[1].0 - 40.0).abs() < 0.1);
    }

    #[test]
    fn steady_loud_game_sound_is_not_a_highlight() {
        // Music or a constant engine: loud, but no jumps.
        assert!(game_events(&wave(60.0, -10.0, &[])).is_empty());
        // A single click, too short to be a boom.
        assert!(game_events(&wave(60.0, -40.0, &[(10.0, 10.05, -8.0)])).is_empty());
    }

    #[test]
    fn shouting_on_the_mic_counts_but_talking_does_not() {
        // Normal talk around -30 dB with short pauses; a shout of 1.5 s at 25 s.
        let mut loud: Vec<(f64, f64, f64)> = (0..30).map(|k| (k as f64 * 2.0, k as f64 * 2.0 + 1.2, -32.0)).collect();
        loud.push((25.0, 26.5, -6.0));
        let e = voice_events(&wave(60.0, -50.0, &loud), Reason::Mic);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!((e[0].0 - 25.0).abs() < 0.1);
    }

    #[test]
    fn moments_merge_and_the_save_and_marks_are_placed_from_the_end() {
        let game = wave(30.0, -40.0, &(0..4).map(|k| (26.0 + k as f64 * 0.3, 26.1 + k as f64 * 0.3, -8.0)).collect::<Vec<_>>());
        let mic = wave(30.0, -50.0, &[(27.0, 28.5, -6.0)]);
        let m = moments(30.0, &[game, mic], &[Role::Game, Role::Mic], true, &[20.0], &[]);
        assert_eq!(m.len(), 2, "{m:?}");
        // The mark, 20 s before the end.
        assert_eq!(m[0].reasons, vec![Reason::Marked]);
        assert!((m[0].at - 10.0).abs() < 1e-9);
        assert_eq!((m[0].start, m[0].end), (6.0, 13.0));
        // Shots, the shout and the save all at the end: one moment, every reason.
        assert_eq!(m[1].reasons, vec![Reason::Saved, Reason::Gunfire, Reason::Mic]);
        assert!(m[1].end <= 30.0 && m[1].start >= 21.0, "{m:?}");
        assert!(m[1].score > m[0].score);
    }

    #[test]
    fn kills_from_an_auto_clip_outrank_loud_sound() {
        let shots: Vec<_> = (0..4).map(|k| (10.0 + k as f64 * 0.3, 10.1 + k as f64 * 0.3, -8.0)).collect();
        let m = moments(60.0, &[wave(60.0, -40.0, &shots)], &[Role::Game], false, &[], &[40.0, 41.5, 99.0]);
        assert_eq!(m.len(), 2, "{m:?}");
        assert_eq!(m[1].reasons, vec![Reason::Kill]);
        assert!(m[1].score > m[0].score, "{m:?}");
    }

    #[test]
    fn a_long_clip_keeps_far_apart_moments_apart() {
        let shots = |t: f64| (0..3).map(move |k| (t + k as f64 * 0.3, t + 0.1 + k as f64 * 0.3, -8.0));
        let loud: Vec<_> = shots(10.0).chain(shots(40.0)).chain(shots(70.0)).collect();
        let m = moments(90.0, &[wave(90.0, -40.0, &loud)], &[Role::Game], false, &[], &[]);
        assert_eq!(m.len(), 3, "{m:?}");
        assert!(m.iter().all(|x| x.end - x.start <= 14.0));
    }

    #[test]
    fn track_roles_from_names() {
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(roles(&t(&["Desktop audio", "Microphone", "Discord audio"]), 3), vec![Role::Game, Role::Mic, Role::Discord]);
        assert_eq!(roles(&t(&["All audio", "Desktop audio", "Microphone"]), 3), vec![Role::Other, Role::Game, Role::Mic]);
        // OBS: unnamed tracks, the first is the game.
        assert_eq!(roles(&t(&["", ""]), 2), vec![Role::Game, Role::Other]);
        // Medal's mix only.
        assert_eq!(roles(&t(&["All Audio"]), 1), vec![Role::Game]);
        assert_eq!(roles(&[], 1), vec![Role::Game]);
    }

    /// What it finds in real clips: HINDSIGHT_MOMENT_CLIPS="a.mkv;b.mp4".
    #[test]
    #[ignore]
    fn live_moments() {
        crate::ffmpeg::init(None);
        let cache = std::env::temp_dir().join("rewind-moments-cache");
        for p in std::env::var("HINDSIGHT_MOMENT_CLIPS").unwrap_or_default().split(';').filter(|p| !p.is_empty()) {
            let info = crate::prepare::probe(p).unwrap();
            let titles = crate::library::track_titles(p);
            let waves = crate::audio_edit::waveforms(p, info.audio_tracks.min(8), &cache).unwrap();
            let r = roles(&titles, waves.len());
            let name = std::path::Path::new(p).file_name().unwrap().to_string_lossy().into_owned();
            let m = moments(info.duration, &waves, &r, is_replay_save(&name), &[], &[]);
            println!("{name}: {:.0}s {titles:?} {r:?}", info.duration);
            for x in m {
                println!("   {:6.1}s  {:5.1}-{:5.1}  {:?}  score {}", x.at, x.start, x.end, x.reasons, x.score);
            }
        }
    }

    #[test]
    fn marks_and_replay_saves() {
        assert_eq!(parse_marks("3.5, 12,x,-1"), vec![3.5, 12.0]);
        assert!(parse_marks("").is_empty());
        assert!(is_replay_save("VALORANT 2026-12-05 21-04-11.mkv"));
        assert!(!is_replay_save("VALORANT Recording 2026-12-05 21-04-11.mkv"));
        assert!(!is_replay_save("VALORANT 2026-12-05 21-04-11 (trim).mkv"));
        assert!(!is_replay_save("Montage 2026-12-05.mp4"));
    }
}
