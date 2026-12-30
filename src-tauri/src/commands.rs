//! What the page can ask for.

use crate::{
    platform,
    updates::{self, After, UpdateState},
    App,
};
use downdraft_engine::*;
use serde::Serialize;
use tauri::{ipc::Invoke, AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

type S<'a> = State<'a, App>;

const EXTENSION: &str = "https://github.com/StrongeGurke/downdraft/releases/latest/download/downdraft-firefox.xpi";
const EXTENSION_HELP: &str = "https://github.com/StrongeGurke/downdraft/blob/main/docs/EXTENSION.md";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    items: Vec<Item>,
    queues: Vec<Queue>,
    settings: Settings,
    secrets: Vec<String>,
    version: &'static str,
    consent_version: u32,
    has_scanner: bool,
    providers: &'static [Provider],
    services: &'static [Service],
    components: Vec<ComponentState>,
    update: UpdateState,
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
    source: Option<String>,
}

impl From<&NewDownload> for Offer {
    fn from(d: &NewDownload) -> Self {
        Self {
            url: d.url.clone(),
            referer: d.referer.clone(),
            user_agent: d.user_agent.clone(),
            file_name: d.file_name.clone(),
            cookie: d.secrets.cookie.clone(),
            source: d.source.clone(),
        }
    }
}

macro_rules! commands {
    ($($name:ident),* $(,)?) => {
        pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($name),*]
        }
    };
}

commands![
    load,
    ready,
    probe,
    expand,
    add,
    pause,
    resume,
    restart,
    remove,
    set_url,
    set_login,
    configure,
    move_to_queue,
    prioritize,
    send_to,
    save_queue,
    remove_queue,
    set_queue_running,
    set_settings,
    set_secret,
    accept_terms,
    interfaces,
    check_route,
    check_news,
    components,
    install_component,
    remove_component,
    account_info,
    library,
    fetch_from_library,
    delete_from_library,
    airlock,
    set_seeding,
    remote_files,
    edit_library,
    control_library,
    remote_magnet,
    remote_link,
    is_cached,
    feeds,
    add_feed,
    control_feed,
    stream,
    play_external,
    check_reputation_key,
    start_sign_in,
    finish_sign_in,
    sign_in_storage,
    check_storage,
    forget_storage,
    open_file,
    reveal_file,
    open_url,
    choose_defaults,
    install_extension,
    finish_action,
    check_update,
    install_update,
];

#[tauri::command]
fn load(app: AppHandle, s: S) -> Loaded {
    Loaded {
        items: s.engine.items(),
        queues: s.engine.queues(),
        settings: s.engine.settings(),
        secrets: s.engine.secrets(),
        version: env!("CARGO_PKG_VERSION"),
        consent_version: CONSENT_VERSION,
        has_scanner: s.engine.has_scanner(),
        providers: &PROVIDERS,
        services: &SERVICES,
        components: s.engine.components(),
        update: updates::state(&app),
    }
}

/// The page has been drawn: show the window and deliver what is waiting.
#[tauri::command]
fn ready(app: AppHandle) {
    crate::window_ready(&app);
}

#[tauri::command]
async fn probe(s: S<'_>, download: NewDownload) -> Result<Probe> {
    s.engine.probe(&download).await
}

/// Finds addresses in text and expands ranges such as `[01-20]`.
#[tauri::command]
fn expand(text: String) -> Vec<String> {
    let mut out: Vec<String> = extract_urls(&text).iter().flat_map(|u| downdraft_engine::expand(u)).collect();
    out.truncate(5000);
    out
}

#[tauri::command]
fn add(s: S, downloads: Vec<NewDownload>, start: bool) -> Result<Vec<Id>> {
    s.engine.add(downloads, start)
}

#[tauri::command]
fn pause(s: S, ids: Vec<Id>) {
    s.engine.pause(&ids)
}

#[tauri::command]
fn resume(s: S, ids: Vec<Id>) {
    s.engine.resume(&ids)
}

#[tauri::command]
async fn restart(s: S<'_>, ids: Vec<Id>) -> Result<()> {
    s.engine.restart(&ids).await;
    Ok(())
}

#[tauri::command]
async fn remove(s: S<'_>, ids: Vec<Id>, delete_files: bool) -> Result<()> {
    s.engine.remove(&ids, delete_files).await
}

#[tauri::command]
fn set_url(s: S, id: Id, url: String) -> Result<()> {
    s.engine.set_url(id, &url)
}

#[tauri::command]
fn set_login(s: S, id: Id, username: String, password: String) -> Result<()> {
    s.engine.set_login(id, &username, &password)
}

#[tauri::command]
fn configure(s: S, id: Id, speed_limit: u64, connections: Option<u32>) -> Result<()> {
    s.engine.configure(id, speed_limit, connections)
}

#[tauri::command]
fn move_to_queue(s: S, ids: Vec<Id>, queue: String) -> Result<()> {
    s.engine.move_to_queue(&ids, &queue)
}

#[tauri::command]
fn prioritize(s: S, ids: Vec<Id>) {
    s.engine.prioritize(&ids)
}

#[tauri::command]
fn send_to(s: S, ids: Vec<Id>, destination: String) -> Result<()> {
    s.engine.send_to(&ids, &destination)
}

#[tauri::command]
fn save_queue(s: S, queue: Queue) {
    s.engine.save_queue(queue)
}

#[tauri::command]
fn remove_queue(s: S, id: String) -> Result<()> {
    s.engine.remove_queue(&id)
}

#[tauri::command]
fn set_queue_running(s: S, id: String, running: bool) {
    s.engine.set_queue_running(&id, running)
}

#[tauri::command]
fn set_settings(app: AppHandle, s: S, settings: Settings) -> Result<()> {
    let old = s.engine.settings();
    s.engine.set_settings(settings.clone())?;
    if old.autostart != settings.autostart {
        let auto = app.autolaunch();
        let _ = if settings.autostart { auto.enable() } else { auto.disable() };
    }
    if old.browser_integration != settings.browser_integration {
        crate::restart_bridge(&app);
    }
    if old.language != settings.language {
        crate::translate_tray(&app, &settings.language);
    }
    Ok(())
}

/// Stores a password or key and returns the names of all that are set.
#[tauri::command]
fn set_secret(s: S, key: String, value: String) -> Result<Vec<String>> {
    s.engine.set_secret(&key, &value)?;
    Ok(s.engine.secrets())
}

#[tauri::command]
fn accept_terms(s: S) {
    s.engine.accept_terms()
}

#[tauri::command]
async fn interfaces(s: S<'_>) -> Result<Vec<net::Interface>> {
    Ok(s.engine.interfaces())
}

#[tauri::command]
async fn check_route(s: S<'_>, route: Route) -> Result<RouteCheck> {
    s.engine.check_route(route).await
}

#[tauri::command]
async fn check_news(s: S<'_>, server: NewsServer, password: Option<String>) -> Result<()> {
    s.engine.check_news(&server, password.as_deref()).await
}

#[tauri::command]
fn components(s: S) -> Vec<ComponentState> {
    s.engine.components()
}

#[tauri::command]
async fn install_component(s: S<'_>, id: String) -> Result<Vec<ComponentState>> {
    s.engine.install_component(&id).await?;
    Ok(s.engine.components())
}

#[tauri::command]
async fn remove_component(s: S<'_>, id: String) -> Result<Vec<ComponentState>> {
    s.engine.remove_component(&id).await?;
    Ok(s.engine.components())
}

#[tauri::command]
async fn account_info(s: S<'_>, account: String) -> Result<AccountInfo> {
    s.engine.account_info(&account).await
}

#[tauri::command]
async fn library(s: S<'_>, account: String) -> Result<Vec<Remote>> {
    s.engine.library(&account).await
}

#[tauri::command]
async fn fetch_from_library(
    s: S<'_>,
    account: String,
    id: String,
    files: Option<Vec<usize>>,
    download: NewDownload,
) -> Result<Vec<Id>> {
    s.engine.fetch_from_library(&account, &id, files, download).await
}

#[tauri::command]
async fn delete_from_library(s: S<'_>, account: String, id: String) -> Result<()> {
    s.engine.delete_from_library(&account, &id).await
}

#[tauri::command]
async fn airlock(s: S<'_>, account: String, id: String) -> Result<()> {
    s.engine.airlock(&account, &id).await
}

#[tauri::command]
async fn set_seeding(s: S<'_>, ids: Vec<Id>, on: bool) -> Result<()> {
    s.engine.set_seeding(&ids, on).await
}

#[tauri::command]
async fn remote_files(s: S<'_>, account: String, id: String) -> Result<Vec<RemoteFile>> {
    s.engine.remote_files(&account, &id).await
}

#[tauri::command]
async fn edit_library(
    s: S<'_>,
    account: String,
    id: String,
    name: Option<String>,
    tags: Option<Vec<String>>,
    airlocked: Option<bool>,
) -> Result<()> {
    s.engine.edit_library(&account, &id, name.as_deref(), tags.as_deref(), airlocked).await
}

#[tauri::command]
async fn control_library(s: S<'_>, account: String, id: String, operation: String) -> Result<()> {
    s.engine.control_library(&account, &id, &operation).await
}

#[tauri::command]
async fn remote_magnet(s: S<'_>, account: String, id: String) -> Result<String> {
    s.engine.remote_magnet(&account, &id).await
}

#[tauri::command]
async fn remote_link(s: S<'_>, account: String, reference: String) -> Result<String> {
    s.engine.remote_link(&account, &reference).await
}

#[tauri::command]
async fn is_cached(s: S<'_>, account: String, url: String, source: Option<String>) -> Result<bool> {
    s.engine.is_cached(&account, &url, source.as_deref()).await
}

#[tauri::command]
async fn feeds(s: S<'_>, account: String) -> Result<Vec<Feed>> {
    s.engine.feeds(&account).await
}

#[tauri::command]
async fn add_feed(s: S<'_>, account: String, feed: Feed) -> Result<()> {
    s.engine.add_feed(&account, &feed).await
}

#[tauri::command]
async fn control_feed(s: S<'_>, account: String, id: String, operation: String) -> Result<()> {
    s.engine.control_feed(&account, &id, &operation).await
}

#[tauri::command]
async fn stream(s: S<'_>, account: String, reference: String, wish: StreamWish) -> Result<StreamInfo> {
    s.engine.stream(&account, &reference, wish).await
}

/// Hands a stream to the player the user has chosen in Windows.
#[tauri::command]
fn play_external(app: AppHandle, s: S, url: String) -> Result<()> {
    // Only our own addresses, which never contain line breaks.
    let ours = url.strip_prefix("http://127.0.0.1:").is_some_and(|r| r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/'));
    if !ours {
        return Err(Error::InvalidUrl);
    }
    let file = s.data.join("play.m3u");
    std::fs::write(&file, format!("#EXTM3U\r\n{url}\r\n"))?;
    app.opener().open_path(file.to_string_lossy(), None::<&str>).map_err(|_| Error::NotFound)
}

#[tauri::command]
async fn check_reputation_key(s: S<'_>) -> Result<()> {
    s.engine.check_reputation_key().await
}

#[tauri::command]
async fn start_sign_in(s: S<'_>, provider: String) -> Result<SignIn> {
    s.engine.start_sign_in(&provider).await
}

#[tauri::command]
async fn finish_sign_in(s: S<'_>, provider: String, account: String, device_code: String) -> Result<bool> {
    s.engine.finish_sign_in(&provider, &account, &device_code).await
}

#[tauri::command]
async fn sign_in_storage(s: S<'_>, destination: String) -> Result<()> {
    s.engine.sign_in_storage(&destination).await
}

#[tauri::command]
async fn check_storage(s: S<'_>, destination: String) -> Result<()> {
    s.engine.check_storage(&destination).await
}

#[tauri::command]
async fn forget_storage(s: S<'_>, destination: String) -> Result<()> {
    s.engine.forget_storage(&destination).await
}

/// Opens a finished download. Files that could do harm are only opened once
/// the user has `confirmed`; until then the reason is returned.
#[tauri::command]
fn open_file(app: AppHandle, s: S, id: Id, confirmed: bool) -> Result<Option<Risk>> {
    let item = s.engine.item(id)?;
    if item.status != Status::Completed || !item.path().exists() {
        return Err(Error::NotFound);
    }
    let flagged = item.report.as_ref().is_some_and(Report::is_threat).then_some(Risk::Flagged);
    let danger = flagged.or(risk(&item.file_name)).filter(|_| !confirmed && s.engine.settings().privacy.warn_risky);
    if danger.is_none() {
        app.opener().open_path(item.path().to_string_lossy(), None::<&str>).map_err(|_| Error::NotFound)?;
    }
    Ok(danger)
}

#[tauri::command]
fn reveal_file(app: AppHandle, s: S, id: Id) -> Result<()> {
    let item = s.engine.item(id)?;
    let found = [item.path(), item.part_path()].into_iter().find(|p| p.exists());
    let res = match found {
        Some(p) => app.opener().reveal_item_in_dir(p),
        None if item.dir.is_dir() => app.opener().open_path(item.dir.to_string_lossy(), None::<&str>),
        None => return Err(Error::NotFound),
    };
    res.map_err(|_| Error::NotFound)
}

#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<()> {
    if !url.starts_with("https://") {
        return Err(Error::InvalidUrl);
    }
    app.opener().open_url(url, None::<&str>).map_err(|_| Error::InvalidUrl)
}

/// Windows lets only the user decide which program opens torrents.
#[tauri::command]
fn choose_defaults(app: AppHandle) -> Result<()> {
    platform::register_types()?;
    let page = "ms-settings:defaultapps?registeredAppUser=Downdraft";
    app.opener().open_url(page, None::<&str>).map_err(|_| Error::NotFound)
}

/// Opens the add-on in Firefox, which then asks whether to install it.
#[tauri::command]
async fn install_extension(app: AppHandle, s: S<'_>, browser: String) -> Result<()> {
    crate::restart_bridge(&app);
    if browser == "firefox" && s.engine.exists(EXTENSION).await && platform::open_in_firefox(EXTENSION) {
        return Ok(());
    }
    app.opener().open_url(EXTENSION_HELP, None::<&str>).map_err(|_| Error::NotFound)
}

#[tauri::command]
fn finish_action(app: AppHandle, action: FinishAction) {
    platform::finish(&app, action)
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<UpdateState> {
    updates::check(&app).await
}

#[tauri::command]
fn install_update(app: AppHandle) {
    crate::quit_with(&app, After::Restart)
}
