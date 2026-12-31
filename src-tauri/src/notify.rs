//! Windows notifications. They never take the focus; a click opens Downdraft.

use crate::{platform, window, App};
use downdraft_engine::Item;
use downdraft_ui::{protocol::Line, text};
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Manager};
use tauri_winrt_notification::{Sound, Toast};

/// Downloads that arrive within this time are announced together.
const GATHER: Duration = Duration::from_millis(1200);
/// Names listed in one notification.
const NAMES: usize = 3;

#[derive(Debug, Clone, Copy)]
pub enum Arrival {
    Started,
    /// Held back until the user has agreed.
    Waiting,
}

/// What arrived and has not been announced yet. A name of `None` is private.
#[derive(Default)]
pub struct Gathered(Mutex<[Vec<Option<String>>; 2]>);

/// The name as it may appear outside of the window.
pub fn public_name(item: &Item, private: bool) -> Option<String> {
    (!private && !item.incognito).then(|| item.file_name.clone())
}

pub fn arrived(app: &AppHandle, kind: Arrival, names: Vec<Option<String>>) {
    let slot = kind as usize;
    {
        let state = app.state::<App>();
        let mut gathered = state.arrivals.0.lock().unwrap();
        let first = gathered[slot].is_empty();
        gathered[slot].extend(names);
        if !first || gathered[slot].is_empty() {
            return;
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(GATHER).await;
        let names = std::mem::take(&mut app.state::<App>().arrivals.0.lock().unwrap()[slot]);
        announce(&app, kind, names);
    });
}

fn announce(app: &AppHandle, kind: Arrival, names: Vec<Option<String>>) {
    let settings = app.state::<App>().engine.settings();
    let (title, body) = message(kind, &names);
    let focused = window::has_focus(app);
    match kind {
        // The window says it itself.
        Arrival::Started if focused => window::update(app, Line::Added(joined(&title, body))),
        Arrival::Started if settings.notifications && settings.notify_added => {
            show(app, &title, body.as_deref(), true);
        }
        Arrival::Started => {}
        Arrival::Waiting if focused => {}
        // A download must never wait without anyone knowing.
        Arrival::Waiting => {
            if !settings.notifications || !show(app, &title, body.as_deref(), false) {
                window::show(app);
            }
        }
    }
}

fn joined(title: &str, body: Option<String>) -> String {
    match body {
        Some(body) => format!("{title}: {}", body.replace('\n', ", ")),
        None => title.into(),
    }
}

/// Title and text. With one private download no name is given at all.
fn message(kind: Arrival, names: &[Option<String>]) -> (String, Option<String>) {
    let (one, many) = match kind {
        Arrival::Started => ("nStarted", "nStartedMany"),
        Arrival::Waiting => ("nWaiting", "nWaitingMany"),
    };
    let title = if names.len() == 1 { text::t(one).to_owned() } else { text::tf(many, &[&names.len().to_string()]) };
    let body = names.iter().cloned().collect::<Option<Vec<_>>>().map(|all| {
        let mut lines = all.iter().take(NAMES).cloned().collect::<Vec<_>>();
        if all.len() > NAMES {
            lines.push(text::tf("nMore", &[&(all.len() - NAMES).to_string()]));
        }
        lines.join("\n")
    });
    (title, body.filter(|b| !b.is_empty()))
}

/// Returns whether Windows has accepted the notification.
pub fn show(app: &AppHandle, title: &str, body: Option<&str>, quiet: bool) -> bool {
    // A trial build is not registered and has to borrow an identity.
    let id = if platform::is_trial() { Toast::POWERSHELL_APP_ID } else { &app.config().identifier };
    let mut toast = Toast::new(id).title(title);
    if let Some(body) = body {
        toast = toast.text1(body);
    }
    if quiet {
        toast = toast.sound(None::<Sound>);
    }
    let handle = app.clone();
    toast
        .on_activated(move |_| {
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || window::show(&app));
            Ok(())
        })
        .show()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gathers_names_and_keeps_private_ones_out() {
        text::set_language("en");
        let name = |n: &str| Some(n.to_owned());
        assert_eq!(message(Arrival::Started, &[name("a.zip")]), ("Download started".into(), name("a.zip")));
        let five: Vec<_> = ["a", "b", "c", "d", "e"].into_iter().map(name).collect();
        assert_eq!(message(Arrival::Started, &five), ("5 downloads started".into(), name("a\nb\nc\nand 2 more")));
        assert_eq!(message(Arrival::Started, &[name("a"), None]).1, None);
        assert_eq!(message(Arrival::Waiting, &[None]), ("A download is waiting for your OK".into(), None));
    }
}
