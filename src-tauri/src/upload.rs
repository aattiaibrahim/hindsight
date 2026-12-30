//! Share a clip with a link, ShareX-style.
//!
//! 1. Prepare: Discord and most players only play H.264 MP4 inline, so an
//!    AV1/HEVC/MKV clip is turned into one (or squeezed under 20 MB for a
//!    Discord file upload). A clip that already fits is sent as it is.
//! 2. Upload to Catbox (permanent), Litterbox (temporary), a Discord webhook
//!    (posts the file into a channel) or Streamable, with progress.
//! 3. The link is copied to the clipboard and remembered for that clip. A
//!    link from Catbox/Litterbox/Streamable can also be posted to the webhook,
//!    which plays inline in Discord with no size limit and no Nitro.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Host {
    Catbox,
    Litterbox,
    Discord,
    Streamable,
}

impl Host {
    pub fn parse(s: &str) -> Option<Host> {
        match s {
            "catbox" => Some(Host::Catbox),
            "litterbox" => Some(Host::Litterbox),
            "discord" => Some(Host::Discord),
            "streamable" => Some(Host::Streamable),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Host::Catbox => "Catbox",
            Host::Litterbox => "Litterbox",
            Host::Discord => "Discord",
            Host::Streamable => "Streamable",
        }
    }
    /// Largest file the host takes (bytes).
    fn limit(self) -> u64 {
        match self {
            Host::Catbox => CATBOX_LIMIT,
            Host::Litterbox => 1_000 * 1_000_000,
            // Discord without Nitro or a boosted server: 20 MB.
            Host::Discord => 20 * 1024 * 1024,
            Host::Streamable => 250 * 1_000_000,
        }
    }
}

/// Where each host's API lives (tests point these at a local fake server).
#[derive(Clone)]
pub struct Endpoints {
    pub catbox: String,
    pub litterbox: String,
    pub streamable: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            catbox: "https://catbox.moe/user/api.php".into(),
            litterbox: "https://litterbox.catbox.moe/resources/internals/api.php".into(),
            streamable: "https://api.streamable.com/upload".into(),
        }
    }
}

/// What an upload needs besides the file.
#[derive(Clone, Default)]
pub struct Config {
    /// "1h" | "12h" | "24h" | "72h"
    pub litterbox_time: String,
    pub discord_webhook: Option<String>,
    pub streamable_email: String,
    pub streamable_password: Option<String>,
    /// Also post the link (from Catbox/Litterbox/Streamable) to the Discord webhook
    pub post_link_to_discord: bool,
    /// Shown above the clip in Discord, e.g. "VALORANT clip"
    pub message: String,
    /// Marked as a spoiler: Discord blurs it until clicked (file named SPOILER_…, links in || ||)
    pub spoiler: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub host: Host,
    pub url: String,
    /// ms since 1970
    pub at: i64,
    pub bytes: u64,
    /// Litterbox links stop working after this (ms since 1970)
    pub expires: Option<i64>,
}

/// A webhook address has to be one of Discord's, so a clip can't be sent anywhere else by mistake.
pub fn valid_webhook(url: &str) -> bool {
    ["https://discord.com/api/webhooks/", "https://discordapp.com/api/webhooks/", "https://canary.discord.com/api/webhooks/", "https://ptb.discord.com/api/webhooks/"]
        .iter()
        .any(|p| url.starts_with(p) && url.len() > p.len() + 10)
}

/// Make the file a host can take and Discord can play: H.264 MP4, under the size limit.
/// Returns the file to send (the clip itself when it already fits).
/// `shrink`: a clip over Catbox's limit is compressed to fit (Settings → Sharing, on by
/// default) instead of refused.
pub fn prepare(path: &str, host: Host, work: &Path, shrink: bool) -> Result<PathBuf, String> {
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    // Catbox keeps clips for good. A clip too big for it is compressed to fit (lower
    // quality on a long clip), or, with that off, refused: Litterbox, or trim it first.
    if host == Host::Catbox && size > host.limit() {
        if !shrink {
            return Err(too_big_for_catbox(size));
        }
        fs::create_dir_all(work).map_err(|e| e.to_string())?;
        let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "clip".into());
        let out = work.join(format!("{stem}.mp4"));
        let _ = fs::remove_file(&out);
        crate::library::compress_into(path, CATBOX_SHRINK_MB, out.clone(), &Default::default())?;
        let made = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        if made > host.limit() {
            let _ = fs::remove_file(&out);
            return Err(format!("Couldn't get the clip under {} MB for Catbox. Try Litterbox (up to 1 GB), or trim it first.", host.limit() / 1_000_000));
        }
        return Ok(out);
    }
    let p = crate::library::probe(path)?;
    let is_mp4 = Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
    let playable = p.codec == "h264" && is_mp4 && p.audio_tracks <= 1;
    if playable && size <= host.limit() {
        return Ok(PathBuf::from(path));
    }
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "clip".into());
    let out = work.join(format!("{stem}.mp4"));
    let _ = fs::remove_file(&out);
    if host == Host::Discord {
        // 18 MB target leaves room under Discord's 20 MB.
        crate::library::compress_into(path, 18, out.clone(), &Default::default())?;
    } else {
        crate::library::shareable_mp4(path, out.clone())?;
        let made = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        if host == Host::Catbox && made > host.limit() && !shrink {
            let _ = fs::remove_file(&out);
            return Err(too_big_for_catbox(made));
        }
        if made > host.limit() {
            let mb = (host.limit() / 1_000_000 * 9 / 10) as u32;
            let squeezed = work.join(format!("{stem} ({mb} MB).mp4"));
            crate::library::compress_into(path, mb, squeezed.clone(), &Default::default())?;
            let _ = fs::remove_file(&out);
            return Ok(squeezed);
        }
    }
    let made = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    if made > host.limit() {
        return Err(format!("Couldn't get the clip under {} MB for {}.", host.limit() / 1_000_000, host.label()));
    }
    Ok(out)
}

/// Just the clip's sound, as an MP3 the host takes ("Share sound only").
pub fn sound(path: &str, host: Host, work: &Path) -> Result<PathBuf, String> {
    if host == Host::Streamable {
        return Err("Streamable only takes videos. Pick another host for the sound.".into());
    }
    let secs = crate::library::probe(path)?.duration;
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "clip".into());
    let out = work.join(format!("{stem}.mp3"));
    let _ = fs::remove_file(&out);
    crate::library::audio_into(path, 0.0, 0.0, None, &Default::default(), if host == Host::Discord { discord_kbps(secs) } else { 256 }, out.clone())?;
    let made = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    if made > host.limit() {
        let _ = fs::remove_file(&out);
        return Err(format!("The sound alone is over {} MB, too big for {}. Try Litterbox, or trim it first.", host.limit() / 1_000_000, host.label()));
    }
    Ok(out)
}

/// The best quality that stays under 10 MB, which every Discord channel takes (smaller_for_discord).
fn discord_kbps(secs: f64) -> u32 {
    [256, 192, 128, 96].into_iter().find(|k| *k as f64 * 125.0 * secs < 9_500_000.0).unwrap_or(64)
}

/// Discord said the file is too big (its docs say 20 MB, but not whether webhooks get it):
/// a copy under the old 10 MB to send instead. None when that's not what went wrong, or
/// the file was already that small.
pub fn smaller_for_discord(error: &str, path: &str, sent_bytes: u64, work: &Path) -> Option<Result<PathBuf, String>> {
    if !error.starts_with("Discord upload failed") || !error.contains("(error 413") || sent_bytes <= 10 * 1024 * 1024 {
        return None;
    }
    crate::log!("[upload] Discord refused {sent_bytes} bytes as too big; sending it under 10 MB instead");
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "clip".into());
    let out = work.join("small").join(format!("{stem}.mp4"));
    Some(fs::create_dir_all(work.join("small")).map_err(|e| e.to_string()).and_then(|_| {
        let _ = fs::remove_file(&out);
        crate::library::compress_into(path, 9, out, &Default::default()).map(PathBuf::from)
    }))
}

/// Did Catbox fail in a way Litterbox may not (no link, an empty file, a server error,
/// no answer)? A short reason for the notice; None for the rest (too big, refused...).
pub fn catbox_trouble(error: &str) -> Option<&'static str> {
    if error.contains("the clip isn't there") {
        Some("Catbox came back empty")
    } else if error.contains("didn't send back a link") {
        Some("Catbox sent back no link")
    } else if error.contains("it's having trouble right now") {
        Some("Catbox is having trouble")
    } else if error.contains("couldn't connect") {
        Some("Catbox didn't answer")
    } else {
        None
    }
}

/// Catbox takes up to 200 MB.
pub const CATBOX_LIMIT: u64 = 200 * 1_000_000;
/// What a clip too big for Catbox is compressed to: 180 MiB (189 MB), room to spare.
const CATBOX_SHRINK_MB: u32 = 180;

fn too_big_for_catbox(bytes: u64) -> String {
    format!(
        "This clip is {} MB, and Catbox takes up to {} MB. Upload it to Litterbox (up to 1 GB) instead, or trim it first.",
        bytes.div_ceil(1_000_000),
        CATBOX_LIMIT / 1_000_000
    )
}

/// Counts bytes as reqwest reads the file, for a progress bar.
struct Progress<R> {
    inner: R,
    sent: u64,
    total: u64,
    last: Instant,
    report: Box<dyn FnMut(u64, u64) + Send>,
}

impl<R: Read> Read for Progress<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sent += n as u64;
        if self.last.elapsed() > Duration::from_millis(150) || n == 0 {
            self.last = Instant::now();
            (self.report)(self.sent, self.total);
        }
        Ok(n)
    }
}

/// The name a file is sent under: Discord shows one starting "SPOILER_" blurred until clicked.
pub fn upload_name(file: &Path, spoiler: bool) -> String {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "clip.mp4".into());
    if spoiler { format!("SPOILER_{name}") } else { name }
}

fn file_part(file: &Path, spoiler: bool, report: Box<dyn FnMut(u64, u64) + Send>) -> Result<reqwest::blocking::multipart::Part, String> {
    let total = fs::metadata(file).map_err(|e| e.to_string())?.len();
    let f = fs::File::open(file).map_err(|e| e.to_string())?;
    let name = upload_name(file, spoiler);
    reqwest::blocking::multipart::Part::reader_with_length(Progress { inner: f, sent: 0, total, last: Instant::now(), report }, total)
        .file_name(name)
        .mime_str(if crate::library::ext_of(file) == "mp3" { "audio/mpeg" } else { "video/mp4" })
        .map_err(|e| e.to_string())
}

fn client() -> Result<reqwest::blocking::Client, String> {
    // The same TLS setup as the updater (rustls with ring).
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        // Big files on slow connections take a while; give up only if nothing moves for long.
        .timeout(None)
        .user_agent(concat!("Hindsight/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

/// Puts a small picture (`kind`: png, jpg or webp) on Litterbox for 3 days: its address,
/// once it really opens.
pub fn send_picture(picture: Vec<u8>, kind: &str, ep: &Endpoints) -> Result<String, String> {
    use reqwest::blocking::multipart::{Form, Part};
    let len = picture.len() as u64;
    let mime = if kind == "jpg" { "image/jpeg".to_string() } else { format!("image/{kind}") };
    let part = Part::bytes(picture).file_name(format!("cover.{kind}")).mime_str(&mime).map_err(|e| e.to_string())?;
    let form = Form::new().text("reqtype", "fileupload").text("time", "72h").part("fileToUpload", part);
    let res = client()?.post(&ep.litterbox).timeout(Duration::from_secs(30)).multipart(form).send().map_err(|_| "Litterbox didn't take a cover: couldn't connect".to_string())?;
    let status = res.status();
    let url = res.text().unwrap_or_default().trim().to_string();
    if !status.is_success() {
        return Err(format!("Litterbox didn't take a cover (error {})", status.as_u16()));
    }
    // Discord takes addresses up to 256 characters.
    if !url.starts_with("http") || url.len() > 256 {
        return Err("Litterbox didn't send back a link for a cover".into());
    }
    check_link_waiting(Host::Litterbox, &url, len, Duration::from_secs(1)).map_err(|_| "Litterbox took a cover, but its link doesn't open".to_string())?;
    Ok(url)
}

fn friendly(host: Host, status: reqwest::StatusCode, body: &str) -> String {
    let what = match status.as_u16() {
        401 | 403 => "it refused the login or webhook address",
        404 => "the address wasn't found (deleted webhook?)",
        413 => "the file is too big for it",
        429 => "it's rate-limiting uploads, try again in a minute",
        500..=599 => "it's having trouble right now. Try again in a few minutes, or pick another host",
        _ => "it said no",
    };
    let detail = detail_of(body);
    format!("{} upload failed: {what} (error {}{}{detail})", host.label(), status.as_u16(), if detail.is_empty() { "" } else { ": " })
}

/// What the host said, when it's a short message worth showing. An error *page* (HTML,
/// like Litterbox's 500 page) says nothing the status doesn't, and reads as gibberish.
fn detail_of(body: &str) -> String {
    let b = body.trim();
    let lower = b.to_ascii_lowercase();
    if b.starts_with('<') || lower.contains("<html") || lower.contains("<!doctype") {
        return String::new();
    }
    let line = b.lines().next().unwrap_or("").trim();
    let mut s: String = line.chars().take(140).collect();
    if line.chars().count() > 140 {
        s.push('…');
    }
    s
}

/// Catbox and Litterbox can take a clip, hand back a link, and then serve an empty file
/// at it (Catbox did for hours on 2026-12-02: every new link played as 0 bytes). Ask
/// for the first byte: the link is good when the host says the file is `len` bytes.
/// A few tries, in case the file takes a moment to appear.
/// (Uploads check through send_checked; this is for the real-links test.)
#[cfg(test)]
pub fn check_link(host: Host, url: &str, len: u64) -> Result<(), String> {
    check_link_waiting(host, url, len, Duration::from_secs(2))
}

fn check_link_waiting(host: Host, url: &str, len: u64, wait: Duration) -> Result<(), String> {
    if !matches!(host, Host::Catbox | Host::Litterbox) || len == 0 {
        return Ok(());
    }
    let c = client()?;
    let mut seen = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(wait);
        }
        match c.get(url).header("Range", "bytes=0-0").timeout(Duration::from_secs(30)).send() {
            Ok(r) => {
                let status = r.status().as_u16();
                let header = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
                let size = match status {
                    206 => header("content-range").and_then(|v| v.rsplit('/').next().and_then(|t| t.trim().parse::<u64>().ok())),
                    200 => header("content-length").and_then(|v| v.trim().parse::<u64>().ok()),
                    _ => None,
                };
                if size == Some(len) {
                    return Ok(());
                }
                seen = format!("answered {status} with {} bytes, not {len}", size.map_or("an unknown number of".into(), |s| s.to_string()));
            }
            Err(e) => seen = format!("couldn't fetch it: {e}"),
        }
    }
    Err(format!(
        "{0} gave a link, but the clip isn't there: the link plays an empty file ({seen}). {0} is having trouble right now. Try another host, or try again later.",
        host.label()
    ))
}

/// Upload, and hand back a link only once it really serves the clip (check_link). Catbox
/// gets a second try when it sends back no link. With `fallback` (Settings → Sharing), a
/// Catbox failure Litterbox may not share (catbox_trouble) goes to Litterbox instead.
/// Returns where it went, the link, and why it fell back.
pub fn send_checked(
    host: Host,
    file: &Path,
    cfg: &Config,
    ep: &Endpoints,
    fallback: bool,
    wait: Duration,
    mut report: impl FnMut() -> Box<dyn FnMut(u64, u64) + Send>,
) -> (Host, Result<String, String>, Option<&'static str>) {
    let bytes = fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    let mut sent = send(host, file, cfg, ep, report());
    if host == Host::Catbox && sent.as_ref().is_err_and(|e| e.contains("didn't send back a link")) {
        crate::log!("[upload] Catbox sent back no link; trying once more");
        sent = send(host, file, cfg, ep, report());
    } else if let Some(e) = sent.as_ref().err().filter(|e| e.contains(DROPPED)) {
        crate::log!("[upload] {e}; trying once more");
        sent = send(host, file, cfg, ep, report());
    }
    let sent = sent.and_then(|url| check_link_waiting(host, &url, bytes, wait).map(|_| url));
    let why = match (&sent, host) {
        (Err(e), Host::Catbox) if fallback => catbox_trouble(e),
        _ => None,
    };
    match why {
        // The same file: it's under Catbox's 200 MB, so well under Litterbox's 1 GB.
        Some(why) => {
            crate::log!("[upload] {why}: sending it to Litterbox instead");
            let lb = Host::Litterbox;
            (lb, send(lb, file, cfg, ep, report()).and_then(|url| check_link_waiting(lb, &url, bytes, wait).map(|_| url)), Some(why))
        }
        None => (host, sent, None),
    }
}

/// The connection broke before the whole file was sent (so nothing was posted).
const DROPPED: &str = "the connection dropped while sending";

/// What went wrong, without the address: a webhook's is a secret, and this goes in the log.
fn reason(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut out = e.to_string();
    let mut why = std::error::Error::source(&e);
    while let Some(w) = why {
        out += &format!(": {w}");
        why = w.source();
    }
    out
}

/// `text` with the secret part of any Discord webhook address taken out.
pub fn hide_webhooks(text: &str) -> String {
    const AT: &str = "/api/webhooks/";
    let mut parts = text.split(AT);
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        let end = p.find(|c: char| !(c.is_ascii_alphanumeric() || "/_-".contains(c))).unwrap_or(p.len());
        out += AT;
        out += if end > 0 { "<hidden>" } else { "" };
        out += &p[end..];
    }
    out
}

/// Upload `file` and return the link to share.
pub fn send(host: Host, file: &Path, cfg: &Config, ep: &Endpoints, report: Box<dyn FnMut(u64, u64) + Send>) -> Result<String, String> {
    use reqwest::blocking::multipart::Form;
    let c = client()?;
    let part = file_part(file, cfg.spoiler, report)?;
    let res = match host {
        Host::Catbox => c.post(&ep.catbox).multipart(Form::new().text("reqtype", "fileupload").part("fileToUpload", part)).send(),
        Host::Litterbox => {
            let t = if ["1h", "12h", "24h", "72h"].contains(&cfg.litterbox_time.as_str()) { cfg.litterbox_time.clone() } else { "72h".into() };
            c.post(&ep.litterbox).multipart(Form::new().text("reqtype", "fileupload").text("time", t).part("fileToUpload", part)).send()
        }
        Host::Discord => {
            let hook = cfg.discord_webhook.as_deref().filter(|h| valid_webhook(h) || h.starts_with("http://127.0.0.1")).ok_or("Add a Discord webhook in Settings → Connections first.")?;
            let payload = serde_json::json!({ "content": cfg.message, "allowed_mentions": { "parse": [] } }).to_string();
            let url = format!("{hook}{}wait=true", if hook.contains('?') { "&" } else { "?" });
            c.post(url).multipart(Form::new().text("payload_json", payload).part("files[0]", part)).send()
        }
        Host::Streamable => {
            let pw = cfg.streamable_password.as_deref().filter(|_| !cfg.streamable_email.is_empty()).ok_or("Add your Streamable email and password in Settings → Connections first.")?;
            c.post(&ep.streamable).basic_auth(&cfg.streamable_email, Some(pw)).multipart(Form::new().part("file", part)).send()
        }
    }
    .map_err(|e| format!("{} upload failed: {} ({})", host.label(), if e.is_body() { DROPPED } else { "couldn't connect" }, reason(e)))?;
    let status = res.status();
    let body = res.text().unwrap_or_default();
    if !status.is_success() {
        return Err(friendly(host, status, &body));
    }
    let url = match host {
        Host::Catbox | Host::Litterbox => body.trim().to_string(),
        Host::Discord => serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|j| j["attachments"][0]["url"].as_str().map(str::to_string))
            .unwrap_or_default(),
        Host::Streamable => serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|j| j["shortcode"].as_str().map(|s| format!("https://streamable.com/{s}")))
            .unwrap_or_default(),
    };
    if !url.starts_with("http") {
        let detail: String = body.chars().take(140).collect();
        return Err(format!("{} didn't send back a link ({detail})", host.label()));
    }
    // Share the link in Discord too: it plays inline there, whatever the size.
    if host != Host::Discord && cfg.post_link_to_discord {
        if let Some(hook) = cfg.discord_webhook.as_deref().filter(|h| valid_webhook(h) || h.starts_with("http://127.0.0.1")) {
            // A spoiler's link is hidden in Discord until clicked (its preview too).
            let link = if cfg.spoiler { format!("||{url}||") } else { url.clone() };
            let content = if cfg.message.is_empty() { link } else { format!("{}\n{link}", cfg.message) };
            let r = c.post(hook).json(&serde_json::json!({ "content": content, "allowed_mentions": { "parse": [] } })).send();
            if let Ok(r) = r
                && !r.status().is_success()
            {
                crate::log!("[rewind] posting the link to Discord failed: {}", r.status());
            }
        }
    }
    Ok(url)
}

/// Can this PC reach a host? Ad-blocking DNS (Pi-hole, AdGuard, some routers)
/// answers 0.0.0.0 for sites on its blocklist; files.catbox.moe is on many.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reach {
    pub host: String,
    /// "ok" | "blocked" (DNS says 0.0.0.0) | "unreachable" (no answer)
    pub state: &'static str,
}

pub fn reach(host: &str) -> Reach {
    use std::net::ToSocketAddrs;
    let state = match (host, 443).to_socket_addrs() {
        Ok(addrs) => {
            let v: Vec<_> = addrs.collect();
            if v.is_empty() {
                "unreachable"
            } else if v.iter().all(|a| a.ip().is_unspecified() || a.ip().is_loopback()) {
                "blocked"
            } else {
                "ok"
            }
        }
        Err(_) => "unreachable",
    };
    Reach { host: host.to_string(), state }
}

/// The names each service needs: where uploads go, and where the links point.
pub fn needed_hosts(h: Host) -> &'static [&'static str] {
    match h {
        Host::Catbox => &["catbox.moe", "files.catbox.moe"],
        Host::Litterbox => &["litterbox.catbox.moe", "litter.catbox.moe"],
        Host::Discord => &["discord.com", "cdn.discordapp.com"],
        Host::Streamable => &["api.streamable.com", "streamable.com"],
    }
}

/// A plain-words warning if a fresh link won't open on this network.
pub fn link_warning(url: &str) -> Option<String> {
    let host = url.split("://").nth(1)?.split('/').next()?;
    match reach(host).state {
        "blocked" => Some(format!(
            "Your network blocks {host} (an ad-blocking DNS like Pi-hole or AdGuard), so the link won't open on this Wi-Fi. Friends elsewhere can watch it. Allow {host} in your blocker, or use Litterbox."
        )),
        "unreachable" => Some(format!("This PC can't look up {host} right now, so the link may not open here.")),
        _ => None,
    }
}

/// What a Discord webhook says about itself (GET on its address needs no login).
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WebhookInfo {
    pub name: String,
    pub channel_id: String,
}

pub fn check_webhook(url: &str) -> Result<WebhookInfo, String> {
    if !valid_webhook(url) {
        return Err("That isn't a Discord webhook address. It starts with https://discord.com/api/webhooks/".into());
    }
    let r = client()?.get(url).send().map_err(|e| format!("Couldn't reach Discord ({}).", reason(e)))?;
    let status = r.status();
    let body = r.text().unwrap_or_default();
    if status.as_u16() == 404 || status.as_u16() == 401 {
        return Err("Discord says that webhook doesn't exist (deleted, or the address was cut off). Copy it again.".into());
    }
    if !status.is_success() {
        return Err(format!("Discord didn't accept that webhook ({status})."));
    }
    let j: serde_json::Value = serde_json::from_str(&body).map_err(|_| "Discord sent back something unexpected.".to_string())?;
    if j["type"].as_i64() != Some(1) || j["token"].as_str().is_none() {
        return Err("That webhook can't post messages (it's a channel-follower webhook). Make a new one.".into());
    }
    Ok(WebhookInfo {
        name: j["name"].as_str().unwrap_or("Webhook").to_string(),
        channel_id: j["channel_id"].as_str().unwrap_or_default().to_string(),
    })
}

/// Discord attachment links stop working after a while: their "ex" value is the
/// expiry time (hex seconds since 1970).
pub fn discord_link_expiry(url: &str) -> Option<i64> {
    let q = url.split('?').nth(1)?;
    let ex = q.split('&').find_map(|kv| kv.strip_prefix("ex="))?;
    i64::from_str_radix(ex, 16).ok().map(|s| s * 1000)
}

/// Put text on the Windows clipboard (works with the window hidden, unlike the web clipboard).
#[cfg(windows)]
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        // Another app may hold the clipboard for a moment.
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !opened {
            return Err("The clipboard is busy.".into());
        }
        let res = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|e| e.to_string())?;
            let mem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).map_err(|e| e.to_string())?;
            let dst = GlobalLock(mem) as *mut u16;
            if dst.is_null() {
                return Err("Couldn't lock clipboard memory.".into());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = CloseClipboard();
        res
    }
}
/// The text on the clipboard (Settings → Stream's Paste button), or "" if there's none.
#[cfg(windows)]
pub fn read_clipboard() -> Result<String, String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !opened {
            return Err("Another app is using the clipboard. Try again.".into());
        }
        let text = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let mem = HGLOBAL(h.0);
            let p = GlobalLock(mem) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 && n < 1 << 20 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(mem);
            Some(s)
        })();
        let _ = CloseClipboard();
        Ok(text.unwrap_or_default())
    }
}
#[cfg(not(windows))]
pub fn read_clipboard() -> Result<String, String> {
    Err("Pasting isn't available on this system yet.".into())
}

#[cfg(not(windows))]
/// Linux / macOS: the interface copies the link itself (the system clipboard from here is phase 2).
pub fn copy_to_clipboard(_text: &str) -> Result<(), String> {
    Err("Copying isn't available on this system yet.".into())
}

/// Links made for each clip, newest last (uploads.json in the app's data folder).
pub fn history(file: &Path) -> std::collections::BTreeMap<String, Vec<Upload>> {
    fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// A clip was renamed: its links stay with it.
pub fn renamed(file: &Path, from: &str, to: &str) {
    let mut all = history(file);
    let Some(key) = all.keys().find(|k| k.eq_ignore_ascii_case(from)).cloned() else { return };
    if let Some(list) = all.remove(&key) {
        all.insert(to.to_string(), list);
    }
    let tmp = file.with_extension("json.tmp");
    if let Ok(t) = serde_json::to_string_pretty(&all)
        && fs::write(&tmp, t).is_ok()
    {
        let _ = fs::rename(&tmp, file);
    }
}

pub fn remember(file: &Path, clip: &str, u: Upload) {
    let mut all = history(file);
    let list = all.entry(clip.to_string()).or_default();
    list.push(u);
    if list.len() > 10 {
        list.remove(0);
    }
    if let Some(d) = file.parent() {
        let _ = fs::create_dir_all(d);
    }
    let tmp = file.with_extension("json.tmp");
    if let Ok(t) = serde_json::to_string_pretty(&all)
        && fs::write(&tmp, t).is_ok()
    {
        let _ = fs::rename(&tmp, file);
    }
}

pub fn litterbox_expiry(t: &str, now_ms: i64) -> i64 {
    let h = match t {
        "1h" => 1,
        "12h" => 12,
        "24h" => 24,
        _ => 72,
    };
    now_ms + h * 3_600_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_error_pages_become_a_short_message() {
        let page = "<!doctype html><html lang=\"en\"><meta charset=\"UTF-8\"><title>500 | Internal Server Error</title></html>";
        let m = friendly(Host::Litterbox, reqwest::StatusCode::INTERNAL_SERVER_ERROR, page);
        assert_eq!(m, "Litterbox upload failed: it's having trouble right now. Try again in a few minutes, or pick another host (error 500)");
        // A short plain message from the host still shows.
        let m = friendly(Host::Catbox, reqwest::StatusCode::PAYLOAD_TOO_LARGE, "File too large.
Max 200MB");
        assert_eq!(m, "Catbox upload failed: the file is too big for it (error 413: File too large.)");
        assert_eq!(detail_of("   "), "");
        assert!(detail_of(&"x".repeat(300)).ends_with('…'));
    }

    #[test]
    fn spoilers_upload_under_a_spoiler_name() {
        // Forward slashes: a path every system splits the same way.
        let p = Path::new("Clips/Valorant/Ace.mp4");
        assert_eq!(upload_name(p, true), "SPOILER_Ace.mp4");
        assert_eq!(upload_name(p, false), "Ace.mp4");
    }
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A one-request fake host: records the request, answers with `status` and `body`.
    fn fake(status: u16, body: &'static str) -> (String, mpsc::Receiver<(String, Vec<u8>)>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in l.incoming().take(2) {
                let Ok(mut s) = stream else { continue };
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut head = String::new();
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    head.push_str(&line);
                }
                let mut body_in = vec![0u8; len];
                let _ = r.read_exact(&mut body_in);
                let _ = tx.send((head, body_in));
                let reply = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(reply.as_bytes());
            }
        });
        (url, rx)
    }

    fn clip_file(bytes: usize) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("rewind-upload-{}-{n}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let p = d.join("clip.mp4");
        fs::write(&p, vec![42u8; bytes]).unwrap();
        p
    }

    fn eps(url: &str) -> Endpoints {
        Endpoints { catbox: url.into(), litterbox: url.into(), streamable: url.into() }
    }

    #[test]
    fn catbox_sends_the_file_and_returns_the_link() {
        let (url, rx) = fake(200, "https://files.catbox.moe/abc123.mp4\n");
        let file = clip_file(300_000);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(0u64));
        let s2 = seen.clone();
        let link = send(Host::Catbox, &file, &Config::default(), &eps(&url), Box::new(move |sent, _| *s2.lock().unwrap_or_else(|e| e.into_inner()) = sent)).unwrap();
        assert_eq!(link, "https://files.catbox.moe/abc123.mp4");
        let (head, body) = rx.recv().unwrap();
        let body = String::from_utf8_lossy(&body);
        assert!(head.starts_with("POST "), "{head}");
        assert!(body.contains("name=\"reqtype\"") && body.contains("fileupload"));
        assert!(body.contains("name=\"fileToUpload\"; filename=\"clip.mp4\""));
        assert!(body.contains("Content-Type: video/mp4"));
        assert_eq!(*seen.lock().unwrap_or_else(|e| e.into_inner()), 300_000, "progress reached the whole file");
    }

    #[test]
    fn the_sound_alone_goes_as_an_mp3() {
        // 5 minutes is about where the best quality stops fitting; an hour gets the smallest.
        assert_eq!([30.0, 290.0, 330.0, 700.0, 3600.0].map(discord_kbps), [256, 256, 192, 96, 64]);
        assert!(sound("x.mkv", Host::Streamable, Path::new("x")).unwrap_err().contains("only takes videos"));
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let clip = clip_file(1);
        let (work, src) = (clip.parent().unwrap().join("work"), clip.with_file_name("Ace.mkv"));
        let mut a = crate::ffmpeg::args(&["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=128x72:rate=30", "-f", "lavfi", "-i", "sine=frequency=440", "-t", "2", "-c:v", "mpeg4", "-c:a", "aac"]);
        a.push(src.clone().into());
        crate::ffmpeg::run("ffmpeg", &a).unwrap();
        let mp3 = sound(&src.to_string_lossy(), Host::Discord, &work).unwrap();
        assert_eq!(mp3, work.join("Ace.mp3"), "not left next to the clip");
        let p = crate::library::probe(&mp3.to_string_lossy()).unwrap();
        assert_eq!((p.codec.as_str(), p.audio_tracks), ("", 1));
        assert!((p.duration - 2.0).abs() < 0.2, "{}", p.duration);
        let (url, rx) = fake(200, "https://files.catbox.moe/abc.mp3");
        send(Host::Catbox, &mp3, &Config { spoiler: true, ..Default::default() }, &eps(&url), Box::new(|_, _| {})).unwrap();
        let body = String::from_utf8_lossy(&rx.recv().unwrap().1).to_string();
        assert!(body.contains("filename=\"SPOILER_Ace.mp3\"") && body.contains("Content-Type: audio/mpeg"));
        let _ = fs::remove_dir_all(clip.parent().unwrap());
    }

    #[test]
    fn litterbox_passes_how_long_to_keep_it() {
        let (url, rx) = fake(200, "https://litter.catbox.moe/xyz.mp4");
        let cfg = Config { litterbox_time: "24h".into(), ..Default::default() };
        let link = send(Host::Litterbox, &clip_file(1000), &cfg, &eps(&url), Box::new(|_, _| {})).unwrap();
        assert_eq!(link, "https://litter.catbox.moe/xyz.mp4");
        let body = String::from_utf8_lossy(&rx.recv().unwrap().1).to_string();
        assert!(body.contains("name=\"time\"\r\n\r\n24h"), "{body}");
    }

    #[test]
    fn a_cover_goes_to_litterbox_with_no_name_for_3_days() {
        // The fake's answer isn't a link that opens, so it's not handed back.
        let (url, rx) = fake(200, "nope");
        assert!(send_picture(vec![7; 50], "jpg", &eps(&url)).is_err());
        let body = String::from_utf8_lossy(&rx.recv().unwrap().1).to_string();
        assert!(body.contains("name=\"time\"\r\n\r\n72h") && body.contains("filename=\"cover.jpg\"") && body.contains("image/jpeg"), "{body}");
        let (url, _rx) = fake(500, "<html>");
        assert!(send_picture(vec![7; 50], "png", &eps(&url)).unwrap_err().contains("500"));
    }

    #[test]
    fn discord_webhook_posts_the_file_and_returns_its_link() {
        let (url, rx) = fake(200, r#"{"id":"1","attachments":[{"url":"https://cdn.discordapp.com/attachments/1/2/clip.mp4"}]}"#);
        let cfg = Config { discord_webhook: Some(format!("{url}/api/webhooks/1/tok")), message: "VALORANT clip".into(), ..Default::default() };
        let link = send(Host::Discord, &clip_file(1000), &cfg, &eps(&url), Box::new(|_, _| {})).unwrap();
        assert_eq!(link, "https://cdn.discordapp.com/attachments/1/2/clip.mp4");
        let (head, body) = rx.recv().unwrap();
        assert!(head.contains("/api/webhooks/1/tok?wait=true"), "{head}");
        let body = String::from_utf8_lossy(&body);
        assert!(body.contains("name=\"files[0]\"") && body.contains("VALORANT clip") && body.contains("\"parse\":[]"));
    }

    #[test]
    fn streamable_logs_in_and_builds_the_link() {
        let (url, rx) = fake(200, r#"{"shortcode":"q1w2e3","status":1}"#);
        let cfg = Config { streamable_email: "me@example.com".into(), streamable_password: Some("pw".into()), ..Default::default() };
        let link = send(Host::Streamable, &clip_file(1000), &cfg, &eps(&url), Box::new(|_, _| {})).unwrap();
        assert_eq!(link, "https://streamable.com/q1w2e3");
        let head = rx.recv().unwrap().0.to_lowercase();
        assert!(head.contains("authorization: basic "), "{head}");
    }

    #[test]
    fn a_link_can_also_go_to_discord() {
        let (url, rx) = fake(200, "https://files.catbox.moe/abc.mp4");
        let cfg = Config { post_link_to_discord: true, discord_webhook: Some(format!("{url}/hook")), message: "clip".into(), ..Default::default() };
        send(Host::Catbox, &clip_file(500), &cfg, &eps(&url), Box::new(|_, _| {})).unwrap();
        let _upload = rx.recv().unwrap();
        let (head, body) = rx.recv().unwrap();
        assert!(head.starts_with("POST /hook"), "{head}");
        assert!(String::from_utf8_lossy(&body).contains("https://files.catbox.moe/abc.mp4"));
    }

    /// Answers every request with this status and these headers (for check_link).
    fn host_answering(status: u16, headers: &'static str) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/clip.mp4", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in l.incoming().take(3) {
                let Ok(mut s) = stream else { continue };
                let mut r = BufReader::new(s.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let reply = format!("HTTP/1.1 {status} X\r\n{headers}Connection: close\r\n\r\n{}", if status == 206 { "x" } else { "" });
                let _ = s.write_all(reply.as_bytes());
            }
        });
        url
    }

    #[test]
    fn a_link_counts_only_when_it_serves_the_whole_clip() {
        let wait = Duration::from_millis(10);
        let good = host_answering(206, "Content-Range: bytes 0-0/5000\r\nContent-Length: 1\r\n");
        assert!(check_link_waiting(Host::Catbox, &good, 5000, wait).is_ok());
        // Catbox on 2026-12-02: a link, and an empty file at it.
        let empty = host_answering(200, "Content-Length: 0\r\n");
        let e = check_link_waiting(Host::Catbox, &empty, 5000, wait).unwrap_err();
        assert!(e.contains("Catbox gave a link, but the clip isn't there"), "{e}");
        let missing = host_answering(404, "Content-Length: 0\r\n");
        assert!(check_link_waiting(Host::Litterbox, &missing, 5000, wait).is_err());
        // Other hosts' links aren't checked this way.
        assert!(check_link_waiting(Host::Streamable, &empty, 5000, wait).is_ok());
    }

    /// The real thing: a link Catbox served empty on 2026-12-02, and one that works.
    #[test]
    #[ignore]
    fn real_catbox_links() {
        let e = check_link(Host::Catbox, "https://files.catbox.moe/xx9wvb.mp4", 538929).unwrap_err();
        println!("broken link: {e}");
        // A 25 MB clip uploaded earlier that day, which plays.
        check_link(Host::Catbox, "https://files.catbox.moe/3zrfum.mp4", 25_444_110).unwrap();
        println!("good link ok");
        assert!(check_link(Host::Catbox, "https://files.catbox.moe/3zrfum.mp4", 25_444_111).is_err(), "a wrong size isn't accepted");
    }

    #[test]
    fn a_failed_catbox_upload_goes_to_litterbox_when_asked() {
        let wait = Duration::from_millis(10);
        let file = clip_file(5000);
        let empty = host_answering(200, "Content-Length: 0\r\n");
        let good = host_answering(206, "Content-Range: bytes 0-0/5000\r\nContent-Length: 1\r\n");
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        // Catbox hands back a link to an empty file; Litterbox's link works.
        let (cat, _c) = fake(200, leak(empty.clone()));
        let (lit, lrx) = fake(200, leak(good.clone()));
        let ep = Endpoints { catbox: cat, litterbox: lit, streamable: String::new() };
        let cfg = Config { litterbox_time: "72h".into(), ..Default::default() };
        let (host, link, why) = send_checked(Host::Catbox, &file, &cfg, &ep, true, wait, || Box::new(|_, _| {}));
        assert_eq!(host, Host::Litterbox);
        assert_eq!(link.unwrap(), good);
        assert_eq!(why, Some("Catbox came back empty"));
        assert!(String::from_utf8_lossy(&lrx.recv().unwrap().1).contains("name=\"time\"\r\n\r\n72h"));
        // The setting off: the Catbox error, nothing sent to Litterbox.
        let (cat, _c) = fake(200, leak(empty.clone()));
        let (lit, lrx) = fake(200, leak(good.clone()));
        let ep = Endpoints { catbox: cat, litterbox: lit, streamable: String::new() };
        let (host, link, why) = send_checked(Host::Catbox, &file, &cfg, &ep, false, wait, || Box::new(|_, _| {}));
        assert_eq!((host, why), (Host::Catbox, None));
        assert!(link.unwrap_err().contains("the clip isn't there"));
        assert!(lrx.recv_timeout(Duration::from_millis(200)).is_err(), "Litterbox wasn't asked");
        // No link, twice (it tries Catbox once more first): Litterbox.
        let (cat, crx) = fake(200, "<html>oops</html>");
        let (lit, _l) = fake(200, leak(good.clone()));
        let ep = Endpoints { catbox: cat, litterbox: lit, streamable: String::new() };
        let (host, _, why) = send_checked(Host::Catbox, &file, &cfg, &ep, true, wait, || Box::new(|_, _| {}));
        assert_eq!((host, why), (Host::Litterbox, Some("Catbox sent back no link")));
        assert_eq!(crx.try_iter().count(), 2, "Catbox was tried twice");
        // Refused for a reason Litterbox would share (too big): no fallback.
        let (cat, _c) = fake(413, "File too large.");
        let (lit, lrx) = fake(200, leak(good.clone()));
        let ep = Endpoints { catbox: cat, litterbox: lit, streamable: String::new() };
        let (host, link, why) = send_checked(Host::Catbox, &file, &cfg, &ep, true, wait, || Box::new(|_, _| {}));
        assert_eq!((host, why), (Host::Catbox, None));
        assert!(link.is_err());
        assert!(lrx.recv_timeout(Duration::from_millis(200)).is_err());
        // Litterbox chosen in the first place: never falls back anywhere.
        let (lit, _l) = fake(200, leak(empty.clone()));
        let ep = Endpoints { catbox: String::new(), litterbox: lit, streamable: String::new() };
        let (host, link, why) = send_checked(Host::Litterbox, &file, &cfg, &ep, true, wait, || Box::new(|_, _| {}));
        assert_eq!((host, why), (Host::Litterbox, None));
        assert!(link.is_err());
        assert_eq!(catbox_trouble("Catbox upload failed: couldn't connect (dns error)"), Some("Catbox didn't answer"));
        assert_eq!(catbox_trouble("Catbox upload failed: it's having trouble right now. Try again (error 502)"), Some("Catbox is having trouble"));
    }

    #[test]
    fn errors_are_explained() {
        let (url, _rx) = fake(413, "too big");
        let e = send(Host::Catbox, &clip_file(500), &Config::default(), &eps(&url), Box::new(|_, _| {})).unwrap_err();
        assert!(e.contains("too big for it"), "{e}");
        let (url, _rx) = fake(200, "<html>oops</html>");
        let e = send(Host::Catbox, &clip_file(500), &Config::default(), &eps(&url), Box::new(|_, _| {})).unwrap_err();
        assert!(e.contains("didn't send back a link"), "{e}");
        let e = send(Host::Discord, &clip_file(500), &Config::default(), &Endpoints::default(), Box::new(|_, _| {})).unwrap_err();
        assert!(e.contains("webhook"), "{e}");
    }

    #[test]
    fn blocked_names_and_discord_expiry_are_recognised() {
        assert_eq!(reach("localhost").state, "blocked", "loopback answer counts as blocked");
        assert_eq!(reach("no-such-host.invalid").state, "unreachable");
        assert!(link_warning("https://localhost/x.mp4").unwrap().contains("blocks localhost"));
        let u = "https://cdn.discordapp.com/attachments/1/2/clip.mp4?ex=6912a3b0&is=69115230&hm=abc";
        assert_eq!(discord_link_expiry(u), Some(0x6912a3b0 * 1000));
        assert_eq!(discord_link_expiry("https://files.catbox.moe/a.mp4"), None);
        assert!(check_webhook("https://example.com/hook").is_err());
    }

    #[test]
    fn a_dropped_upload_is_sent_again_and_never_shows_the_webhook() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let file = std::env::temp_dir().join(format!("hs-dropped-{}.mp4", std::process::id()));
        std::fs::write(&file, vec![7u8; 30_000_000]).unwrap();
        let cfg = Config { discord_webhook: Some(format!("{url}/api/webhooks/1/secrettoken")), ..Default::default() };
        // Every try is cut off after its first bytes.
        let tries = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = tries.clone();
        std::thread::spawn(move || {
            for s in server.incoming() {
                let mut s = s.unwrap();
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = s.read(&mut [0u8; 4096]);
                let _ = s.flush();
            }
        });
        let (_, sent, _) = send_checked(Host::Discord, &file, &cfg, &Endpoints::default(), false, Duration::ZERO, || Box::new(|_, _| {}));
        let _ = std::fs::remove_file(&file);
        let e = sent.unwrap_err();
        assert!(e.contains(DROPPED), "{e}");
        assert!(!e.contains("secrettoken"), "{e}");
        assert_eq!(tries.load(std::sync::atomic::Ordering::SeqCst), 2, "sent once more, then given up");
    }

    #[test]
    fn webhook_addresses_are_hidden_in_reports() {
        assert_eq!(hide_webhooks("a (https://discord.com/api/webhooks/12/ab-C_d?wait=true)) b"), "a (https://discord.com/api/webhooks/<hidden>?wait=true)) b");
        assert_eq!(hide_webhooks("starts with /api/webhooks/ only"), "starts with /api/webhooks/ only");
        assert_eq!(hide_webhooks("nothing here"), "nothing here");
    }

    #[test]
    fn only_discord_webhook_addresses_are_accepted() {
        assert!(valid_webhook("https://discord.com/api/webhooks/123456/abcdefghijkl"));
        assert!(!valid_webhook("https://evil.example/api/webhooks/123456/abcdefghijkl"));
        assert!(!valid_webhook("http://discord.com/api/webhooks/123456/abcdefghijkl"));
    }

    #[test]
    fn clips_become_discord_playable_mp4s_that_fit() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let d = std::env::temp_dir().join(format!("rewind-upload-prep-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let src = d.join("clip.mkv");
        let mut a = crate::ffmpeg::args(&[
            "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono",
            "-t", "20", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "av1_nvenc", "-cq", "18", "-c:a", "aac",
        ]);
        a.push(src.clone().into());
        crate::ffmpeg::run("ffmpeg", &a).unwrap();
        let s = src.to_string_lossy().into_owned();
        for host in [Host::Catbox, Host::Discord] {
            let out = prepare(&s, host, &d.join("work"), false).unwrap();
            let p = crate::library::probe(&out.to_string_lossy()).unwrap();
            let size = fs::metadata(&out).unwrap().len();
            println!("{host:?}: {} MB, {} {}x{}", size / 1_000_000, p.codec, p.width, p.height);
            assert_eq!(p.codec, "h264");
            assert_eq!(p.audio_tracks, 1, "tracks mixed into one so every player hears both");
            assert!(out.extension().unwrap() == "mp4");
            assert!(size <= host.limit());
            let original = fs::metadata(&src).unwrap().len();
            assert!(size <= original + original / 20, "sharing doesn't make the clip bigger ({size} > {original})");
        }
        // Discord refuses the 20 MB file: one under 10 MB goes instead. Nothing else retries.
        let (url, _rx) = fake(413, r#"{"message":"Request entity too large","code":40005}"#);
        let cfg = Config { discord_webhook: Some(format!("{url}/hook")), ..Default::default() };
        let e = send(Host::Discord, &clip_file(500), &cfg, &eps(&url), Box::new(|_, _| {})).unwrap_err();
        let small = smaller_for_discord(&e, &s, 15 << 20, &d.join("work")).expect("tries again").unwrap();
        assert!(fs::metadata(&small).unwrap().len() <= 10 << 20);
        assert_eq!(crate::library::probe(&small.to_string_lossy()).unwrap().codec, "h264");
        assert!(smaller_for_discord(&e, &s, 9 << 20, &d.join("work")).is_none(), "already small");
        assert!(smaller_for_discord("Discord upload failed: it said no (error 400)", &s, 15 << 20, &d.join("work")).is_none());
        // Too big for Catbox, with shrinking off: refused before any work, with the way out.
        let big = d.join("big.mp4");
        fs::File::create(&big).unwrap().set_len(CATBOX_LIMIT + 1).unwrap();
        let e = prepare(&big.to_string_lossy(), Host::Catbox, &d.join("work"), false).unwrap_err();
        assert!(e.contains("Catbox takes up to 200 MB") && e.contains("Litterbox"), "{e}");
        // An MP4 that already fits goes up as it is (shrinking on or off).
        let ready = prepare(&s, Host::Catbox, &d.join("work"), false).unwrap();
        assert_eq!(prepare(&ready.to_string_lossy(), Host::Catbox, &d.join("work2"), false).unwrap(), ready);
        assert_eq!(prepare(&ready.to_string_lossy(), Host::Catbox, &d.join("work3"), true).unwrap(), ready);
        let _ = fs::remove_dir_all(d);
    }
}
