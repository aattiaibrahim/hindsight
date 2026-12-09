//! Agent (Valorant) and operator (Siege) icons for the editor's lobby, downloaded once and
//! kept on this PC.
//!
//! Valorant: valorant-api.com's agent list (no key; unofficial, not made by Riot) names each
//! agent's icon. Siege: the r6operators icon set (MIT, not made by Ubisoft) on jsDelivr, one
//! SVG per operator, named by its plain-letters name ("jager", "tubarao").

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde_json::Value;

const VALORANT_AGENTS: &str = "https://valorant-api.com/v1/agents?isPlayableCharacter=true";
const SIEGE_ICONS: &str = "https://cdn.jsdelivr.net/npm/r6operators@2.12.0/dist/icons/";
/// An agent missing from the list (a new one) asks for it again after this long; an icon
/// that couldn't be had is tried again after this long too.
const RETRY: Duration = Duration::from_secs(24 * 3600);
/// Valorant's icons are up to about 650 KB each.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

/// A name in plain lowercase letters and digits: accents folded, the rest left out
/// ("Jäger" → "jager", "KAY/O" → "kayo", "Nøkk" → "nokk").
pub fn plain(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn fresh(p: &Path) -> bool {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age < RETRY)
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let r = crate::streamers::http_client()?.get(url).send().map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("{url}: {}", r.status()));
    }
    if r.content_length().is_some_and(|n| n > MAX_BYTES) {
        return Err(format!("{url}: too big"));
    }
    let b = r.bytes().map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX_BYTES {
        return Err(format!("{url}: too big"));
    }
    Ok(b.to_vec())
}

/// What's an icon: a PNG, or an SVG (shown as an image, where scripts don't run).
fn is_png(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n\x1a\n")
}
fn is_svg(b: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&b[..b.len().min(400)]).to_lowercase();
    head.contains("<svg")
}

/// Write via a temporary file, so a half-written icon is never shown.
fn keep(file: &Path, b: &[u8]) {
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = file.with_extension("part");
    if std::fs::write(&tmp, b).is_ok() {
        let _ = std::fs::rename(&tmp, file);
    }
}

/// Valorant's agent list as plain name → icon address.
fn valorant_list(dir: &Path, wanted: &[String], network: bool) -> BTreeMap<String, String> {
    let file = dir.join("valorant").join("agents.json");
    let parse = |b: &[u8]| -> BTreeMap<String, String> {
        let v: Value = serde_json::from_slice(b).unwrap_or(Value::Null);
        v["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| {
                let name = plain(a["displayName"].as_str()?);
                let url = a["displayIconSmall"].as_str().or(a["displayIcon"].as_str())?;
                (!name.is_empty() && url.starts_with("https://media.valorant-api.com/")).then(|| (name, url.to_string()))
            })
            .collect()
    };
    let have = std::fs::read(&file).map(|b| parse(&b)).unwrap_or_default();
    let missing = wanted.iter().any(|w| !have.contains_key(&plain(w)));
    if !network || !missing || fresh(&file) {
        return have;
    }
    match get(VALORANT_AGENTS) {
        Ok(b) if !parse(&b).is_empty() => {
            keep(&file, &b);
            parse(&b)
        }
        _ => {
            // Not again for a day: touch what's there (or note that it failed).
            keep(&file, &std::fs::read(&file).unwrap_or_else(|_| b"{}".to_vec()));
            have
        }
    }
}

/// Icons for these agents (Valorant) or operators (Siege): name → file. Missing ones are
/// downloaded with `network`; one that can't be had is tried again a day later.
pub fn icons(dir: &Path, game: &str, names: &[String], network: bool) -> BTreeMap<String, PathBuf> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let siege = game == "siege";
    let sub = dir.join(if siege { "siege" } else { "valorant" });
    let list = if siege { BTreeMap::new() } else { valorant_list(dir, names, network) };
    let mut out = BTreeMap::new();
    for name in names {
        let id = plain(name);
        if id.is_empty() || out.contains_key(name) {
            continue;
        }
        let file = sub.join(format!("{id}.{}", if siege { "svg" } else { "png" }));
        if file.is_file() {
            out.insert(name.clone(), file);
            continue;
        }
        let failed = sub.join(format!("{id}.none"));
        if !network || fresh(&failed) {
            continue;
        }
        let url = if siege { Some(format!("{SIEGE_ICONS}{id}.svg")) } else { list.get(&id).cloned() };
        let Some(url) = url else { continue };
        match get(&url) {
            Ok(b) if (siege && is_svg(&b)) || (!siege && is_png(&b)) => {
                keep(&file, &b);
                let _ = std::fs::remove_file(&failed);
                out.insert(name.clone(), file);
            }
            _ => keep(&failed, b""),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names() {
        assert_eq!(plain("Jäger"), "jager");
        assert_eq!(plain("TUBARÃO"), "tubarao");
        assert_eq!(plain("Capitão"), "capitao");
        assert_eq!(plain("Nøkk"), "nokk");
        assert_eq!(plain("Skopós"), "skopos");
        assert_eq!(plain("KAY/O"), "kayo");
        assert_eq!(plain("../evil"), "evil", "never a path");
    }

    #[test]
    fn only_real_icons_and_whats_kept() {
        assert!(is_png(b"\x89PNG\r\n\x1a\nrest") && !is_png(b"<html>"));
        assert!(is_svg(b"<?xml version=\"1.0\"?><svg xmlns=\"x\"></svg>") && !is_svg(b"Not Found"));
        let dir = std::env::temp_dir().join(format!("hindsight-agent-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        keep(&dir.join("siege").join("jager.svg"), b"<svg/>");
        keep(&dir.join("siege").join("ghost.none"), b"");
        // Without the network: what's here, and nothing for the rest.
        let got = icons(&dir, "siege", &["Jäger".into(), "Ghost".into(), "Thermite".into()], false);
        assert_eq!(got.keys().collect::<Vec<_>>(), ["Jäger"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// cargo test --lib agent_icons::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        let dir = std::env::temp_dir().join("hindsight-agent-icons-live");
        let _ = std::fs::remove_dir_all(&dir);
        let v = icons(&dir, "valorant", &["Jett".into(), "KAY/O".into(), "Clove".into()], true);
        let s = icons(&dir, "siege", &["Jäger".into(), "Tubarão".into(), "Thermite".into(), "Sledge".into()], true);
        println!("{v:?}\n{s:?}");
        assert_eq!(v.len(), 3);
        assert!(s.len() >= 3);
    }
}
