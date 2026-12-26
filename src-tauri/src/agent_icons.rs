//! Agent (Valorant) and operator (Siege) icons for the editor's lobby, downloaded once and
//! kept on this PC.
//!
//! Valorant: valorant-api.com's agent list (no key; unofficial, not made by Riot) names each
//! agent's icon. Siege: the r6operators icon set (MIT, not made by Ubisoft) on jsDelivr, one
//! SVG per operator, named by its plain-letters name ("jager", "tubarao"). League: Riot's
//! Data Dragon (public, no key) lists each champion's square icon for the latest patch.
//! Deadlock: deadlock-api.com's hero list (no key; unofficial, not made by Valve).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde_json::Value;

const VALORANT_AGENTS: &str = "https://valorant-api.com/v1/agents?isPlayableCharacter=true";
const SIEGE_ICONS: &str = "https://cdn.jsdelivr.net/npm/r6operators@2.12.0/dist/icons/";
/// The same set's file list (jsDelivr's package listing), for getting every operator ahead of time.
const SIEGE_LIST: &str = "https://data.jsdelivr.com/v1/packages/npm/r6operators@2.12.0?structure=flat";
/// The whole set is looked over again (only missing icons downloaded) at most this often.
const PRELOAD_EVERY: Duration = Duration::from_secs(7 * 24 * 3600);
const DEADLOCK_HEROES: &str = "https://api.deadlock-api.com/v1/assets/heroes";
const DDRAGON: &str = "https://ddragon.leagueoflegends.com";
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

/// League's champions as plain name → icon address (Data Dragon, latest patch), kept as
/// that list in league/champions.json.
fn league_list(dir: &Path, wanted: &[String], network: bool) -> BTreeMap<String, String> {
    let file = dir.join("league").join("champions.json");
    let have: BTreeMap<String, String> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let missing = wanted.iter().any(|w| !have.contains_key(&plain(w)));
    if !network || !missing || fresh(&file) {
        return have;
    }
    let got = (|| -> Option<BTreeMap<String, String>> {
        let versions: Value = serde_json::from_slice(&get(&format!("{DDRAGON}/api/versions.json")).ok()?).ok()?;
        let v = versions.get(0)?.as_str()?;
        if v.is_empty() || !v.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        let list: Value = serde_json::from_slice(&get(&format!("{DDRAGON}/cdn/{v}/data/en_US/champion.json")).ok()?).ok()?;
        let out: BTreeMap<String, String> = list["data"]
            .as_object()?
            .values()
            .filter_map(|c| {
                let id = c["id"].as_str()?;
                let name = plain(c["name"].as_str()?);
                (!id.is_empty() && !name.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())).then(|| (name, format!("{DDRAGON}/cdn/{v}/img/champion/{id}.png")))
            })
            .collect();
        (!out.is_empty()).then_some(out)
    })();
    match got {
        Some(list) => {
            keep(&file, &serde_json::to_vec(&list).unwrap_or_default());
            list
        }
        None => {
            // Not again for a day: touch what's there (or note that it failed).
            keep(&file, &std::fs::read(&file).unwrap_or_else(|_| b"{}".to_vec()));
            have
        }
    }
}

/// Deadlock's heroes as plain name → icon address, kept as that list in deadlock/heroes.json.
fn deadlock_list(dir: &Path, wanted: &[String], network: bool) -> BTreeMap<String, String> {
    let file = dir.join("deadlock").join("heroes.json");
    let have: BTreeMap<String, String> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if !network || wanted.iter().all(|w| have.contains_key(&plain(w))) || fresh(&file) {
        return have;
    }
    let got = get(DEADLOCK_HEROES).map(|b| deadlock_icons(&b)).unwrap_or_default();
    // Couldn't be had: not again for a day, keeping what's there.
    let list = if got.is_empty() { have } else { got };
    keep(&file, &serde_json::to_vec(&list).unwrap_or_default());
    list
}

fn deadlock_icons(heroes: &[u8]) -> BTreeMap<String, String> {
    let v: Value = serde_json::from_slice(heroes).unwrap_or(Value::Null);
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| Some((plain(h["name"].as_str()?), h["images"]["icon_image_small"].as_str()?.to_string())))
        .filter(|(name, url)| !name.is_empty() && url.starts_with("https://assets-bucket.deadlock-api.com/"))
        .collect()
}

/// League item pictures by item id, from the patch the champion list is for.
fn item_list(dir: &Path, ids: &[String], network: bool) -> BTreeMap<String, String> {
    let champions = league_list(dir, &["Ahri".into()], network);
    let Some(v) = champions.values().find_map(|u| u.split("/cdn/").nth(1)?.split('/').next()) else { return BTreeMap::new() };
    ids.iter().filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())).map(|i| (i.clone(), format!("{DDRAGON}/cdn/{v}/img/item/{i}.png"))).collect()
}

/// Icons for these agents (Valorant), champions (League), heroes (Deadlock), item ids ("items") or operators (Siege): name → file. Missing ones are
/// downloaded with `network`; one that can't be had is tried again a day later.
pub fn icons(dir: &Path, game: &str, names: &[String], network: bool) -> BTreeMap<String, PathBuf> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let siege = game == "siege";
    let league = game == "league";
    let items = game == "items";
    let deadlock = game == "deadlock";
    let sub = dir.join(if siege { "siege" } else if league { "league" } else if items { "items" } else if deadlock { "deadlock" } else { "valorant" });
    let list = if siege {
        BTreeMap::new()
    } else if league {
        league_list(dir, names, network)
    } else if items {
        item_list(dir, names, network)
    } else if deadlock {
        deadlock_list(dir, names, network)
    } else {
        valorant_list(dir, names, network)
    };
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

/// The operators in the set's file list: plain names from "/dist/icons/<name>.svg".
fn siege_names(list: &[u8]) -> Vec<String> {
    let v: Value = serde_json::from_slice(list).unwrap_or(Value::Null);
    let mut names: Vec<String> = v["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["name"].as_str()?.strip_prefix("/dist/icons/")?.strip_suffix(".svg").map(str::to_string))
        .filter(|n| !n.is_empty() && n.len() <= 32 && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Every Siege operator's icon, ahead of time, so a clip's lobby shows them straight
/// away instead of letters. At most once a week; only missing icons are downloaded, one
/// at a time, and it stops as soon as a game starts. How many icons are here after.
pub fn preload_siege(dir: &Path) -> usize {
    let marker = dir.join("siege").join("all.json");
    let fresh_enough = std::fs::metadata(&marker)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < PRELOAD_EVERY);
    if fresh_enough || crate::games::game_running() {
        return 0;
    }
    let names = match get(SIEGE_LIST) {
        Ok(b) => siege_names(&b),
        Err(_) => Vec::new(),
    };
    if names.is_empty() {
        // Not again for a week either way; the lobby still downloads what it needs.
        keep(&marker, b"[]");
        return 0;
    }
    let mut have = 0;
    for name in &names {
        if crate::games::game_running() {
            return have; // try the rest another time (no marker yet)
        }
        have += icons(dir, "siege", std::slice::from_ref(name), true).len();
    }
    keep(&marker, &serde_json::to_vec(&names).unwrap_or_default());
    have
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn siege_set_names_from_the_file_list() {
        let list = br#"{"files":[{"name":"/dist/icons/ace.svg"},{"name":"/dist/icons/jager.svg"},{"name":"/dist/icons/ace.svg"},
            {"name":"/dist/index.js"},{"name":"/dist/icons/../x.svg"},{"name":"/dist/icons/Bad Name.svg"},{"name":"/dist/icons/sub/y.svg"}]}"#;
        assert_eq!(siege_names(list), ["ace", "jager"]);
        assert!(siege_names(b"not json").is_empty());
    }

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

    #[test]
    fn item_pictures_follow_the_champions_patch() {
        let dir = std::env::temp_dir().join(format!("hindsight-item-icons-{}", std::process::id()));
        assert!(item_list(&dir, &["3031".into()], false).is_empty(), "no patch known yet");
        keep(&dir.join("league").join("champions.json"), br#"{"ahri":"https://ddragon.leagueoflegends.com/cdn/16.24.1/img/champion/Ahri.png"}"#);
        let got = item_list(&dir, &["3031".into(), "../x".into()], false);
        assert_eq!(got.into_iter().collect::<Vec<_>>(), [("3031".to_string(), "https://ddragon.leagueoflegends.com/cdn/16.24.1/img/item/3031.png".to_string())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deadlock_heroes_from_the_list() {
        let list = br#"[{"name":"Mo & Krill","images":{"icon_image_small":"https://assets-bucket.deadlock-api.com/a/krill_sm.png"}},
            {"name":"Elsewhere","images":{"icon_image_small":"https://example.com/x.png"}},{"name":"No picture","images":{}}]"#;
        assert_eq!(deadlock_icons(list).into_iter().collect::<Vec<_>>(), [("mokrill".to_string(), "https://assets-bucket.deadlock-api.com/a/krill_sm.png".to_string())]);
    }

    /// Every Siege operator ahead of time, then a second run does nothing (once a week).
    /// cargo test --lib agent_icons::tests::live_preload -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_preload() {
        let dir = std::env::temp_dir().join("hindsight-agent-icons-preload");
        let _ = std::fs::remove_dir_all(&dir);
        let t = std::time::Instant::now();
        let n = preload_siege(&dir);
        println!("{n} icons in {:.1} s", t.elapsed().as_secs_f64());
        assert!(n >= 70, "{n}");
        assert_eq!(preload_siege(&dir), 0, "not again within the week");
        let got = icons(&dir, "siege", &["Jäger".into(), "Tubarão".into(), "Deimos".into()], false);
        assert_eq!(got.len(), 3, "there without the network: {got:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// cargo test --lib agent_icons::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        let dir = std::env::temp_dir().join("hindsight-agent-icons-live");
        let _ = std::fs::remove_dir_all(&dir);
        let v = icons(&dir, "valorant", &["Jett".into(), "KAY/O".into(), "Clove".into()], true);
        let l = icons(&dir, "league", &["Wukong".into(), "Kai'Sa".into(), "Nunu & Willump".into(), "Ahri".into()], true);
        println!("{l:?}");
        assert_eq!(l.len(), 4);
        let s = icons(&dir, "siege", &["Jäger".into(), "Tubarão".into(), "Thermite".into(), "Sledge".into()], true);
        println!("{v:?}\n{s:?}");
        assert_eq!(v.len(), 3);
        assert!(s.len() >= 3);
    }
}
