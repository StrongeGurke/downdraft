#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod commands;
mod native;
mod platform;
mod updates;

use downdraft_engine::{risk, AfterAction, BrowserRule, Engine, Event, NewDownload, Status};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{
    async_runtime::JoinHandle,
    menu::{Menu, MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    window::{ProgressBarState, ProgressBarStatus},
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewWindowBuilder, WindowEvent, Wry,
};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use updates::{After, Updates};

pub struct App {
    pub engine: Arc<Engine>,
    pub data: PathBuf,
    pub updates: Updates,
    window: Mutex<Window>,
    bridge: Mutex<Option<JoinHandle<()>>>,
}

/// The window only exists while it is open, because an idle web view needs far
/// more memory than everything else.
#[derive(Default)]
struct Window {
    opening: bool,
    /// The page has loaded and listens to events.
    ready: bool,
    /// Events the page still has to hear about.
    waiting: Vec<(&'static str, serde_json::Value)>,
    place: Option<(PhysicalPosition<i32>, PhysicalSize<u32>, bool)>,
}

pub fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        // The page shows a new window itself as soon as it is drawn.
        if app.state::<App>().window.lock().unwrap().ready {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
        return;
    }
    {
        let state = app.state::<App>();
        let mut window = state.window.lock().unwrap();
        if std::mem::replace(&mut window.opening, true) {
            return;
        }
        window.ready = false;
    }
    let app = app.clone();
    // Creating a window inside of an event handler would block forever.
    tauri::async_runtime::spawn(async move {
        let state = app.state::<App>();
        let mut b = match WebviewWindowBuilder::from_config(&app, &app.config().app.windows[0]) {
            Ok(b) => b,
            Err(_) => return state.window.lock().unwrap().opening = false,
        };
        if std::env::var_os("DOWNDRAFT_DATA").is_some() {
            b = b.data_directory(state.data.join("webview"));
        }
        let built = b.build();
        let place = state.window.lock().unwrap().place;
        if let (Ok(w), Some((position, size, maximized))) = (&built, place) {
            let _ = w.set_size(size);
            let _ = w.set_position(position);
            if maximized {
                let _ = w.maximize();
            }
        }
        state.window.lock().unwrap().opening = false;
    });
}

/// Sends an event to the page, or keeps it until there is one.
pub fn tell(app: &AppHandle, event: &'static str, payload: impl serde::Serialize) {
    let state = app.state::<App>();
    let mut window = state.window.lock().unwrap();
    let Ok(payload) = serde_json::to_value(payload) else { return };
    if window.ready {
        let _ = app.emit(event, payload);
    } else {
        // Only the latest clipboard contents are of interest.
        window.waiting.retain(|(e, _)| *e != event || event != "clipboard");
        window.waiting.push((event, payload));
    }
}

/// The page is drawn and listening.
pub fn window_ready(app: &AppHandle) {
    let waiting = {
        let state = app.state::<App>();
        let mut window = state.window.lock().unwrap();
        window.ready = true;
        std::mem::take(&mut window.waiting)
    };
    show_window(app);
    for (event, payload) in waiting {
        let _ = app.emit(event, payload);
    }
}

pub fn quit(app: &AppHandle) {
    quit_with(app, After::Exit);
}

/// Stops all transfers cleanly, installs an update if there is one and ends
/// the process.
pub fn quit_with(app: &AppHandle, after: After) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
        let state = app.state::<App>();
        let _ = state.engine.shutdown().await;
        let _ = std::fs::remove_file(bridge::address_file(&state.data));
        updates::install(&app, after).await;
        app.exit(0);
    });
}

/// Handles downloads from outside of the window: browser, command line and
/// other programs. `caught` ones were not requested from us explicitly.
/// Returns whether they are taken care of.
pub fn offer(app: &AppHandle, downloads: Vec<NewDownload>, caught: bool) -> bool {
    let engine = &app.state::<App>().engine;
    // What we cannot load has to stay with the browser.
    let downloads: Vec<_> = downloads.into_iter().filter(NewDownload::is_supported).collect();
    if downloads.is_empty() {
        return false;
    }
    let settings = engine.settings();
    let rule = |d: &NewDownload| {
        let name = d.file_name.clone().unwrap_or_else(|| d.url.split(['?', '#']).next().unwrap_or("").into());
        settings.category(settings.category_of(&name)).map_or(BrowserRule::Default, |c| c.browser)
    };
    let rule = if caught { downloads.first().map_or(BrowserRule::Default, rule) } else { BrowserRule::Default };
    let ask = match rule {
        BrowserRule::Ignore => return false,
        BrowserRule::Ask => true,
        BrowserRule::Start => false,
        BrowserRule::Default => settings.confirm_browser,
    };
    let offers: Vec<_> = downloads.iter().map(commands::Offer::from).collect();
    // Whatever cannot simply be started needs a decision, too.
    if ask || engine.add(downloads, true).is_err() {
        show_window(app);
        tell(app, "offer", offers);
    } else {
        tell(app, "added", ());
    }
    true
}

/// (Re)starts the connection to the browser extension to match the settings.
pub fn restart_bridge(app: &AppHandle) {
    let state = app.state::<App>();
    let on = state.engine.settings().browser_integration;
    let mut slot = state.bridge.lock().unwrap();
    if let Some(old) = slot.take() {
        old.abort();
    }
    let _ = std::fs::remove_file(bridge::address_file(&state.data));
    if !platform::is_trial() {
        let _ = native::register(&state.data, on);
    }
    if !on {
        return;
    }
    let (app, data) = (app.clone(), state.data.clone());
    *slot = Some(tauri::async_runtime::spawn(async move {
        let on_message: bridge::OnMessage = Arc::new(move |m| {
            let taken = match m {
                bridge::Message::Status => false,
                bridge::Message::Add { downloads, caught } => offer(&app, downloads, caught),
            };
            bridge::Reply { ok: true, taken, version: env!("CARGO_PKG_VERSION") }
        });
        while bridge::serve(&data, on_message.clone()).await.is_err() {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    }));
}

fn forward_events(app: AppHandle, engine: Arc<Engine>) {
    let mut rx = engine.subscribe();
    tauri::async_runtime::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        let idle = || !engine.items().iter().any(|i| i.status == Status::Active);
        loop {
            let event = match rx.recv().await {
                Ok(e) => e,
                Err(RecvError::Lagged(_)) => {
                    let _ = app.emit("resync", ());
                    continue;
                }
                Err(RecvError::Closed) => return,
            };
            match &event {
                Event::Progress(list) => {
                    let known: Vec<_> = list.iter().filter_map(|p| Some((p.downloaded, p.total?))).collect();
                    let (done, total) = known.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
                    set_taskbar(&app, (total > 0).then(|| done * 100 / total));
                }
                Event::Finished { id, ok } => {
                    if idle() {
                        set_taskbar(&app, None);
                    }
                    finished(&app, &engine, *id, *ok);
                }
                Event::Item(_) if idle() => set_taskbar(&app, None),
                Event::SignInPage(url) => {
                    let _ = app.opener().open_url(url, None::<&str>);
                }
                Event::QueueDone { .. } => {
                    show_window(&app);
                    tell(&app, "engine", &event);
                    continue;
                }
                _ => {}
            }
            // A closed window loads everything when it opens again.
            if app.get_webview_window("main").is_some() {
                let _ = app.emit("engine", &event);
            }
        }
    });
}

fn set_taskbar(app: &AppHandle, percent: Option<u64>) {
    if let Some(w) = app.get_webview_window("main") {
        let status = if percent.is_some() { ProgressBarStatus::Normal } else { ProgressBarStatus::None };
        let _ = w.set_progress_bar(ProgressBarState { status: Some(status), progress: percent });
    }
}

fn finished(app: &AppHandle, engine: &Engine, id: u64, ok: bool) {
    let Ok(item) = engine.item(id) else { return };
    let settings = engine.settings();
    let flagged = item.report.as_ref().is_some_and(downdraft_engine::Report::is_threat);
    if ok && !item.moved && !flagged {
        let after = settings.category(&item.category).map_or(AfterAction::None, |c| c.after);
        // Programs are never started by themselves.
        let _ = match after {
            AfterAction::Open if risk(&item.file_name).is_none() => {
                app.opener().open_path(item.path().to_string_lossy(), None::<&str>)
            }
            AfterAction::Open | AfterAction::Reveal => app.opener().reveal_item_in_dir(item.path()),
            _ => Ok(()),
        };
    }
    let focused = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
    if !settings.notifications || focused {
        return;
    }
    let title = match (ok, settings.language.as_str()) {
        (true, "de") => "Download abgeschlossen",
        (true, _) => "Download complete",
        (false, "de") => "Download fehlgeschlagen",
        (false, _) => "Download failed",
    };
    let mut n = app.notification().builder().title(title);
    if !settings.privacy.private_notifications && !item.incognito {
        n = n.body(item.file_name);
    }
    let _ = n.show();
}

const TRAY: &str = "main";

fn tray_menu(app: &AppHandle, language: &str) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, en: &str, de: &str| MenuItemBuilder::with_id(id, if language == "de" { de } else { en }).build(app);
    MenuBuilder::new(app)
        .item(&item("show", "Open Downdraft", "Downdraft öffnen")?)
        .separator()
        .item(&item("resume", "Resume all", "Alle fortsetzen")?)
        .item(&item("pause", "Pause all", "Alle anhalten")?)
        .separator()
        .item(&item("quit", "Quit", "Beenden")?)
        .build()
}

pub fn translate_tray(app: &AppHandle, language: &str) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY), tray_menu(app, language)) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn build_tray(app: &AppHandle, language: &str) -> tauri::Result<()> {
    let menu = tray_menu(app, language)?;
    let mut tray = TrayIconBuilder::with_id(TRAY).tooltip("Downdraft").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, e| {
        let engine = &app.state::<App>().engine;
        let with = |s: &[Status]| engine.items().iter().filter(|i| s.contains(&i.status)).map(|i| i.id).collect::<Vec<_>>();
        match e.id().as_ref() {
            "show" => show_window(app),
            "resume" => engine.resume(&with(&[Status::Paused, Status::Failed])),
            "pause" => engine.pause(&with(&[Status::Active, Status::Queued])),
            "quit" => quit(app),
            _ => {}
        }
    })
    .on_tray_icon_event(|tray, e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            show_window(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

/// Reacts to the command line of this or a second start.
fn started(app: &AppHandle, args: &[String]) {
    let new = platform::downloads_from(args);
    if !new.is_empty() {
        offer(app, new, false);
    } else if !args.iter().any(|a| a == "--hidden") {
        show_window(app);
    }
}

fn setup(app: &AppHandle, data: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&data)?;
    let downloads = app.path().download_dir()?;
    let state_file = data.join("state.json");
    let engine = tauri::async_runtime::block_on(async { Engine::start(state_file, downloads) })?;
    app.manage(App {
        engine: engine.clone(),
        data,
        updates: Updates::default(),
        window: Mutex::default(),
        bridge: Mutex::default(),
    });
    build_tray(app, &engine.settings().language)?;
    forward_events(app.clone(), engine);
    restart_bridge(app);
    if !platform::is_trial() {
        let _ = platform::register_types();
    }
    platform::watch_clipboard(app.clone());
    updates::run(app.clone());
    started(app, &std::env::args().collect::<Vec<_>>());
    Ok(())
}

fn on_window_event(w: &tauri::Window, e: &WindowEvent) {
    let state = w.state::<App>();
    match e {
        WindowEvent::CloseRequested { api, .. } => {
            if !state.engine.settings().close_to_tray {
                api.prevent_close();
                return quit(w.app_handle());
            }
            let maximized = w.is_maximized().unwrap_or(false);
            if let (Ok(position), Ok(size), false) = (w.outer_position(), w.inner_size(), w.is_minimized().unwrap_or(false)) {
                let mut window = state.window.lock().unwrap();
                // Remember the size to go back to, not that of the screen.
                window.place = match (maximized, window.place) {
                    (true, Some((p, s, _))) => Some((p, s, true)),
                    (true, None) => None,
                    (false, _) => Some((position, size, false)),
                };
            }
        }
        WindowEvent::Destroyed => state.window.lock().unwrap().ready = false,
        _ => {}
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(data) = platform::data_dir() else { return };
    if native::is_call(&args) {
        return native::run(&data);
    }
    tauri::Builder::default()
        // Has to be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| started(app, &args)))
        .plugin(tauri_plugin_autostart::init(Default::default(), Some(vec!["--hidden"])))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| setup(app.handle(), data))
        .on_window_event(on_window_event)
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("failed to start Downdraft")
        .run(|_, e| {
            // The app stays in the tray without a window.
            if let RunEvent::ExitRequested { code: None, api, .. } = e {
                api.prevent_exit();
            }
        });
}
