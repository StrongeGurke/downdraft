#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod commands;
mod platform;

use downdraft_engine::{Engine, Event, NewDownload, Status};
use std::sync::{Arc, Mutex};
use tauri::{
    async_runtime::JoinHandle,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    window::{ProgressBarState, ProgressBarStatus},
    AppHandle, Emitter, Manager, WindowEvent,
};
use tauri_plugin_notification::NotificationExt;

pub struct App {
    pub engine: Arc<Engine>,
    bridge: Mutex<Option<JoinHandle<()>>>,
}

pub fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Stops all transfers cleanly before the process ends.
pub fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
        let _ = app.state::<App>().engine.shutdown().await;
        app.exit(0);
    });
}

/// Hands downloads from outside the window (browser, command line) to the UI.
pub fn offer(app: &AppHandle, downloads: Vec<NewDownload>) {
    let state = app.state::<App>();
    let settings = state.engine.settings();
    if settings.confirm_browser {
        show_window(app);
        let list: Vec<_> = downloads.iter().map(commands::Offer::from).collect();
        let _ = app.emit("offer", list);
    } else if state.engine.add(downloads, true).is_ok() && settings.notifications {
        let _ = app.emit("added", ());
    }
}

/// (Re)starts the endpoint for the browser extension to match the settings.
pub fn restart_bridge(app: &AppHandle) {
    let state = app.state::<App>();
    let s = state.engine.settings();
    let mut slot = state.bridge.lock().unwrap();
    if let Some(old) = slot.take() {
        old.abort();
    }
    if !s.browser_integration {
        return;
    }
    let handle = app.clone();
    *slot = Some(tauri::async_runtime::spawn(async move {
        let target = handle.clone();
        let on_add: bridge::OnAdd = Arc::new(move |d| offer(&target, d));
        // The old listener may need a moment to release the port.
        for _ in 0..5 {
            if let Err(e) = bridge::serve(s.browser_port, s.browser_token.clone(), on_add.clone()).await {
                let _ = handle.emit("bridge-error", e.to_string());
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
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
                    if !engine.items().iter().any(|i| i.status == Status::Active) {
                        set_taskbar(&app, None);
                    }
                    if engine.settings().notifications {
                        notify(&app, &engine, *id, *ok);
                    }
                }
                Event::Item(_) if !engine.items().iter().any(|i| i.status == Status::Active) => set_taskbar(&app, None),
                Event::QueueDone { .. } => show_window(&app),
                _ => {}
            }
            let _ = app.emit("engine", &event);
        }
    });
}

fn set_taskbar(app: &AppHandle, percent: Option<u64>) {
    if let Some(w) = app.get_webview_window("main") {
        let status = if percent.is_some() { ProgressBarStatus::Normal } else { ProgressBarStatus::None };
        let _ = w.set_progress_bar(ProgressBarState { status: Some(status), progress: percent });
    }
}

fn notify(app: &AppHandle, engine: &Engine, id: u64, ok: bool) {
    let focused = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
    let Ok(item) = engine.item(id) else { return };
    if !focused {
        let german = platform::is_german(&engine.settings().language);
        let title = match (ok, german) {
            (true, true) => "Download abgeschlossen",
            (true, false) => "Download complete",
            (false, true) => "Download fehlgeschlagen",
            (false, false) => "Download failed",
        };
        let _ = app.notification().builder().title(title).body(item.file_name).show();
    }
}

fn build_tray(app: &tauri::App, german: bool) -> tauri::Result<()> {
    let label = |de: &'static str, en: &'static str| if german { de } else { en };
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let menu = MenuBuilder::new(app)
        .item(&item("show", label("Downdraft öffnen", "Open Downdraft"))?)
        .separator()
        .item(&item("resume", label("Alle fortsetzen", "Resume all"))?)
        .item(&item("pause", label("Alle anhalten", "Pause all"))?)
        .separator()
        .item(&item("quit", label("Beenden", "Quit"))?)
        .build()?;
    let mut tray = TrayIconBuilder::new().tooltip("Downdraft").menu(&menu).show_menu_on_left_click(false);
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

fn urls_from_args(args: &[String]) -> Vec<NewDownload> {
    let text = args.iter().skip(1).map(String::as_str).collect::<Vec<_>>().join("\n");
    downdraft_engine::extract_urls(&text).into_iter().map(|url| NewDownload { url, ..Default::default() }).collect()
}

fn main() {
    tauri::Builder::default()
        // Has to be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            show_window(app);
            let new = urls_from_args(&args);
            if !new.is_empty() {
                offer(app, new);
            }
        }))
        .plugin(tauri_plugin_autostart::init(Default::default(), Some(vec!["--hidden"])))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Lets tests and portable setups keep their data elsewhere.
            let data_dir = match std::env::var_os("DOWNDRAFT_DATA") {
                Some(dir) => dir.into(),
                None => app.path().app_local_data_dir()?,
            };
            let state_file = data_dir.join("state.json");
            let downloads = app.path().download_dir()?;
            let engine = tauri::async_runtime::block_on(async { Engine::start(state_file, downloads) })?;
            let mut settings = engine.settings();
            if settings.browser_token.is_empty() {
                settings.browser_token = bridge::new_token();
                engine.set_settings(settings.clone())?;
            }
            app.manage(App { engine: engine.clone(), bridge: Mutex::new(None) });
            build_tray(app, platform::is_german(&settings.language))?;
            forward_events(app.handle().clone(), engine);
            restart_bridge(app.handle());
            platform::watch_clipboard(app.handle().clone());
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                if w.state::<App>().engine.settings().close_to_tray {
                    let _ = w.hide();
                } else {
                    quit(w.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::load,
            commands::ready,
            commands::probe,
            commands::expand,
            commands::add,
            commands::pause,
            commands::resume,
            commands::restart,
            commands::remove,
            commands::set_url,
            commands::configure,
            commands::move_to_queue,
            commands::prioritize,
            commands::save_queue,
            commands::remove_queue,
            commands::set_queue_running,
            commands::set_settings,
            commands::new_token,
            commands::open_file,
            commands::reveal_file,
            commands::finish_action,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Downdraft");
}
