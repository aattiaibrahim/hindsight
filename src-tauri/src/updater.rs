//! Auto-update from GitHub Releases.
//!
//! - Checks shortly after launch and every 6 hours.
//! - Updates are signed; the app only accepts files signed with Hindsight's key
//!   (the public half is in tauri.conf.json), so a tampered download is rejected.
//! - Never interrupts a recording or a game:
//!   * Right after launch (nothing captured yet), a found update installs
//!     immediately unless a recording or game is running.
//!   * Otherwise it downloads in the background and installs when you click
//!     "Restart to update" or the next time Hindsight quits.
//! - A downloaded update is kept (signature checked again before use) in Hindsight's
//!   own "updates" folder next to Hindsight.exe, and its installer runs from there,
//!   not from Windows' temp folder: a failed or put-off install doesn't download it
//!   again, and one security exception for Hindsight's folder covers updates too.
//! - Test updates (Settings): the test feed is checked first. Every release is
//!   published there first (a GitHub pre-release, which "latest" ignores), and
//!   only becomes the public update once it's promoted (scripts/promote.ps1).

use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub current: String,
    /// "idle" | "checking" | "downloading" | "ready" | "up-to-date" | "error"
    pub stage: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub error: Option<String>,
    /// While downloading: bytes so far, and of how many (if the server says).
    pub downloaded: u64,
    pub total: Option<u64>,
    /// Windows refused to start this version's installer (Smart App Control and the
    /// like): Notifications explains, and it isn't tried again at each launch.
    pub blocked: bool,
}

/// Shown when Windows won't start the installer.
pub const BLOCKED: &str = "The update didn't install: Windows stopped its installer. Smart App Control (or another security setting) stops apps that aren't code-signed. In Windows Security, open App & browser control > Smart App Control settings; if it's On, turn it Off, then update again.";

/// Windows refused to start the installer, as opposed to a download or file problem.
/// ShellExecute says "Access is denied" (os error 5) for a blocked program, and also
/// when someone declines the administrator prompt.
fn refused(err: &str) -> bool {
    err.contains("os error 5") || err.contains("os error 1260") || err.to_lowercase().contains("access is denied")
}

/// The version whose installer Windows refused, remembered across launches.
fn blocked_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("update-blocked.txt"))
}
pub fn blocked_version(app: &AppHandle) -> Option<String> {
    std::fs::read_to_string(blocked_file(app)?).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}
/// The version whose installer was just started (Hindsight quits for it): if Hindsight
/// opens again on the old version, the install didn't take. A friend's PC went round
/// and round: install at launch, the installer failed, the old version reopened and
/// installed again, leaving copies of Hindsight behind.
fn attempt_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("update-attempt.txt"))
}

/// At launch: an install started last time that didn't take is treated as refused.
fn check_last_attempt(app: &AppHandle) {
    let Some(f) = attempt_file(app) else { return };
    let Ok(tried) = std::fs::read_to_string(&f) else { return };
    let _ = std::fs::remove_file(&f);
    let tried = tried.trim().to_string();
    let now = app.package_info().version.to_string();
    if !tried.is_empty() && tried != now {
        crate::log!("[rewind] the update to {tried} didn't install (still {now}): not installing it by itself again");
        if let Some(b) = blocked_file(app) {
            let _ = std::fs::write(b, &tried);
        }
    }
}

/// The update waiting to install is one Windows already refused.
pub fn ready_is_blocked(app: &AppHandle) -> bool {
    let ready = app.state::<Updates>().ready.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(u, _)| u.version.clone());
    ready.is_some() && ready == blocked_version(app)
}

/// Hindsight's own folder for updates: "updates" next to Hindsight.exe (one place for a
/// security exception to cover the app, its tools and its updates), or in its app data
/// if it can't write there (installed for everyone, in Program Files).
fn updates_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    let usable = |d: std::path::PathBuf| -> Option<std::path::PathBuf> {
        std::fs::create_dir_all(&d).ok()?;
        let probe = d.join(".write-test");
        std::fs::write(&probe, b"").ok()?;
        let _ = std::fs::remove_file(&probe);
        Some(d)
    };
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("updates")))
        .and_then(usable)
        .or_else(|| app.path().app_local_data_dir().ok().map(|d| d.join("updates")).and_then(usable))
}

/// The kept download of `version`.
fn saved_update(dir: &std::path::Path, version: &str) -> std::path::PathBuf {
    dir.join(format!("Hindsight-{version}.update"))
}

/// The blocked update's installer, as an .exe in the updates folder, to run by hand from
/// Explorer: Windows then shows its own message (and a way past it where there is one),
/// and it also covers an administrator prompt that was turned down. The download is the
/// signed installer itself; the copy goes at the next launch like other leftovers.
pub fn installer_copy(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let version = blocked_version(app).ok_or("There's no blocked update to install.")?;
    let dir = updates_dir(app).ok_or("Hindsight's updates folder isn't available.")?;
    let saved = saved_update(&dir, &version);
    if !saved.exists() {
        return Err("The update's download isn't here anymore. Get the installer from the download page instead.".into());
    }
    let to = dir.join(format!("Hindsight {version} installer.exe"));
    std::fs::copy(&saved, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

/// Is version `a` newer than `b`? ("0.1.210" > "0.1.99"; anything after a "-" is ignored.)
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.split('-').next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    parts(a) > parts(b)
}

/// At launch: clear out what's done with, meaning downloads for this version or older,
/// and installer folders from updates that already ran. A file still in use (the
/// installer that just reopened Hindsight) stays until next time.
fn tidy_updates(app: &AppHandle) {
    let Some(dir) = updates_dir(app) else { return };
    let now = app.package_info().version.to_string();
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let keep = name.strip_prefix("Hindsight-").and_then(|r| r.strip_suffix(".update")).is_some_and(|v| newer(v, &now));
        if keep {
            continue;
        }
        let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
    }
}

/// The test feed: the manifest of the newest test release (scripts/release.ps1 -Test).
const TEST_FEED: &str = "https://github.com/aattiaibrahim/hindsight/releases/download/test-channel/latest.json";

/// The newest update from the test feed, if Test updates is on and it has one newer
/// than this version. A problem with the test feed never blocks the normal one.
async fn check_test_feed(app: &AppHandle) -> Option<Update> {
    if !crate::settings_of(app).test_updates {
        return None;
    }
    let url: tauri::Url = TEST_FEED.parse().ok()?;
    let found = async { app.updater_builder().endpoints(vec![url])?.build()?.check().await }.await;
    match found {
        Ok(u) => u,
        Err(e) => {
            crate::log!("[rewind] test feed check failed, using the normal one: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_installer_is_told_apart() {
        // What a friend's PC said each time (ShellExecute refused the installer).
        assert!(refused("Access is denied. (os error 5)"));
        assert!(refused("This program is blocked by group policy. (os error 1260)"));
        assert!(!refused("the system is out of memory or resources"));
        assert!(!refused("signature verification failed"));
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.1.210", "0.1.99"));
        assert!(newer("0.2.0", "0.1.999"));
        assert!(!newer("0.1.210", "0.1.210"));
        assert!(!newer("0.1.209", "0.1.210"));
        assert!(newer("1.0.0-beta", "0.9.9"));
    }
}

#[derive(Default)]
pub struct Updates {
    state: Mutex<UpdateState>,
    ready: Mutex<Option<(Update, Vec<u8>)>>,
}

fn set(app: &AppHandle, f: impl FnOnce(&mut UpdateState)) {
    let u = app.state::<Updates>();
    let snapshot = {
        let mut s = u.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
        s.clone()
    };
    let _ = app.emit("update-state", snapshot);
}

pub fn state(app: &AppHandle) -> UpdateState {
    let u = app.state::<Updates>();
    let mut s = u.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    s.current = app.package_info().version.to_string();
    s
}

pub fn has_ready_update(app: &AppHandle) -> bool {
    app.state::<Updates>().ready.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Check, and download if `download` is set. Returns the new version, if any.
pub async fn check(app: &AppHandle, download: bool) -> Result<Option<String>, String> {
    if has_ready_update(app) {
        return Ok(state(app).version);
    }
    set(app, |s| {
        s.stage = "checking".into();
        s.blocked = false;
        s.error = None;
    });
    let result: Result<Option<String>, String> = async {
        let update = match check_test_feed(app).await {
            Some(u) => Some(u),
            None => app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?,
        };
        let Some(update) = update else {
            set(app, |s| s.stage = "up-to-date".into());
            return Ok(None);
        };
        let version = update.version.clone();
        set(app, |s| {
            s.version = Some(version.clone());
            s.notes = update.body.clone();
            s.stage = if download { "downloading" } else { "available" }.into();
            s.downloaded = 0;
            s.total = None;
        });
        if download {
            // How far it's got, for Settings: at most about 4 times a second.
            let (a, mut got, mut told) = (app.clone(), 0u64, None::<std::time::Instant>);
            let progress = move |chunk: usize, total: Option<u64>| {
                got += chunk as u64;
                let done = total.is_some_and(|t| got >= t);
                if done || told.is_none_or(|t| t.elapsed() >= Duration::from_millis(250)) {
                    told = Some(std::time::Instant::now());
                    set(&a, |s| {
                        s.downloaded = got;
                        s.total = total;
                    });
                }
            };
            // Already downloaded (an install that didn't go through, or one put off until
            // Hindsight closed): use it, if its signature still checks out.
            let saved = updates_dir(app).map(|d| saved_update(&d, &version));
            let kept = saved.as_ref().and_then(|p| std::fs::read(p).ok()).filter(|b| update.verify(b).is_ok());
            let bytes = match kept {
                Some(b) => {
                    crate::log!("[rewind] update {version} was already downloaded: using that copy");
                    let n = b.len() as u64;
                    set(app, |s| {
                        s.downloaded = n;
                        s.total = Some(n);
                    });
                    b
                }
                None => {
                    // download() also checks the signature and fails on a mismatch.
                    let b = update.download(progress, || {}).await.map_err(|e| e.to_string())?;
                    // Kept for next time; written aside, then renamed, so a cut-off write
                    // is never taken for a whole one (its signature would fail anyway).
                    if let Some(p) = &saved {
                        let part = p.with_extension("part");
                        if std::fs::write(&part, &b).is_ok() && std::fs::rename(&part, p).is_err() {
                            let _ = std::fs::remove_file(&part);
                        }
                    }
                    b
                }
            };
            *app.state::<Updates>().ready.lock().unwrap_or_else(|e| e.into_inner()) = Some((update, bytes));
            let blocked = blocked_version(app).as_deref() == Some(version.as_str());
            set(app, |s| {
                s.stage = "ready".into();
                s.blocked = blocked;
                s.error = blocked.then(|| BLOCKED.into());
            });
            crate::log!("[rewind] update {version} downloaded and signature verified");
        }
        Ok(Some(version))
    }
    .await;
    if let Err(e) = &result {
        crate::log!("[rewind] update check failed: {e}");
        set(app, |s| {
            s.stage = "error".into();
            s.error = Some(e.clone());
        });
    }
    result
}

pub const TRIM_RUNNING: &str = "A trim is still saving. Hindsight will update once it's done.";

/// Install the downloaded update (Hindsight closes and reopens on the new version).
/// Never while a trim (or other save) is running: that would cut it off.
pub fn install(app: &AppHandle) -> Result<(), String> {
    if !app.state::<Updates>().ready.lock().unwrap_or_else(|e| e.into_inner()).is_some() && std::env::var("REWIND_UPDATE_DRYRUN").is_err() {
        return Err("No update has been downloaded yet.".into());
    }
    if !crate::begin_update_install() {
        crate::log!("[rewind] update waits: a trim is still saving");
        return Err(TRIM_RUNNING.into());
    }
    if std::env::var("REWIND_UPDATE_DRYRUN").is_ok() {
        crate::log!("[rewind] dry run: would install the update now");
        crate::update_install_failed();
        return Ok(());
    }
    let Some((update, bytes)) = app.state::<Updates>().ready.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        crate::update_install_failed();
        return Err("No update has been downloaded yet.".into());
    };
    // Finish any recording and stop ffmpeg before the installer runs.
    app.state::<crate::AppState>().engine.shutdown();
    let version = update.version.clone();
    if let Some(f) = attempt_file(app) {
        let _ = std::fs::write(f, &version);
    }
    // The installer is written to Hindsight's updates folder (not Windows' temp folder)
    // and runs from there. Set once; Hindsight closes when the installer starts.
    if let Some(d) = updates_dir(app) {
        let _ = tempfile::env::override_temp_dir(&d);
    }
    let r = update.install(bytes).map_err(|e| e.to_string());
    // Only a failure gets here (a started installer ends Hindsight). Hindsight keeps
    // running, so it records again: it stopped for the installer and, before, stayed
    // stopped until it was reopened.
    let Err(e) = r else { return Ok(()) };
    if let Some(f) = attempt_file(app) {
        let _ = std::fs::remove_file(f);
    }
    crate::update_install_failed();
    app.state::<crate::AppState>().engine.resume();
    crate::log!("[rewind] update {version} didn't install: {e}");
    if !refused(&e) {
        return Err(e);
    }
    if let Some(f) = blocked_file(app) {
        let _ = std::fs::write(f, &version);
    }
    set(app, |s| {
        s.stage = "error".into();
        s.error = Some(BLOCKED.into());
        s.blocked = true;
    });
    Err(BLOCKED.into())
}

/// Background loop: check after launch, then every 6 hours.
pub fn start(app: AppHandle) {
    check_last_attempt(&app);
    tidy_updates(&app);
    tauri::async_runtime::spawn(async move {
        tokio_sleep(Duration::from_secs(8)).await;
        let mut first = true;
        loop {
            let auto = app.state::<crate::AppState>().settings.lock().unwrap_or_else(|e| e.into_inner()).auto_update;
            if let Ok(Some(_)) = check(&app, auto).await
                && auto
                && first
                && has_ready_update(&app)
                && !ready_is_blocked(&app)
                && safe_to_restart(&app)
            {
                crate::log!("[rewind] installing update found at launch");
                let _ = install(&app);
            }
            first = false;
            tokio_sleep(Duration::from_secs(6 * 60 * 60)).await;
        }
    });
}

/// Not recording and no game in front.
pub fn safe_to_restart(app: &AppHandle) -> bool {
    let st = app.state::<crate::AppState>().engine.status();
    // Not while a clip is copying to the NAS or clips are moving into Hindsight either:
    // nothing would be lost (copies are checked before they count), but it'd start over.
    let nas = crate::nas::state();
    !st.recording
        && st.game.is_none()
        && crate::engine::saves_in_progress() == 0
        && nas.copying.is_none()
        && !crate::move_running()
        && crate::edits_running() == 0
}

async fn tokio_sleep(d: Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d)).await;
}
