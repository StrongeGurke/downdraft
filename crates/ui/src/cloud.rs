//! Everything a cloud account has stored: play it, load it, tidy it up.

use crate::{
    app::{App, Dialog, Tone},
    art,
    dialogs::{body, foot, modal},
    list::media_kind,
    protocol::Ask,
    text::{failure, last, percent, rate, size, t, tf},
    theme::{bold, regular},
    widgets::{self, button, icon_button, Look},
};
use downdraft_engine::{Failure, Feed, Id, Remote, RemoteFile};
use eframe::egui::{self, pos2, vec2, Align, Rect, Sense, Ui};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct State {
    /// Empty for all accounts together.
    account: String,
    /// Every entry with the account it is in.
    list: Option<Vec<(String, Remote)>>,
    problem: String,
    asked: Option<Instant>,
    open: String,
    files: Vec<RemoteFile>,
    kind: String,
    order: usize,
}

pub struct Feeds {
    account: String,
    list: Option<Vec<Feed>>,
    problem: String,
    new: Feed,
}

/// The accounts the view shows.
fn accounts(app: &App) -> Vec<String> {
    let all = app.settings.accounts.iter().map(|a| a.id.clone());
    match app.cloud.account.as_str() {
        "" => all.filter(|a| app.provider(a).is_some_and(|p| p.library)).collect(),
        one => vec![one.to_owned()],
    }
}

pub fn load(app: &mut App) {
    app.cloud.asked = Some(Instant::now());
    app.cloud.problem.clear();
    let shown = app.cloud.account.clone();
    for account in accounts(app) {
        let shown = shown.clone();
        app.ask_or(Ask::Library { account: account.clone() }, move |app, r: Result<Vec<Remote>, Failure>| {
            if app.cloud.account != shown {
                return;
            }
            match r {
                Ok(l) => {
                    let list = app.cloud.list.get_or_insert_default();
                    list.retain(|x| x.0 != account);
                    list.extend(l.into_iter().map(|r| (account.clone(), r)));
                }
                // One service that does not answer must not hide the others.
                Err(e) => {
                    let name = app.account_name(&account);
                    app.cloud.problem = format!("{name}: {}", failure(&e.code, &e.message));
                }
            }
        });
    }
}

/// Does something in the account and shows the result.
fn act(app: &mut App, ask: Ask) {
    app.ask(ask, |app, _: serde_json::Value| load(app));
}

pub fn show(app: &mut App, ui: &mut Ui, account: &str) {
    let th = app.th;
    if app.cloud.account != account || app.cloud.asked.is_none() {
        app.cloud = State { account: account.into(), ..State::default() };
        // All accounts together start with what is still going on.
        if account.is_empty() {
            app.cloud.kind = "running".into();
        }
    }
    if app.cloud.asked.is_none_or(|a| a.elapsed() > Duration::from_secs(20)) {
        load(app);
    }
    ui.ctx().request_repaint_after(Duration::from_secs(20));
    let manage = app.provider(account).is_some_and(|p| p.manage);
    ui.add_space(12.0);
    let (mut feeds, mut refresh) = (false, false);
    egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 0)).show(ui, |ui| {
        ui.horizontal(|ui| {
            if account.is_empty() {
                let options = [("running", t("cloudRunning")), ("", t("everything"))];
                ui.allocate_ui(vec2(240.0, 38.0), |ui| {
                    widgets::segments(ui, &th, &mut app.cloud.kind, &options.map(|o| (o.0.to_owned(), o.1.to_owned())))
                });
            } else if manage {
                let options = [
                    ("", t("everything")),
                    ("torrents", t("torrent")),
                    ("usenet", t("usenet")),
                    ("webdl", t("http")),
                    ("queued", t("queue")),
                ];
                ui.allocate_ui(vec2(440.0, 38.0), |ui| {
                    widgets::segments(ui, &th, &mut app.cloud.kind, &options.map(|o| (o.0.to_owned(), o.1.to_owned())))
                });
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                refresh = icon_button(ui, &th, "refresh-cw", t("refresh")).clicked();
                feeds = manage && button(ui, &th, "rss", t("feeds"), Look::Plain).clicked();
                ui.allocate_ui(vec2(150.0, 34.0), |ui| {
                    widgets::select(
                        ui,
                        "order",
                        &mut app.cloud.order,
                        &[(0, t("sortNew").into()), (1, t("name").into()), (2, t("size").into())],
                    )
                });
            });
        });
    });
    if refresh {
        load(app);
    }
    if feeds {
        let s = Feeds {
            account: account.into(),
            list: None,
            problem: String::new(),
            new: Feed { kind: "torrent".into(), minutes: 60, ..Feed::default() },
        };
        app.open(Dialog::Feeds(Box::new(s)));
        load_feeds(app, account.into());
    }
    ui.add_space(8.0);
    let words: Vec<String> = app.query.to_lowercase().split_whitespace().map(Into::into).collect();
    let Some(all) = app.cloud.list.clone() else {
        egui::Frame::new().inner_margin(20).show(ui, |ui| {
            if app.cloud.problem.is_empty() {
                widgets::wait(ui, &th, t("loading"));
            } else {
                widgets::colored(ui, &app.cloud.problem, th.bad);
            }
        });
        return;
    };
    let mut list: Vec<(String, Remote)> = all
        .into_iter()
        .filter(|(_, r)| match app.cloud.kind.as_str() {
            "" => true,
            "running" => !r.ready,
            kind => r.id.starts_with(&format!("{kind}/")),
        })
        .filter(|(_, r)| {
            words.iter().all(|w| r.name.to_lowercase().contains(w) || r.tags.iter().any(|x| x.to_lowercase().contains(w)))
        })
        .collect();
    match app.cloud.order {
        1 => list.sort_by_key(|r| r.1.name.to_lowercase()),
        2 => list.sort_by_key(|r| std::cmp::Reverse(r.1.size)),
        _ => {}
    }
    if !app.cloud.problem.is_empty() {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 0)).show(ui, |ui| {
            widgets::colored(ui, &app.cloud.problem, th.bad);
        });
    }
    egui::ScrollArea::vertical().id_salt("cloud").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if list.is_empty() {
            egui::Frame::new().inner_margin(20).show(ui, |ui| widgets::hint(ui, &th, t("cloudEmpty")));
        }
        for (of, r) in &list {
            let manage = app.provider(of).is_some_and(|p| p.manage);
            let name = account.is_empty().then(|| app.account_name(of));
            row(app, ui, of, name, r, manage);
        }
    });
}

fn row(app: &mut App, ui: &mut Ui, account: &str, named: Option<String>, r: &Remote, manage: bool) {
    let th = app.th;
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
    let rect = full.shrink2(vec2(10.0, 0.0));
    // Services number their entries alike.
    let key = format!("{account} {}", r.id);
    let open = app.cloud.open == key;
    let b = ui.interact(rect, egui::Id::unique(("remote", &key)), Sense::click());
    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.ready, &r.name));
    widgets::focus(ui, &th, &b, 10.0);
    if open || b.hovered() {
        ui.painter().rect_filled(rect, 10.0, th.hover);
    }
    let (symbol, hue) = match (r.failed, r.airlocked, r.ready) {
        (true, ..) => ("triangle-alert", 20.0),
        (_, true, _) => ("lock", 85.0),
        (.., true) => ("cloud", 230.0),
        _ => ("cloud-download", 155.0),
    };
    let tile = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(40.0, 40.0));
    ui.painter().rect_filled(tile, 9.0, th.tile(hue));
    art::put(ui, symbol, tile.center(), 19.0, th.tint(hue));
    let body = Rect::from_min_max(pos2(tile.right() + 14.0, rect.top()), pos2(rect.right() - 118.0, rect.bottom()));
    let line = |y: f32| Rect::from_min_size(pos2(body.left(), body.top() + y), vec2(body.width(), 20.0));
    widgets::paint_line(ui, line(10.0), Align::Min, &r.name, bold(14.5), th.text);
    let mut parts: Vec<String> = Vec::from_iter(named);
    parts.extend((r.size > 0).then(|| size(r.size)));
    if r.queued {
        parts.push(t("queued").into());
    } else if r.failed {
        parts.push(if r.state.is_empty() { t("failed").into() } else { r.state.clone() });
    } else if !r.ready {
        parts.push(percent(r.progress, 1));
        parts.extend((r.speed > 0).then(|| rate(r.speed)));
    }
    parts.extend(r.airlocked.then(|| "AirLock".to_owned()));
    parts.extend(r.tags.iter().cloned());
    widgets::paint_line(ui, line(30.0), Align::Min, &parts.join("  ·  "), regular(13.0), th.dim);
    if !r.ready && !r.failed && !r.queued {
        let bar = Rect::from_min_size(pos2(body.left(), body.bottom() - 7.0), vec2(body.width(), 4.0));
        ui.painter().rect_filled(bar, 2.0, th.track);
        ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * r.progress as f32), 2.0, th.accent);
    }
    let place = Rect::from_min_max(pos2(body.right() + 4.0, rect.top()), rect.max - vec2(8.0, 0.0));
    let mut tools = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::right_to_left(Align::Center)));
    tools.spacing_mut().item_spacing.x = 0.0;
    if icon_button(&mut tools, &th, "trash-2", t("cloudDelete")).clicked() {
        app.open(Dialog::CloudDelete { account: account.into(), id: r.id.clone(), name: r.name.clone() });
    }
    if r.queued {
        if icon_button(&mut tools, &th, "play", t("startNow")).clicked() {
            act(app, Ask::ControlLibrary { account: account.into(), id: r.id.clone(), operation: "start".into() });
        }
    } else if r.ready {
        if icon_button(&mut tools, &th, "download", t("loadHere")).clicked() {
            fetch(app, account, r, None);
        }
        let media: Vec<&RemoteFile> = r.files.iter().filter(|f| !media_kind(&f.path).is_empty()).collect();
        if media.len() == 1 && icon_button(&mut tools, &th, "play", t("play")).clicked() {
            play(app, account, media[0]);
        }
    }
    if b.clicked() && r.ready {
        app.cloud.files = r.files.clone();
        app.cloud.open = if open { String::new() } else { key.clone() };
        if !open && r.files.is_empty() {
            // Some services only list the files of a single entry.
            let id = r.id.clone();
            app.ask(Ask::RemoteFiles { account: account.into(), id: id.clone() }, move |app, files| {
                if app.cloud.open == key {
                    app.cloud.files = files;
                }
            });
        }
    }
    if open {
        egui::Frame::new()
            .inner_margin(egui::Margin { left: 74, right: 18, top: 6, bottom: 14 })
            .show(ui, |ui| inside(app, ui, account, r, manage));
    }
}

fn fetch(app: &mut App, account: &str, r: &Remote, files: Option<Vec<usize>>) {
    let name = r.name.clone();
    app.ask(Ask::FetchFromLibrary { account: account.into(), id: r.id.clone(), files }, move |app, _: Vec<Id>| {
        app.notify(tf("tAdded", &[&name]), Tone::Good, None);
    });
}

fn play(app: &mut App, account: &str, f: &RemoteFile) {
    app.run(Ask::PlayCloud { account: account.into(), reference: f.reference.clone(), name: last(&f.path).into() });
}

fn inside(app: &mut App, ui: &mut Ui, account: &str, r: &Remote, manage: bool) {
    let th = app.th;
    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
    let (a, id) = (account.to_owned(), r.id.clone());
    if manage {
        ui.horizontal_wrapped(|ui| {
            if button(ui, &th, "tag", t("rename"), Look::Plain).clicked() {
                app.open(Dialog::Rename { account: a.clone(), id: id.clone(), name: r.name.clone(), tags: r.tags.join(", ") });
            }
            if button(ui, &th, "lock", t(if r.airlocked { "airlockOff" } else { "airlockOn" }), Look::Plain).clicked() {
                act(
                    app,
                    Ask::EditLibrary {
                        account: a.clone(),
                        id: id.clone(),
                        name: None,
                        tags: None,
                        airlocked: Some(!r.airlocked),
                    },
                );
            }
            if button(ui, &th, "archive", t("zipLink"), Look::Plain).clicked() {
                app.ask(Ask::RemoteLink { account: a.clone(), reference: format!("{id}/zip") }, App::copy);
            }
            if id.starts_with("torrents/") {
                if button(ui, &th, "magnet", t("copyMagnet"), Look::Plain).clicked() {
                    app.ask(Ask::RemoteMagnet { account: a.clone(), id: id.clone() }, App::copy);
                }
                if button(ui, &th, "refresh-cw", t("reannounce"), Look::Plain).clicked() {
                    act(app, Ask::ControlLibrary { account: a.clone(), id: id.clone(), operation: "reannounce".into() });
                }
            }
        });
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    for (n, f) in app.cloud.files.clone().iter().enumerate().take(500) {
        let mut what = 0;
        widgets::row(
            ui,
            |ui| {
                let w = ui.available_width();
                widgets::line(ui, if f.path.is_empty() { &r.name } else { &f.path }, regular(14.0), th.text, w)
                    .on_hover_text(&f.path);
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if icon_button(ui, &th, "download", t("loadHere")).clicked() {
                    what = 1;
                }
                if icon_button(ui, &th, "copy", t("copyLink")).clicked() {
                    what = 2;
                }
                if !media_kind(&f.path).is_empty() && icon_button(ui, &th, "play", t("play")).clicked() {
                    what = 3;
                }
                ui.add_space(8.0);
                widgets::hint(ui, &th, &if f.size > 0 { size(f.size) } else { String::new() });
            },
        );
        match what {
            1 => fetch(app, account, r, Some(vec![n])),
            2 => app.ask(Ask::RemoteLink { account: a.clone(), reference: f.reference.clone() }, App::copy),
            3 => play(app, account, f),
            _ => {}
        }
    }
}

// ---- feeds the service watches by itself --------------------------------------------

fn load_feeds(app: &mut App, account: String) {
    app.ask_or(Ask::Feeds { account }, |app, r: Result<Vec<Feed>, Failure>| {
        if let Some(Dialog::Feeds(s)) = &mut app.dialog {
            match r {
                Ok(l) => s.list = Some(l),
                Err(e) => s.problem = failure(&e.code, &e.message),
            }
        }
    });
}

pub fn feeds(app: &mut App, ctx: &egui::Context, s: &mut Feeds) {
    let th = app.th;
    let (mut control, mut add) = (None, false);
    let end = modal(app, ctx, t("feeds"), 600.0, |ui| {
        body(ui, |ui| {
            widgets::hint(ui, &th, t("feedsHint"));
            if !s.problem.is_empty() {
                widgets::colored(ui, &s.problem, th.bad);
            }
            for f in s.list.iter().flatten() {
                widgets::row(
                    ui,
                    |ui| {
                        let w = ui.available_width();
                        widgets::line(ui, &f.name, bold(14.5), th.text, w).on_hover_text(&f.url);
                    },
                    |ui| {
                        for (symbol, tip, operation) in [
                            ("trash-2", t("remove"), "delete"),
                            if f.paused { ("play", t("resume"), "resume") } else { ("pause", t("pause"), "pause") },
                            ("refresh-cw", t("refresh"), "update"),
                        ] {
                            if icon_button(ui, &th, symbol, tip).clicked() {
                                control = Some((f.id.clone(), operation));
                            }
                        }
                        widgets::hint(
                            ui,
                            &th,
                            &if f.paused { t("paused").into() } else { tf("everyMinutes", &[&f.minutes.to_string()]) },
                        );
                    },
                );
            }
            widgets::card(ui, &th, |ui| {
                widgets::field(ui, &th, t("address"), |ui| widgets::input(ui, &mut s.new.url, "https://"));
                widgets::halves(
                    ui,
                    |ui| {
                        widgets::field(ui, &th, t("name"), |ui| widgets::input(ui, &mut s.new.name, ""));
                    },
                    |ui| {
                        let options = [("torrent", t("torrent")), ("usenet", t("usenet")), ("webdl", t("http"))]
                            .map(|o| (o.0.to_owned(), o.1.to_owned()));
                        widgets::field(ui, &th, t("contents"), |ui| widgets::select(ui, "feed-kind", &mut s.new.kind, &options));
                    },
                );
            });
        });
        foot(ui, |ui| {
            add = ui
                .add_enabled_ui(!s.new.url.trim().is_empty(), |ui| button(ui, &th, "plus", t("addFeed"), Look::Main))
                .inner
                .clicked()
        });
    });
    let account = s.account.clone();
    if let Some((id, operation)) = control {
        app.ask(
            Ask::ControlFeed { account: account.clone(), id, operation: operation.into() },
            move |app, _: serde_json::Value| load_feeds(app, account),
        );
    } else if add {
        let mut feed = s.new.clone();
        if feed.name.trim().is_empty() {
            feed.name = feed.url.split('/').nth(2).unwrap_or("Feed").into();
        }
        (s.new.url, s.new.name) = (String::new(), String::new());
        app.ask(Ask::AddFeed { account: account.clone(), feed }, move |app, _: serde_json::Value| load_feeds(app, account));
    }
    if end {
        app.close();
    }
}
