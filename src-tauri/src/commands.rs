use crate::{bridge, platform, restart_bridge, App};
use downdraft_engine::*;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

type S<'a> = State<'a, App>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    items: Vec<Item>,
    queues: Vec<Queue>,
    settings: Settings,
    version: &'static str,
    system_german: bool,
}

/// A download suggested from outside, including what is needed to repeat the
/// browser's request.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    url: String,
    referer: Option<String>,
    user_agent: Option<String>,
    file_name: Option<String>,
    cookie: String,
}

impl From<&NewDownload> for Offer {
    fn from(d: &NewDownload) -> Self {
        Self {
            url: d.url.clone(),
            referer: d.referer.clone(),
            user_agent: d.user_agent.clone(),
            file_name: d.file_name.clone(),
            cookie: d.secrets.cookie.clone(),
        }
    }
}

#[tauri::command]
pub fn load(s: S) -> Loaded {
    Loaded {
        items: s.engine.items(),
        queues: s.engine.queues(),
        settings: s.engine.settings(),
        version: env!("CARGO_PKG_VERSION"),
        system_german: platform::is_german("system"),
    }
}

/// The UI has rendered: show the window and deliver command line addresses.
#[tauri::command]
pub fn ready(app: AppHandle) {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--hidden") {
        crate::show_window(&app);
    }
    let new = crate::urls_from_args(&args);
    if !new.is_empty() {
        crate::offer(&app, new);
    }
}

#[tauri::command]
pub async fn probe(s: S<'_>, download: NewDownload) -> Result<Probe> {
    s.engine.probe(&download).await
}

/// Finds addresses in text and expands ranges such as `[01-20]`.
#[tauri::command]
pub fn expand(text: String) -> Vec<String> {
    let mut out: Vec<String> = extract_urls(&text).iter().flat_map(|u| downdraft_engine::expand(u)).collect();
    out.truncate(5000);
    out
}

#[tauri::command]
pub fn add(s: S, downloads: Vec<NewDownload>, start: bool) -> Result<Vec<Id>> {
    s.engine.add(downloads, start)
}

#[tauri::command]
pub fn pause(s: S, ids: Vec<Id>) {
    s.engine.pause(&ids)
}

#[tauri::command]
pub fn resume(s: S, ids: Vec<Id>) {
    s.engine.resume(&ids)
}

#[tauri::command]
pub async fn restart(s: S<'_>, ids: Vec<Id>) -> Result<()> {
    s.engine.restart(&ids).await;
    Ok(())
}

#[tauri::command]
pub async fn remove(s: S<'_>, ids: Vec<Id>, delete_files: bool) -> Result<()> {
    s.engine.remove(&ids, delete_files).await
}

#[tauri::command]
pub fn set_url(s: S, id: Id, url: String) -> Result<()> {
    s.engine.set_url(id, &url)
}

#[tauri::command]
pub fn configure(s: S, id: Id, speed_limit: u64, connections: Option<u32>) -> Result<()> {
    s.engine.configure(id, speed_limit, connections)
}

#[tauri::command]
pub fn move_to_queue(s: S, ids: Vec<Id>, queue: String) -> Result<()> {
    s.engine.move_to_queue(&ids, &queue)
}

#[tauri::command]
pub fn prioritize(s: S, ids: Vec<Id>) {
    s.engine.prioritize(&ids)
}

#[tauri::command]
pub fn save_queue(s: S, queue: Queue) {
    s.engine.save_queue(queue)
}

#[tauri::command]
pub fn remove_queue(s: S, id: String) -> Result<()> {
    s.engine.remove_queue(&id)
}

#[tauri::command]
pub fn set_queue_running(s: S, id: String, running: bool) {
    s.engine.set_queue_running(&id, running)
}

#[tauri::command]
pub fn set_settings(app: AppHandle, s: S, settings: Settings) -> Result<()> {
    let old = s.engine.settings();
    s.engine.set_settings(settings.clone())?;
    if old.autostart != settings.autostart {
        let auto = app.autolaunch();
        let _ = if settings.autostart { auto.enable() } else { auto.disable() };
    }
    let bridge = |s: &Settings| (s.browser_integration, s.browser_port, s.browser_token.clone());
    if bridge(&old) != bridge(&settings) {
        restart_bridge(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn new_token() -> String {
    bridge::new_token()
}

#[tauri::command]
pub fn open_file(app: AppHandle, s: S, id: Id) -> Result<()> {
    let path = existing(&s, id)?;
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|_| Error::NotFound)
}

#[tauri::command]
pub fn reveal_file(app: AppHandle, s: S, id: Id) -> Result<()> {
    let item = s.engine.item(id)?;
    let found = [item.path(), item.part_path()].into_iter().find(|p| p.exists());
    let res = match found {
        Some(p) => app.opener().reveal_item_in_dir(p),
        None if item.dir.is_dir() => app.opener().open_path(item.dir.to_string_lossy(), None::<&str>),
        None => return Err(Error::NotFound),
    };
    res.map_err(|_| Error::NotFound)
}

fn existing(s: &S, id: Id) -> Result<std::path::PathBuf> {
    let item = s.engine.item(id)?;
    (item.status == Status::Completed && item.path().exists()).then(|| item.path()).ok_or(Error::NotFound)
}

#[tauri::command]
pub fn finish_action(app: AppHandle, action: FinishAction) {
    platform::finish(&app, action)
}
