//! The window is a process of its own that only exists while it is open, so
//! nothing of it stays in memory. Both sides talk over its pipes, which nobody
//! else can reach.

use crate::{commands, notify, platform, App};
use downdraft_engine::NewDownload;
use downdraft_ui::protocol::{Ask, Line, Request};
use std::{
    future::Future,
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{atomic::Ordering, mpsc, Arc, Mutex},
    task::{Context, Poll, Waker},
    time::Duration,
};
use tauri::{async_runtime, AppHandle, Manager};

#[derive(Default)]
pub struct Window {
    open: Option<Open>,
    /// Lines the window still has to hear about.
    waiting: Vec<Line>,
    place: Option<String>,
}

struct Open {
    lines: mpsc::Sender<Line>,
    child: Arc<Mutex<Child>>,
    /// The first picture has been drawn.
    ready: bool,
    focused: bool,
    /// It is closing. `true` opens a new one afterwards.
    closing: Option<bool>,
}

fn with<R>(app: &AppHandle, f: impl FnOnce(&mut Window) -> R) -> R {
    f(&mut app.state::<App>().window.lock().unwrap())
}

pub fn is_open(app: &AppHandle) -> bool {
    with(app, |w| w.open.is_some())
}

pub fn has_focus(app: &AppHandle) -> bool {
    with(app, |w| w.open.as_ref().is_some_and(|o| o.focused))
}

pub fn show(app: &AppHandle) {
    if app.state::<App>().quitting.load(Ordering::Relaxed) {
        return;
    }
    let started = with(app, |w| {
        if let Some(o) = &mut w.open {
            if o.closing.is_some() {
                o.closing = Some(true);
            } else if o.ready {
                platform::let_to_front(o.child.lock().unwrap().id());
                let _ = o.lines.send(Line::Show);
            }
            return true;
        }
        match start(app, w.place.as_deref()) {
            Ok(o) => {
                w.open = Some(o);
                true
            }
            Err(_) => false,
        }
    });
    if !started {
        complain(app);
    }
}

fn start(app: &AppHandle, place: Option<&str>) -> std::io::Result<Open> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--window").args(place.map(|p| format!("--place={p}")));
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    platform::let_to_front(child.id());
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else { return Err(std::io::ErrorKind::BrokenPipe.into()) };
    let child = Arc::new(Mutex::new(child));
    let (lines, rx) = mpsc::channel::<Line>();
    std::thread::spawn(move || {
        for line in rx {
            let Ok(mut text) = serde_json::to_vec(&line) else { continue };
            text.push(b'\n');
            if stdin.write_all(&text).is_err() {
                return;
            }
        }
    });
    let (app, out, process) = (app.clone(), lines.clone(), child.clone());
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Ok(r) = serde_json::from_str::<Request>(&line) {
                handle(&app, r, &out);
            }
        }
        let ok = process.lock().unwrap().wait().is_ok_and(|s| s.success());
        closed(&app, ok);
    });
    Ok(Open { lines, child, ready: false, focused: false, closing: None })
}

/// Answers a request. What can be done at once is done in the order it was
/// asked for, everything else continues in the background.
fn handle(app: &AppHandle, r: Request, out: &mpsc::Sender<Line>) {
    match r.ask {
        Ask::Ready => {
            return with(app, |w| {
                let waiting = std::mem::take(&mut w.waiting);
                if let Some(o) = &mut w.open {
                    o.ready = true;
                    waiting.into_iter().for_each(|l| drop(o.lines.send(l)));
                }
            })
        }
        Ask::Focus { on } => {
            return with(app, |w| {
                if let Some(o) = &mut w.open {
                    o.focused = on;
                }
            })
        }
        Ask::Closing { place } => {
            return with(app, |w| {
                w.place = place.or(w.place.take());
                if let Some(o) = &mut w.open {
                    o.closing.get_or_insert(false);
                }
            })
        }
        _ => {}
    }
    let (app, out) = (app.clone(), out.clone());
    async_runtime::block_on(async {
        let mut work = Box::pin(async move {
            let answer = commands::answer(&app, r.ask).await;
            let _ = out.send(Line::Answer(r.id, answer));
        });
        if work.as_mut().poll(&mut Context::from_waker(Waker::noop())) == Poll::Pending {
            async_runtime::spawn(work);
        }
    });
}

fn closed(app: &AppHandle, ok: bool) {
    let again = with(app, |w| w.open.take().and_then(|o| o.closing));
    if app.state::<App>().quitting.load(Ordering::Relaxed) {
        return;
    }
    if !ok {
        return complain(app);
    }
    let state = app.state::<App>();
    // Only an explicit request opens a new one.
    if again == Some(true) {
        show(app);
    } else if !state.engine.settings().close_to_tray {
        crate::quit(app);
    }
}

fn complain(app: &AppHandle) {
    notify::show(app, "Downdraft", Some(downdraft_ui::text::t("windowFailed")), false);
}

/// Tells the window something, or keeps it until there is one.
pub fn tell(app: &AppHandle, line: Line) {
    with(app, |w| {
        if let Some(o) = w.open.as_ref().filter(|o| o.ready && o.closing.is_none()) {
            let _ = o.lines.send(line);
        } else {
            // Only the latest clipboard contents are of interest.
            if matches!(line, Line::Clipboard(_)) {
                w.waiting.retain(|l| !matches!(l, Line::Clipboard(_)));
            }
            keep(&mut w.waiting, line);
        }
    });
}

/// Downloads that wait for an answer are asked about together.
fn keep(waiting: &mut Vec<Line>, line: Line) {
    let line = match line {
        Line::Offer(more) => {
            if let Some(Line::Offer(list)) = waiting.iter_mut().find(|l| matches!(l, Line::Offer(_))) {
                return list.extend(more);
            }
            Line::Offer(more)
        }
        other => other,
    };
    waiting.push(line);
}

/// Removes the downloads nobody has been asked about yet.
pub fn take_offers(app: &AppHandle) -> Vec<NewDownload> {
    with(app, |w| {
        let (offers, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut w.waiting).into_iter().partition(|l| matches!(l, Line::Offer(_)));
        w.waiting = rest;
        offers.into_iter().filter_map(|l| if let Line::Offer(list) = l { Some(list) } else { None }).flatten().collect()
    })
}

/// Tells the window something that it finds out by itself when it opens.
pub fn update(app: &AppHandle, line: Line) {
    with(app, |w| {
        if let Some(o) = &w.open {
            let _ = o.lines.send(line);
        }
    });
}

/// Closes the window and waits for its process, which uses the same file.
pub async fn close(app: &AppHandle) {
    let child = with(app, |w| {
        let o = w.open.as_mut()?;
        o.closing = Some(false);
        let _ = o.lines.send(Line::Close);
        Some(o.child.clone())
    });
    let Some(child) = child else { return };
    for _ in 0..40 {
        if !is_open(app) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    if let Ok(mut c) = child.try_lock() {
        let _ = c.kill();
    };
}
