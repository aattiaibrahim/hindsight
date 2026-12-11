//! Bring your own clips in from medal.tv.
//!
//! You sign in to Medal in a Hindsight window (Medal's own page: your password goes
//! to Medal, never to Hindsight). Its "medal-auth" cookie says which account that is.
//! The list comes from the same call medal.tv's profile page makes, and only clips
//! whose poster is that account are kept, so this imports your clips and nobody
//! else's. Each clip is the file Medal stored when it was uploaded (no watermark:
//! Medal adds that only to copies made with its Download button). Downloads go one
//! at a time with a pause between them, so Medal's servers aren't hammered.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const SITE: &str = "https://medal.tv";
pub const SIGN_IN_URL: &str = "https://medal.tv/login";
const PAGE: usize = 100;
/// Enough for anyone's Medal account; stops a runaway loop if the site changes.
const MAX_PAGES: usize = 100;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub user_id: String,
    pub name: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    pub title: String,
    pub game: String,
    /// When it was recorded, in ms since 1970.
    pub created: i64,
    pub seconds: f64,
    /// 0 public, 1 unlisted, 2 or more private.
    pub privacy: u8,
    pub width: u32,
    pub height: u32,
    pub thumb: String,
    /// Imported before and still where it was put.
    pub have: bool,
    #[serde(skip)]
    pub url: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current: String,
    pub imported: usize,
    pub failed: Vec<(String, String)>,
    pub finished: bool,
    pub stopped: bool,
    /// Medal ids now in your library (imported this run, or found already there), so the
    /// picker can mark them as it goes.
    pub done_ids: Vec<String>,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

pub fn running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
}

// ---------- who's signed in ----------

/// Standard or URL-safe base64, padding optional.
fn b64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The account id inside Medal's "medal-auth" cookie (base64 JSON with a userId).
/// Medal gives every visitor a guest one before they sign in (registeredUser false):
/// that's not an account with clips, so it counts as not signed in.
pub fn user_of_auth(cookie_value: &str) -> Option<String> {
    let raw = percent_decode(cookie_value.trim().trim_matches('"'));
    let json: Value = serde_json::from_slice(&b64(&raw)?).ok()?;
    if json.get("registeredUser").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let id = match json.get("userId")? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then_some(id)
}

/// medal.tv's cookies as a Cookie header, and the signed-in account's id if any.
pub fn session(cookies: &[(String, String)]) -> (String, Option<String>) {
    let header = cookies.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; ");
    let user = cookies.iter().find(|(n, _)| n == "medal-auth").and_then(|(_, v)| user_of_auth(v));
    (header, user)
}

fn client(timeout: u64) -> Result<reqwest::blocking::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout))
        .user_agent(concat!("Hindsight/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

fn get_json(c: &reqwest::blocking::Client, url: &str, cookie: &str) -> Result<Value, String> {
    let r = c.get(url).header("Cookie", cookie).header("Accept", "application/json").send().map_err(|e| format!("Couldn't reach Medal: {e}"))?;
    let status = r.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err("Medal didn't accept the sign-in. Sign in to Medal again.".into());
    }
    if !status.is_success() {
        return Err(format!("Medal answered {status}. Try again later."));
    }
    r.json::<Value>().map_err(|_| "Medal sent something Hindsight doesn't understand. It may have changed its site.".to_string())
}

/// The signed-in account's name, for "Signed in to Medal as …".
pub fn account(cookie: &str, user: &str) -> Result<Account, String> {
    let c = client(20)?;
    let u = get_json(&c, &format!("{SITE}/api/users/{user}"), cookie)?;
    let name = ["userName", "displayName"].iter().find_map(|k| u.get(*k).and_then(Value::as_str)).unwrap_or(user).to_string();
    Ok(Account { user_id: user.to_string(), name })
}

// ---------- the list ----------

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

fn id_text(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The clips on one page of Medal's list that are this account's own videos.
pub fn parse_page(page: &Value, me: &str) -> Vec<Clip> {
    let Some(items) = page.as_array() else { return vec![] };
    items
        .iter()
        .filter_map(|v| {
            // Only your own clips: a clip with no poster, or someone else's, is left out.
            if id_text(v.get("poster").and_then(|p| p.get("userId"))).as_deref() != Some(me) {
                return None;
            }
            let id = text(v, "contentId");
            let url = text(v, "contentUrl");
            if id.is_empty() || !url.starts_with("https://") {
                return None;
            }
            let game = v
                .get("category")
                .and_then(|c| c.get("categoryName"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Other")
                .to_string();
            let num = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            let created = v.get("created").and_then(Value::as_i64).or_else(|| v.get("contentUploadedAt").and_then(Value::as_i64)).unwrap_or(0);
            Some(Clip {
                id,
                title: text(v, "contentTitle"),
                game,
                created,
                seconds: num("videoLengthSeconds"),
                privacy: num("privacy").clamp(0.0, 9.0) as u8,
                width: num("sourceWidth") as u32,
                height: num("sourceHeight") as u32,
                thumb: ["thumbnail480p", "thumbnailUrl"].iter().map(|k| text(v, k)).find(|s| s.starts_with("https://")).unwrap_or_default(),
                have: false,
                url,
            })
        })
        .collect()
}

/// Every clip of yours on Medal, newest first, a page at a time.
pub fn list(cookie: &str, me: &str) -> Result<Vec<Clip>, String> {
    let c = client(30)?;
    let mut all: Vec<Clip> = Vec::new();
    for page in 0..MAX_PAGES {
        let url = format!("{SITE}/api/content?userId={me}&limit={PAGE}&offset={}&sortDirection=DESC", page * PAGE);
        let v = get_json(&c, &url, cookie)?;
        let n = v.as_array().map_or(0, Vec::len);
        for clip in parse_page(&v, me) {
            if !all.iter().any(|x| x.id == clip.id) {
                all.push(clip);
            }
        }
        if n < PAGE {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(all)
}

// ---------- what's been imported ----------

fn record_file(data: &Path) -> PathBuf {
    data.join("medal-imported.json")
}

pub fn imported(data: &Path) -> BTreeMap<String, String> {
    std::fs::read(record_file(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn remember(data: &Path, id: &str, path: &Path) {
    let mut m = imported(data);
    m.insert(id.to_string(), path.to_string_lossy().into_owned());
    if let Ok(b) = serde_json::to_vec_pretty(&m) {
        let tmp = record_file(data).with_extension("json.tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(&tmp, record_file(data));
        }
    }
}

/// An import that was cut short (Hindsight closed or crashed): the clips still to do,
/// and the half-downloaded file of the one it was on. Gone once an import ends.
#[derive(Serialize, Deserialize, Default)]
struct Pending {
    ids: Vec<String>,
    part: Option<String>,
}

fn pending_file(data: &Path) -> PathBuf {
    data.join("medal-pending.json")
}

fn read_pending(data: &Path) -> Pending {
    std::fs::read(pending_file(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_pending(data: &Path, p: &Pending) {
    if let Ok(b) = serde_json::to_vec(p) {
        let tmp = pending_file(data).with_extension("json.tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(&tmp, pending_file(data));
        }
    }
}

/// The clips an import that was cut short still had to do.
pub fn pending(data: &Path) -> Vec<String> {
    if RUNNING.load(Ordering::SeqCst) {
        return Vec::new();
    }
    read_pending(data).ids
}

/// Forgets an import that was cut short, and deletes the half-downloaded clip it left.
pub fn clear_pending(data: &Path) {
    if let Some(part) = read_pending(data).part {
        let _ = std::fs::remove_file(part);
    }
    let _ = std::fs::remove_file(pending_file(data));
}

/// Marks clips already imported. Imported means imported, wherever the file is now:
/// "Free up space" moves clips to the NAS, and a clip can be renamed or moved, so its
/// first path isn't looked for (that offered 468 clips already on the NAS again).
pub fn mark_have(clips: &mut [Clip], data: &Path) {
    let m = imported(data);
    for c in clips {
        c.have = m.contains_key(&c.id);
    }
}

// ---------- where a clip goes ----------

/// A clip's Medal title worth keeping as its Hindsight title: not empty, not just the
/// game's name, not "Untitled". Kept as Medal has it (up to 100 characters).
pub fn title_of(clip: &Clip) -> Option<String> {
    let t = clip.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let k = crate::consolidate::game_key(&crate::consolidate::safe_name(&t));
    if k.is_empty() || k == crate::consolidate::game_key(&clip.game) || k.starts_with("untitled") {
        return None;
    }
    Some(t.chars().take(100).collect::<String>().trim_end().to_string())
}

/// Clips folder/<game folder>/<name from your template>.mp4, like a clip
/// Hindsight saved at the time it was recorded. Reuses a game folder spelled
/// differently ("VALORANT" and "Valorant" share one).
pub fn destination(clips_dir: &Path, folder_names: &BTreeMap<String, String>, template: &str, pc: &str, clip: &Clip) -> PathBuf {
    let key = crate::consolidate::game_key(&clip.game);
    let folder = folder_names.get(&key).cloned().or_else(|| {
        std::fs::read_dir(clips_dir).ok()?.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| crate::consolidate::game_key(n) == key)
    });
    let folder = crate::consolidate::safe_name(&folder.unwrap_or_else(|| clip.game.clone()));
    let when = chrono::DateTime::from_timestamp_millis(clip.created).map(|t| t.with_timezone(&chrono::Local)).unwrap_or_else(chrono::Local::now);
    let stem = crate::naming::file_stem(template, &folder, false, when, pc);
    let dir = clips_dir.join(&folder);
    let mut p = dir.join(format!("{stem}.mp4"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).mp4"));
        n += 1;
    }
    p
}

// ---------- downloading ----------

/// Downloads one clip to `to` (via a .part file), checking it really is a video.
fn download(c: &reqwest::blocking::Client, url: &str, to: &Path) -> Result<(), String> {
    let mut r = c.get(url).send().map_err(|e| format!("Couldn't reach Medal: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("Medal answered {}", r.status()));
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = to.with_extension("mp4.part");
    let res = (|| {
        let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut head = [0u8; 12];
        let mut got = 0usize;
        let mut buf = vec![0u8; 1 << 16];
        let mut total = 0u64;
        loop {
            if STOP.load(Ordering::SeqCst) {
                return Err("stopped".to_string());
            }
            let n = r.read(&mut buf).map_err(|e| format!("The download broke off: {e}"))?;
            if n == 0 {
                break;
            }
            if got < head.len() {
                let k = (head.len() - got).min(n);
                head[got..got + k].copy_from_slice(&buf[..k]);
                got += k;
            }
            f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            total += n as u64;
        }
        f.flush().map_err(|e| e.to_string())?;
        drop(f);
        // An MP4 says "ftyp" in its first box; Medal's error pages don't.
        if total < 10_000 || &head[4..8] != b"ftyp" {
            return Err("Medal didn't send a video file".to_string());
        }
        std::fs::rename(&part, to).map_err(|e| e.to_string())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    res
}

pub struct Job<'a> {
    pub clips: Vec<Clip>,
    pub clips_dir: PathBuf,
    pub folder_names: BTreeMap<String, String>,
    pub template: String,
    pub pc: String,
    pub data: PathBuf,
    /// Lists the clips again, for fresh links if Medal's have run out.
    pub relist: &'a dyn Fn() -> Result<Vec<Clip>, String>,
}

/// Imports the clips one at a time. `progress` is called before and after each;
/// `added` with each new file and its title. What's left is kept in medal-pending.json
/// while it runs, so an import cut short by a crash can be resumed.
pub fn import(job: Job, mut progress: impl FnMut(&Progress), mut added: impl FnMut(&Path, Option<String>)) -> Progress {
    let mut p = Progress { total: job.clips.len(), ..Default::default() };
    if RUNNING.swap(true, Ordering::SeqCst) {
        p.failed.push(("".into(), "An import from Medal is already running.".into()));
        p.finished = true;
        return p;
    }
    STOP.store(false, Ordering::SeqCst);
    let c = match client(900) {
        Ok(c) => c,
        Err(e) => {
            p.failed.push(("".into(), e));
            p.finished = true;
            RUNNING.store(false, Ordering::SeqCst);
            return p;
        }
    };
    let keep = !job.data.as_os_str().is_empty();
    let mut pend = Pending::default();
    if keep {
        // A clip half-downloaded when an earlier import was cut short.
        clear_pending(&job.data);
        let have = imported(&job.data);
        pend.ids = job.clips.iter().filter(|c| !have.contains_key(&c.id)).map(|c| c.id.clone()).collect();
        write_pending(&job.data, &pend);
    }
    let mut fresh: Option<Vec<Clip>> = None;
    for clip in &job.clips {
        if STOP.load(Ordering::SeqCst) {
            p.stopped = true;
            break;
        }
        p.current = if clip.title.is_empty() { clip.game.clone() } else { clip.title.clone() };
        progress(&p);
        if job.data.as_os_str().len() > 0 && imported(&job.data).contains_key(&clip.id) {
            p.done += 1;
            p.done_ids.push(clip.id.clone());
            continue;
        }
        let to = destination(&job.clips_dir, &job.folder_names, &job.template, &job.pc, clip);
        if keep {
            pend.part = Some(to.with_extension("mp4.part").to_string_lossy().into_owned());
            write_pending(&job.data, &pend);
        }
        let mut r = download(&c, &clip.url, &to);
        // Medal's links run out after a while: list again once and retry with a fresh one.
        if r.as_ref().is_err_and(|e| e.starts_with("Medal answered")) {
            if fresh.is_none() {
                fresh = (job.relist)().ok();
            }
            if let Some(url) = fresh.as_ref().and_then(|f| f.iter().find(|x| x.id == clip.id)).map(|x| x.url.clone()) {
                r = download(&c, &url, &to);
            }
        }
        match r {
            Ok(()) => {
                let when = std::time::UNIX_EPOCH + Duration::from_millis(clip.created.max(0) as u64);
                if clip.created > 0 {
                    crate::library::set_dates(&to, (when, Some(when)));
                }
                remember(&job.data, &clip.id, &to);
                p.imported += 1;
                p.done_ids.push(clip.id.clone());
                added(&to, title_of(clip));
            }
            Err(e) if e == "stopped" => {
                p.stopped = true;
                break;
            }
            Err(e) => p.failed.push((p.current.clone(), e)),
        }
        if keep {
            pend.ids.retain(|x| *x != clip.id);
            pend.part = None;
            write_pending(&job.data, &pend);
        }
        p.done += 1;
        progress(&p);
        // A gentle pace: one clip, then a short pause.
        std::thread::sleep(Duration::from_millis(800));
    }
    // Finished or stopped on purpose: nothing to resume.
    if keep {
        clear_pending(&job.data);
    }
    p.finished = true;
    progress(&p);
    RUNNING.store(false, Ordering::SeqCst);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auth(json: &str) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let b = json.as_bytes();
        let mut s = String::new();
        for ch in b.chunks(3) {
            let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                s.push(if i <= ch.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        s.replace('=', "%3D")
    }

    #[test]
    fn reads_the_account_from_medals_cookie() {
        assert_eq!(user_of_auth(&auth(r#"{"userId":"178182818","key":"x","registeredUser":true}"#)).as_deref(), Some("178182818"));
        assert_eq!(user_of_auth(&auth(r#"{"userId":42,"registeredUser":true}"#)).as_deref(), Some("42"));
        // The guest sign-in Medal gives every visitor before they log in.
        assert_eq!(user_of_auth(&auth(r#"{"userId":"1109714153","registeredUser":false}"#)), None);
        assert_eq!(user_of_auth(&auth(r#"{"userId":"7"}"#)), None);
        assert_eq!(user_of_auth(&auth(r#"{"key":"x","registeredUser":true}"#)), None);
        assert_eq!(user_of_auth(&auth(r#"{"userId":"../x","registeredUser":true}"#)), None);
        assert_eq!(user_of_auth("not base64 !"), None);
        let (header, user) = session(&[("a".into(), "1".into()), ("medal-auth".into(), auth(r#"{"userId":"7","registeredUser":true}"#))]);
        assert!(header.starts_with("a=1; medal-auth="));
        assert_eq!(user.as_deref(), Some("7"));
    }

    #[test]
    fn keeps_only_your_own_clips() {
        let page: Value = serde_json::from_str(
            r#"[
            {"contentId":"a","contentUrl":"https://cdn.medal.tv/a.mp4","contentTitle":"reigning hell","category":{"categoryName":"Overwatch 2"},
             "created":1764666238554,"videoLengthSeconds":11.35,"privacy":1,"sourceWidth":1920,"sourceHeight":1080,"poster":{"userId":"7"}},
            {"contentId":"b","contentUrl":"https://cdn.medal.tv/b.mp4","poster":{"userId":"8"}},
            {"contentId":"c","contentUrl":"https://cdn.medal.tv/c.mp4"},
            {"contentId":"d","contentUrl":"","poster":{"userId":7}},
            {"contentId":"e","contentUrl":"https://cdn.medal.tv/e.mp4","poster":{"userId":7}}
        ]"#,
        )
        .unwrap();
        let got = parse_page(&page, "7");
        assert_eq!(got.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["a", "e"]);
        assert_eq!((got[0].game.as_str(), got[0].privacy, got[0].width), ("Overwatch 2", 1, 1920));
        assert_eq!(got[1].game, "Other");
    }

    #[test]
    fn names_clips_like_hindsight_does() {
        use chrono::TimeZone;
        let dir = std::env::temp_dir().join(format!("hs-medal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("VALORANT")).unwrap();
        let mut c = Clip {
            id: "x".into(),
            title: "how did i pull this off | Clove ULT".into(),
            game: "Valorant".into(),
            created: chrono::Local.with_ymd_and_hms(2024, 3, 5, 14, 5, 33).unwrap().timestamp_millis(),
            seconds: 1.0,
            privacy: 0,
            width: 0,
            height: 0,
            thumb: String::new(),
            have: false,
            url: String::new(),
        };
        let p = destination(&dir, &BTreeMap::new(), "{game} {date} {time}", "", &c);
        // The title isn't in the name: it's the clip's Hindsight title instead.
        assert_eq!(p, dir.join("VALORANT").join("VALORANT 2024-03-05 14-05-33.mp4"));
        assert_eq!(title_of(&c).as_deref(), Some("how did i pull this off | Clove ULT"));
        c.title = "  Valorant ".into();
        assert_eq!(title_of(&c), None);
        c.title = "Untitled clip".into();
        assert_eq!(title_of(&c), None);
        std::fs::write(&p, b"x").unwrap();
        assert!(destination(&dir, &BTreeMap::new(), "{game} {date} {time}", "", &c).ends_with("VALORANT 2024-03-05 14-05-33 (2).mp4"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_clip_moved_to_the_nas_still_counts_as_imported() {
        let dir = std::env::temp_dir().join(format!("hs-medal-have-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Imported to a path that's gone since (moved to the NAS, renamed...).
        remember(&dir, "a", &dir.join("gone").join("clip.mp4"));
        let clip = |id: &str| Clip { id: id.into(), title: String::new(), game: "Valorant".into(), created: 0, seconds: 1.0, privacy: 0, width: 0, height: 0, thumb: String::new(), have: false, url: String::new() };
        let mut clips = vec![clip("a"), clip("b")];
        mark_have(&mut clips, &dir);
        assert!(clips[0].have, "not offered again");
        assert!(!clips[1].have);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_import_cut_short_can_be_resumed() {
        let dir = std::env::temp_dir().join(format!("hs-medal-pend-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // What a crash leaves: two clips to do, and a half-downloaded file.
        let part = dir.join("Valorant 2024-03-05 14-05-33.mp4.part");
        std::fs::write(&part, b"half").unwrap();
        write_pending(&dir, &Pending { ids: vec!["a".into(), "b".into()], part: Some(part.to_string_lossy().into_owned()) });
        assert_eq!(pending(&dir), vec!["a".to_string(), "b".to_string()]);
        clear_pending(&dir);
        assert!(pending(&dir).is_empty());
        assert!(!part.exists(), "the half-downloaded file goes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With your own Medal sign-in: HS_MEDAL_COOKIES names a file holding medal.tv's
    /// cookies as a Cookie header. Lists your clips and imports the newest hidden one.
    #[test]
    #[ignore]
    fn live_imports_one_of_your_medal_clips() {
        let Ok(f) = std::env::var("HS_MEDAL_COOKIES") else { return };
        let header = std::fs::read_to_string(f).unwrap().trim().to_string();
        let cookies: Vec<(String, String)> = header.split("; ").filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let (cookie, user) = session(&cookies);
        let user = user.expect("signed in");
        let a = account(&cookie, &user).unwrap();
        println!("account: {} ({})", a.name, a.user_id);
        let clips = list(&cookie, &user).unwrap();
        let hidden = clips.iter().filter(|c| c.privacy > 0).count();
        println!("{} clips, {} unlisted or private, games: {:?}", clips.len(), hidden, clips.iter().map(|c| c.game.as_str()).collect::<std::collections::BTreeSet<_>>());
        let pick = clips.iter().find(|c| c.privacy > 0).cloned().unwrap();
        let dir = std::env::temp_dir().join(format!("hs-medal-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let relist = || list(&cookie, &user);
        let job = Job { clips: vec![pick.clone()], clips_dir: dir.join("clips"), folder_names: BTreeMap::new(), template: crate::naming::DEFAULT_TEMPLATE.into(), pc: String::new(), data: dir.clone(), relist: &relist };
        let mut files = vec![];
        let mut titles = vec![];
        let out = import(job, |_| {}, |p, t| {
            files.push(p.to_path_buf());
            titles.push(t);
        });
        println!("title: {:?}", titles[0]);
        assert!(!dir.join("medal-pending.json").exists());
        println!("imported {} failed {:?}", out.imported, out.failed);
        assert_eq!(out.imported, 1);
        let f = &files[0];
        println!("file: {} ({} bytes)", f.strip_prefix(&dir).unwrap().display(), std::fs::metadata(f).unwrap().len());
        let mut again = vec![pick];
        mark_have(&mut again, &dir);
        assert!(again[0].have);
        println!("KEEP {}", f.display());
    }
}
