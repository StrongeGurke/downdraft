//! Windows integration that Tauri does not cover.

use crate::App;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use downdraft_engine::{FinishAction, NewDownload};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

/// Folder for settings and state. The environment variable lets tests and
/// portable setups keep it elsewhere.
pub fn data_dir() -> Option<PathBuf> {
    match std::env::var_os("DOWNDRAFT_DATA") {
        Some(dir) => Some(dir.into()),
        None => Some(dirs::data_local_dir()?.join("io.github.strongegurke.downdraft")),
    }
}

/// A development build next to an installed one must not take its place in
/// Windows and the browsers.
pub fn is_trial() -> bool {
    cfg!(debug_assertions) && std::env::var_os("DOWNDRAFT_DATA").is_some()
}

/// Addresses, torrents and NZB files on the command line.
pub fn downloads_from(args: &[String]) -> Vec<NewDownload> {
    let mut out = Vec::new();
    for arg in args.iter().skip(1).filter(|a| !a.starts_with("--")) {
        match source_file(Path::new(arg)) {
            Some(new) => out.push(new),
            None => {
                out.extend(downdraft_engine::extract_urls(arg).into_iter().map(|url| NewDownload { url, ..Default::default() }))
            }
        }
    }
    out
}

fn source_file(path: &Path) -> Option<NewDownload> {
    let ext = path.extension()?.to_ascii_lowercase();
    if ext != "torrent" && ext != "nzb" || std::fs::metadata(path).ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    Some(NewDownload { source: Some(STANDARD.encode(std::fs::read(path).ok()?)), ..Default::default() })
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
            tokio::time::sleep(Duration::from_secs(1)).await;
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
            if urls.is_empty() {
                continue;
            }
            if app.get_webview_window("main").is_none() && settings.notifications {
                let (title, body) = match settings.language.as_str() {
                    "de" => ("Download-Link kopiert", "Downdraft öffnen, um ihn zu laden."),
                    _ => ("Download link copied", "Open Downdraft to load it."),
                };
                crate::notify::show(&app, title, Some(body), true);
            }
            crate::tell(&app, downdraft_ui::protocol::Line::Clipboard(urls));
        }
    });
}

fn looks_like_file(url: &str, settings: &downdraft_engine::Settings) -> bool {
    if url.starts_with("magnet:") {
        return true;
    }
    let path = url.split(['?', '#']).next().unwrap_or("");
    let name = path.splitn(4, '/').nth(3).and_then(|p| p.rsplit('/').next()).unwrap_or("");
    settings.category_of(name) != downdraft_engine::Settings::OTHER
}

/// Lists the app as a possible handler for magnet links, torrents and NZB
/// files. Which program opens them stays the user's decision.
#[cfg(windows)]
pub fn register_types() -> std::io::Result<()> {
    let exe = std::env::current_exe()?.display().to_string();
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let set = |key: &str, name: &str, value: &str| user.create_subkey(key)?.0.set_value(name, &value);
    for (id, title) in [("Downdraft.File", "Download description"), ("Downdraft.Magnet", "Magnet link")] {
        let class = format!(r"Software\Classes\{id}");
        set(&class, "", title)?;
        set(&format!(r"{class}\DefaultIcon"), "", &format!("\"{exe}\",0"))?;
        set(&format!(r"{class}\shell\open\command"), "", &format!("\"{exe}\" \"%1\""))?;
    }
    set(r"Software\Classes\Downdraft.Magnet", "URL Protocol", "")?;
    // Notifications of a portable copy need a name, too.
    set(r"Software\Classes\AppUserModelId\io.github.strongegurke.downdraft", "DisplayName", "Downdraft")?;
    let base = r"Software\Downdraft\Capabilities";
    set(base, "ApplicationName", "Downdraft")?;
    set(base, "ApplicationDescription", "Download manager")?;
    set(&format!(r"{base}\FileAssociations"), ".torrent", "Downdraft.File")?;
    set(&format!(r"{base}\FileAssociations"), ".nzb", "Downdraft.File")?;
    set(&format!(r"{base}\URLAssociations"), "magnet", "Downdraft.Magnet")?;
    set(r"Software\RegisteredApplications", "Downdraft", base)
}

#[cfg(not(windows))]
pub fn register_types() -> std::io::Result<()> {
    Ok(())
}

/// Opens an address in Firefox, whatever the default browser is.
#[cfg(windows)]
pub fn open_in_firefox(url: &str) -> bool {
    use winreg::{
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        RegKey,
    };
    let key = r"Software\Microsoft\Windows\CurrentVersion\App Paths\firefox.exe";
    let path = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| RegKey::predef(root).open_subkey(key).ok()?.get_value::<String, _>("").ok());
    path.is_some_and(|p| std::process::Command::new(p.trim_matches('"')).arg(url).spawn().is_ok())
}

#[cfg(not(windows))]
pub fn open_in_firefox(_: &str) -> bool {
    false
}

pub fn finish(app: &AppHandle, action: FinishAction) {
    match action {
        FinishAction::None => {}
        FinishAction::Exit => crate::quit(app),
        FinishAction::Sleep => sleep(),
        FinishAction::Shutdown => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = app.state::<App>().engine.shutdown().await;
                let _ = std::process::Command::new("shutdown").args(["/s", "/t", "5"]).spawn();
                app.exit(0);
            });
        }
    }
}

/// Lets another process of ours come to the front, which Windows only allows
/// to the program the user is working with.
#[cfg(windows)]
pub fn let_to_front(process: u32) {
    // SAFETY: takes a plain number and fails without consequences.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(process);
    }
}

#[cfg(not(windows))]
pub fn let_to_front(_: u32) {}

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
        assert!(looks_like_file("magnet:?xt=urn:btih:abc", &s));
        assert!(!looks_like_file("https://x.example/article", &s));
        assert!(!looks_like_file("https://example.zip", &s));
        assert!(!looks_like_file("https://x.example/?f=a.zip", &s));
    }

    #[test]
    fn reads_the_command_line() {
        let file = std::env::temp_dir().join(format!("dd-{}.NZB", downdraft_engine::random_hex(6)));
        std::fs::write(&file, "<nzb/>").unwrap();
        let magnet = "magnet:?xt=urn:btih:abc&tr=http://t.example/announce";
        let args =
            ["d.exe", "--hidden", "https://x.example/a", magnet, &file.to_string_lossy(), "C:/secret.txt"].map(String::from);
        let got = downloads_from(&args);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(got.iter().map(|d| d.url.as_str()).collect::<Vec<_>>(), ["https://x.example/a", magnet, ""]);
        assert_eq!(got[2].source.as_deref(), Some("PG56Yi8+"));
    }
}
