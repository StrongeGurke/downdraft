//! Windows integration that Tauri does not cover.

use crate::App;
use downdraft_engine::FinishAction;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub fn is_german(language: &str) -> bool {
    match language {
        "de" => true,
        "system" => system_is_german(),
        _ => false,
    }
}

#[cfg(windows)]
fn system_is_german() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: takes no arguments and only returns a language id. The low ten
    // bits are the primary language, 0x07 is German.
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x07 }
}

#[cfg(not(windows))]
fn system_is_german() -> bool {
    std::env::var("LANG").is_ok_and(|l| l.starts_with("de"))
}

/// Changes whenever the clipboard content does, without opening it.
#[cfg(windows)]
fn clipboard_serial() -> u32 {
    // SAFETY: no arguments, no side effects.
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

#[cfg(not(windows))]
fn clipboard_serial() -> u32 {
    0
}

/// Offers copied addresses that look like downloads.
pub fn watch_clipboard(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last = clipboard_serial();
        loop {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let serial = clipboard_serial();
            if serial == last {
                continue;
            }
            last = serial;
            let settings = app.state::<App>().engine.settings();
            if !settings.watch_clipboard {
                continue;
            }
            let Ok(text) = app.clipboard().read_text() else { continue };
            if text.len() > 200_000 {
                continue;
            }
            let urls: Vec<String> =
                downdraft_engine::extract_urls(&text).into_iter().filter(|u| looks_like_file(u, &settings)).collect();
            if !urls.is_empty() {
                let _ = app.emit("clipboard", urls);
            }
        }
    });
}

fn looks_like_file(url: &str, settings: &downdraft_engine::Settings) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let name = path.splitn(4, '/').nth(3).and_then(|p| p.rsplit('/').next()).unwrap_or("");
    settings.category_of(name) != downdraft_engine::Settings::OTHER
}

pub fn finish(app: &AppHandle, action: FinishAction) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match action {
            FinishAction::None => {}
            FinishAction::Exit => crate::quit(&app),
            FinishAction::Sleep => sleep(),
            FinishAction::Shutdown => {
                let _ = app.state::<App>().engine.shutdown().await;
                let _ = std::process::Command::new("shutdown").args(["/s", "/t", "5"]).spawn();
                app.exit(0);
            }
        }
    });
}

#[cfg(windows)]
fn sleep() {
    // SAFETY: plain flags; the call only asks the system to suspend.
    unsafe {
        windows_sys::Win32::System::Power::SetSuspendState(false, false, false);
    }
}

#[cfg(not(windows))]
fn sleep() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_file_links_trigger_the_clipboard_watcher() {
        let s = downdraft_engine::Settings::default();
        assert!(looks_like_file("https://x.example/a/setup.EXE?dl=1", &s));
        assert!(!looks_like_file("https://x.example/article", &s));
        assert!(!looks_like_file("https://example.zip", &s));
        assert!(!looks_like_file("https://x.example/?f=a.zip", &s));
    }
}
