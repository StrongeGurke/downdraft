#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod commands;
mod native;
mod notify;
mod platform;
mod player;
mod updates;
mod window;

use downdraft_engine::{risk, AfterAction, BrowserRule, Engine, Event, NewDownload, Status};
use downdraft_ui::{protocol::Line, text};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{
    async_runtime::JoinHandle,
    menu::{Menu, MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, RunEvent, Wry,
};
use tauri_plugin_opener::OpenerExt;
use updates::{After, Updates};
use window::{show, tell};

pub struct App {
    pub engine: Arc<Engine>,
    pub data: PathBuf,
    pub updates: Updates,
    pub window: Mutex<window::Window>,
    pub playing: player::Slot,
    pub arrivals: notify::Gathered,
    /// The program is ending, so no new window may open.
    pub quitting: AtomicBool,
    bridge: Mutex<Option<JoinHandle<()>>>,
}

pub fn quit(app: &AppHandle) {
    quit_with(app, After::Exit);
}

/// Stops all transfers cleanly, installs an update if there is one and ends
/// the process.
pub fn quit_with(app: &AppHandle, after: After) {
    if app.state::<App>().quitting.swap(true, Ordering::Relaxed) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        window::close(&app).await;
        let state = app.state::<App>();
        // What still waits for an answer stays in the list instead of getting lost.
        let waiting = window::take_offers(&app);
        if !waiting.is_empty() {
            let _ = state.engine.add(waiting, false);
        }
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
    let offers = downloads.clone();
    let private = settings.privacy.private_notifications;
    let added = if ask { None } else { engine.add(downloads, true).ok() };
    match added {
        Some(ids) => {
            let names = ids.iter().filter_map(|&id| engine.item(id).ok()).map(|i| notify::public_name(&i, private)).collect();
            notify::arrived(app, notify::Arrival::Started, names);
        }
        // Whatever cannot simply be started needs a decision. The window does
        // not open by itself for that, it is asked for once it is there.
        None => {
            let names = offers
                .iter()
                .map(|d| {
                    let name = d.file_name.clone().or_else(|| d.url.starts_with("http").then(|| text::last(&d.url).to_owned()));
                    name.filter(|_| !private && !d.incognito)
                })
                .collect();
            tell(app, Line::Offer(offers));
            notify::arrived(app, notify::Arrival::Waiting, names);
        }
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
                bridge::Message::Show => {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || show(&handle));
                    false
                }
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
        loop {
            let event = match rx.recv().await {
                Ok(e) => e,
                Err(RecvError::Lagged(_)) => {
                    window::update(&app, Line::Resync);
                    continue;
                }
                Err(RecvError::Closed) => return,
            };
            match &event {
                Event::Finished { id, ok } => finished(&app, &engine, *id, *ok),
                Event::SignInPage(url) => {
                    let _ = app.opener().open_url(url, None::<&str>);
                }
                Event::QueueDone { .. } => {
                    show(&app);
                    tell(&app, Line::Engine(Box::new(event)));
                    continue;
                }
                _ => {}
            }
            // A closed window loads everything when it opens again.
            window::update(&app, Line::Engine(Box::new(event)));
        }
    });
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
    if !settings.notifications || window::has_focus(app) {
        return;
    }
    let body = notify::public_name(&item, settings.privacy.private_notifications).map(|name| {
        let reason = item.error.filter(|_| !ok).map(|e| text::failure(&e.code, &e.message));
        [Some(name), reason].into_iter().flatten().collect::<Vec<_>>().join("\n")
    });
    notify::show(app, text::t(if ok { "nDone" } else { "nFailed" }), body.as_deref(), false);
}

const TRAY: &str = "main";

fn tray_menu(app: &AppHandle, language: &str) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, en: &str, de: &str| MenuItemBuilder::with_id(id, if language == "de" { de } else { en }).build(app);
    MenuBuilder::new(app)
        .item(&item("show", "Open Downdraft", "Downdraft öffnen")?)
        .separator()
        .item(&item("resume", "Resume all", "Alle fortsetzen")?)
        .item(&item("pause", "Pause all", "Alle anhalten")?)
        .item(&item("focus", "Focus mode on/off", "Fokusmodus an/aus")?)
        .separator()
        .item(&item("quit", "Quit", "Beenden")?)
        .build()
}

/// Everything outside of the window that is written in the user's language.
pub fn translate(app: &AppHandle, language: &str) {
    text::set_language(language);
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
            "show" => show(app),
            "focus" => engine.set_focus(!engine.settings().focus.active),
            "resume" => engine.resume(&with(&[Status::Paused, Status::Failed])),
            "pause" => engine.pause(&with(&[Status::Active, Status::Queued])),
            "quit" => quit(app),
            _ => {}
        }
    })
    .on_tray_icon_event(|tray, e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            show(tray.app_handle());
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
        show(app);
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
        playing: Mutex::default(),
        arrivals: Default::default(),
        quitting: AtomicBool::new(false),
        bridge: Mutex::default(),
    });
    text::set_language(&engine.settings().language);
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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--window") {
        return downdraft_ui::run();
    }
    let Some(data) = platform::data_dir() else { return };
    if native::is_call(&args) {
        return native::run(&data);
    }
    tauri::Builder::default()
        // Has to be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| started(app, &args)))
        .plugin(tauri_plugin_autostart::init(Default::default(), Some(vec!["--hidden"])))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| setup(app.handle(), data))
        .invoke_handler(player::handler())
        .build(tauri::generate_context!())
        .expect("failed to start Downdraft")
        .run(|_, e| {
            // The app stays in the tray without a window.
            if let RunEvent::ExitRequested { code: None, api, .. } = e {
                api.prevent_exit();
            }
        });
}
