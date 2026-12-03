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

#[derive(Default)]
pub struct Updates {
    state: Mutex<UpdateState>,
    ready: Mutex<Option<(Update, Vec<u8>)>>,
}

fn set(app: &AppHandle, f: impl FnOnce(&mut UpdateState)) {
    let u = app.state::<Updates>();
    let snapshot = {
        let mut s = u.state.lock().unwrap();
        f(&mut s);
        s.clone()
    };
    let _ = app.emit("update-state", snapshot);
}

pub fn state(app: &AppHandle) -> UpdateState {
    let u = app.state::<Updates>();
    let mut s = u.state.lock().unwrap().clone();
    s.current = app.package_info().version.to_string();
    s
}

pub fn has_ready_update(app: &AppHandle) -> bool {
    app.state::<Updates>().ready.lock().unwrap().is_some()
}

/// Check, and download if `download` is set. Returns the new version, if any.
pub async fn check(app: &AppHandle, download: bool) -> Result<Option<String>, String> {
    if has_ready_update(app) {
        return Ok(state(app).version);
    }
    set(app, |s| {
        s.stage = "checking".into();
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
            // download() also checks the signature and fails on a mismatch.
            let bytes = update.download(progress, || {}).await.map_err(|e| e.to_string())?;
            *app.state::<Updates>().ready.lock().unwrap() = Some((update, bytes));
            set(app, |s| s.stage = "ready".into());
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
    if !app.state::<Updates>().ready.lock().unwrap().is_some() && std::env::var("REWIND_UPDATE_DRYRUN").is_err() {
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
    let Some((update, bytes)) = app.state::<Updates>().ready.lock().unwrap().take() else {
        crate::update_install_failed();
        return Err("No update has been downloaded yet.".into());
    };
    // Finish any recording and stop ffmpeg before the installer runs.
    app.state::<crate::AppState>().engine.shutdown();
    let r = update.install(bytes).map_err(|e| e.to_string());
    if r.is_err() {
        crate::update_install_failed();
    }
    r
}

/// Background loop: check after launch, then every 6 hours.
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio_sleep(Duration::from_secs(8)).await;
        let mut first = true;
        loop {
            let auto = app.state::<crate::AppState>().settings.lock().unwrap().auto_update;
            if let Ok(Some(_)) = check(&app, auto).await
                && auto
                && first
                && has_ready_update(&app)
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
