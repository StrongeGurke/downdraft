//! Keeps the app up to date without asking. New versions are fetched in the
//! background and installed when the app ends or has nothing to do.

use crate::{quit_with, App};
use downdraft_engine::{Error, Result, Status};
use serde::Serialize;
use std::{path::PathBuf, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// A newer version, if there is one.
    pub version: Option<String>,
    pub notes: String,
    /// Downloaded and verified.
    pub ready: bool,
    /// Without an installation there is nothing to replace.
    pub portable: bool,
}

#[derive(Default)]
pub struct Updates {
    state: Mutex<UpdateState>,
    /// Description of the downloaded version.
    found: Mutex<Option<serde_json::Value>>,
    busy: tokio::sync::Mutex<()>,
}

/// What happens after the installation.
#[derive(Clone, Copy, PartialEq)]
pub enum After {
    Exit,
    Restart,
    RestartHidden,
}

const PERIOD: Duration = Duration::from_secs(12 * 3600);
const TICK: Duration = Duration::from_secs(600);

pub fn is_portable() -> bool {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| !d.join("uninstall.exe").exists())).unwrap_or(true)
}

fn file(app: &AppHandle) -> PathBuf {
    app.state::<App>().data.join("update.bin")
}

fn failed(e: tauri_plugin_updater::Error) -> Error {
    Error::Network(e.to_string())
}

pub fn state(app: &AppHandle) -> UpdateState {
    UpdateState { portable: is_portable(), ..app.state::<App>().updates.state.lock().unwrap().clone() }
}

async fn updater(app: &AppHandle, after: After) -> Result<tauri_plugin_updater::Updater> {
    let engine = &app.state::<App>().engine;
    // Follows the same route as everything else.
    let proxy = match engine.proxy_for(engine.settings().route).await? {
        Some(url) => Some(reqwest::Proxy::all(url).map_err(|_| Error::Unprotected)?),
        None => None,
    };
    let mut b = app.updater_builder().restart_after_install(false).configure_client(move |c| match &proxy {
        Some(p) => c.proxy(p.clone()),
        None => c,
    });
    match after {
        After::Exit => {}
        After::Restart => b = b.installer_arg("/R"),
        After::RestartHidden => b = b.installer_args(["/R", "/ARGS", "--hidden"]),
    }
    b.build().map_err(failed)
}

/// Looks for a new version and fetches it.
pub async fn check(app: &AppHandle) -> Result<UpdateState> {
    let app_state = app.state::<App>();
    let updates = &app_state.updates;
    let _busy = updates.busy.lock().await;
    let _tor = app_state.engine.keep_tor();
    let Some(update) = updater(app, After::Exit).await?.check().await.map_err(failed)? else { return Ok(state(app)) };
    let known = updates.state.lock().unwrap().clone();
    if known.ready && known.version.as_ref() == Some(&update.version) {
        return Ok(state(app));
    }
    let publish = |ready: bool| {
        let new = UpdateState {
            version: Some(update.version.clone()),
            notes: update.body.clone().unwrap_or_default(),
            ready,
            portable: false,
        };
        *updates.state.lock().unwrap() = new;
        let _ = app.emit("update", state(app));
    };
    publish(false);
    if !is_portable() {
        // The signature is checked here and once more before the installation.
        let bytes = update.download(|_, _| {}, || {}).await.map_err(failed)?;
        std::fs::write(file(app), bytes)?;
        *updates.found.lock().unwrap() = Some(update.raw_json.clone());
        publish(true);
    }
    Ok(state(app))
}

async fn prepared(app: &AppHandle, after: After) -> Option<(Update, Vec<u8>)> {
    let raw = app.state::<App>().updates.found.lock().unwrap().clone()?;
    let update = updater(app, after).await.ok()?.restore_update(raw).ok()??;
    let bytes = std::fs::read(file(app)).ok()?;
    update.verify(&bytes).ok()?;
    Some((update, bytes))
}

/// Starts the installer and ends this process, or returns if there is no
/// update. All transfers have to be stopped before.
pub async fn install(app: &AppHandle, after: After) {
    if let Some((update, bytes)) = prepared(app, after).await {
        let _ = std::fs::remove_file(file(app));
        let _ = update.install(bytes);
    }
}

/// Checks regularly and installs when nobody would notice.
pub fn run(app: AppHandle) {
    let _ = std::fs::remove_file(file(&app));
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut since = PERIOD;
        let mut idle = 0;
        loop {
            let s = app.state::<App>();
            if s.engine.settings().auto_update {
                if since >= PERIOD {
                    // Without a network it is tried again soon.
                    since = if check(&app).await.is_ok() { Duration::ZERO } else { PERIOD - Duration::from_secs(3600) };
                }
                let busy = s.engine.items().iter().any(|i| matches!(i.status, Status::Active | Status::Queued));
                let quiet = !busy && app.get_webview_window("main").is_none();
                idle = if quiet { idle + 1 } else { 0 };
                if idle >= 2 && s.updates.state.lock().unwrap().ready {
                    quit_with(&app, After::RestartHidden);
                    return;
                }
            }
            tokio::time::sleep(TICK).await;
            since += TICK;
        }
    });
}
