//! Searches the sources the user has added, all at the same time.

use crate::{
    add,
    app::{App, Dialog, Then},
    art,
    protocol::Ask,
    text::{failure, size, t, tf},
    theme::{bold, regular},
    widgets::{self, button, icon_button, Look},
};
use downdraft_engine::{Failure, NewDownload, Release, Topic};
use eframe::egui::{self, pos2, vec2, Align, Key, Rect, Sense, Ui};

#[derive(Default)]
pub struct State {
    pub query: String,
    pub topic: Topic,
    pub focus: bool,
    /// Counts searches, so late answers of old ones are ignored.
    turn: u64,
    waiting: usize,
    asked: bool,
    found: Vec<(String, Release)>,
    problems: Vec<(String, String)>,
    order: usize,
    loading: Option<String>,
}

pub fn start(app: &mut App) {
    let query = app.search.query.trim().to_owned();
    if query.is_empty() {
        return;
    }
    let s = &mut app.search;
    s.turn += 1;
    s.found.clear();
    s.problems.clear();
    s.asked = true;
    let (turn, topic) = (s.turn, s.topic);
    let sources: Vec<(String, String)> =
        app.settings.indexers.iter().filter(|i| i.enabled).map(|i| (i.id.clone(), i.name.clone())).collect();
    app.search.waiting = sources.len();
    for (indexer, name) in sources {
        let ask = Ask::Search { indexer: indexer.clone(), query: query.clone(), topic };
        app.ask_or(ask, move |app, r: Result<Vec<Release>, Failure>| {
            let s = &mut app.search;
            if s.turn != turn {
                return;
            }
            s.waiting -= 1;
            match r {
                Ok(l) => s.found.extend(l.into_iter().map(|r| (indexer.clone(), r))),
                Err(e) => s.problems.push((name, failure(&e.code, &e.message))),
            }
            sort(s);
        });
    }
}

fn sort(s: &mut State) {
    match s.order {
        0 => s.found.sort_by_key(|(_, r)| std::cmp::Reverse(r.seeders.or(r.grabs).unwrap_or(0))),
        1 => s.found.sort_by_key(|(_, r)| std::cmp::Reverse(r.size)),
        2 => s.found.sort_by(|a, b| b.1.published.cmp(&a.1.published)),
        _ => s.found.sort_by_key(|(_, r)| r.title.to_lowercase()),
    }
}

/// Loads the torrent or NZB and opens the dialog to add it.
fn grab(app: &mut App, indexer: String, release: Release) {
    app.search.loading = Some(release.link.clone());
    app.ask_or(Ask::Grab { indexer, release }, |app, r: Result<NewDownload, Failure>| {
        app.search.loading = None;
        match r {
            Ok(d) => {
                let s = add::State::new(app, vec![d]);
                app.open(Dialog::Add(Box::new(s)));
            }
            Err(e) => app.problem(&e),
        }
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    if !app.settings.indexers.iter().any(|i| i.enabled) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2.0 - 90.0).max(20.0));
            ui.set_max_width(520.0);
            ui.label(egui::RichText::new(t("searchNoIndexers")).font(bold(24.0)));
            ui.label(egui::RichText::new(t("searchNoIndexersHint")).color(th.dim));
            ui.add_space(10.0);
            if button(ui, &th, "plus", t("addIndexer"), Look::Main).clicked() {
                app.open_settings("indexers");
            }
        });
        return;
    }
    ui.add_space(12.0);
    let mut go = false;
    egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 0)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let ready = !app.search.query.trim().is_empty();
            let width = ui.available_width() - 330.0;
            let s = &mut app.search;
            let edit = egui::TextEdit::singleline(&mut s.query)
                .hint_text(t("searchHint"))
                .margin(egui::Margin::symmetric(10, 6))
                .align(egui::Align2::LEFT_CENTER);
            let r = ui.add_sized([width.max(140.0), 34.0], edit).accessible_name(t("searchHint"));
            if std::mem::take(&mut s.focus) {
                r.request_focus();
            }
            go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let topics = [
                (Topic::All, "topic_all"),
                (Topic::Movies, "topic_movies"),
                (Topic::Tv, "topic_tv"),
                (Topic::Audio, "topic_audio"),
                (Topic::Books, "topic_books"),
                (Topic::Software, "topic_software"),
            ];
            ui.allocate_ui(vec2(140.0, 34.0), |ui| {
                widgets::select(ui, "topic", &mut s.topic, &topics.map(|x| (x.0, t(x.1).to_owned())))
            });
            go |= ui.add_enabled_ui(ready, |ui| button(ui, &th, "search", t("searchNow"), Look::Main)).inner.clicked();
            if icon_button(ui, &th, "settings", t("indexers")).clicked() {
                app.open_settings("indexers");
            }
        });
    });
    if go && !app.search.query.trim().is_empty() {
        app.with_consent(Then::Search);
    }
    let s = &mut app.search;
    egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 6 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(24.0);
            if s.waiting > 0 {
                widgets::wait(ui, &th, &tf("searching", &[&s.waiting.to_string()]));
            } else if !s.asked {
                widgets::hint(ui, &th, t("searchIdle"));
            }
            if !s.found.is_empty() {
                widgets::hint(ui, &th, &tf("nResults", &[&s.found.len().to_string()]));
            } else if s.asked && s.waiting == 0 && s.problems.is_empty() {
                widgets::hint(ui, &th, t("searchNone"));
            }
        });
        for (name, problem) in &s.problems {
            widgets::colored(ui, &format!("{name}: {problem}"), th.bad);
        }
    });
    if s.found.is_empty() {
        return;
    }
    let width = ui.available_width() - 40.0;
    let left = ui.max_rect().left() + 20.0;
    // Name, source, date, size, seeders, buttons.
    let at = [0.0, width - 420.0, width - 290.0, width - 196.0, width - 112.0, width - 44.0, width];
    let cell = |r: Rect, n: usize| Rect::from_min_max(pos2(left + at[n], r.top()), pos2(left + at[n + 1] - 12.0, r.bottom()));
    let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let mut resort = false;
    for (n, name, order) in [(0, t("name"), 3), (1, t("sourceOf"), 9), (2, t("age"), 2), (3, t("size"), 1), (4, t("seeders"), 0)]
    {
        let c = cell(h, n);
        let r = ui.interact(c, ui.unique_id().with(("head", n)), if order < 9 { Sense::click() } else { Sense::hover() });
        if order < 9 {
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, s.order == order, name));
            widgets::focus(ui, &th, &r, 4.0);
        }
        let ink = if s.order == order || order < 9 && r.hovered() { th.text } else { th.dim };
        widgets::paint_line(ui, c, if n < 2 { Align::Min } else { Align::Max }, name, bold(13.0), ink);
        if r.clicked() {
            (s.order, resort) = (order, true);
        }
    }
    if resort {
        sort(s);
    }
    ui.painter().hline(h.x_range().shrink(20.0), h.bottom(), ui.visuals().window_stroke);
    let (list, loading) = (std::mem::take(&mut s.found), s.loading.clone());
    let mut act = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().id_salt("found").auto_shrink([false, false]).show_rows(ui, 38.0, list.len(), |ui, range| {
        for n in range {
            let (indexer, x) = &list[n];
            let (full, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &x.title));
            widgets::focus(ui, &th, &r, 8.0);
            if r.hovered() {
                ui.painter().rect_filled(full.shrink2(vec2(10.0, 0.0)), 8.0, th.hover);
            }
            let name = cell(full, 0);
            art::put(
                ui,
                if x.usenet { "newspaper" } else { "magnet" },
                pos2(name.left() + 9.0, full.center().y),
                16.0,
                th.tint(if x.usenet { 45.0 } else { 155.0 }),
            );
            widgets::paint_line(ui, name.with_min_x(name.left() + 28.0), Align::Min, &x.title, regular(14.5), th.text);
            let source = if x.source.is_empty() {
                app.settings.indexers.iter().find(|i| i.id == *indexer).map_or("", |i| i.name.as_str())
            } else {
                &x.source
            };
            widgets::paint_line(ui, cell(full, 1), Align::Min, source, regular(13.5), th.dim);
            widgets::paint_line(ui, cell(full, 2), Align::Max, &x.published, regular(13.5), th.dim);
            widgets::paint_line(ui, cell(full, 3), Align::Max, &x.size.map(size).unwrap_or_default(), regular(13.5), th.text);
            let many = match (x.seeders, x.leechers, x.grabs) {
                (Some(a), Some(b), _) => format!("{a} / {b}"),
                (Some(a), ..) => a.to_string(),
                (.., Some(g)) => g.to_string(),
                _ => String::new(),
            };
            widgets::paint_line(
                ui,
                cell(full, 4),
                Align::Max,
                &many,
                regular(13.5),
                if x.seeders == Some(0) { th.bad } else { th.good },
            );
            let place = Rect::from_center_size(pos2(full.right() - 36.0, full.center().y), vec2(32.0, 32.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
                if loading.as_deref() == Some(&x.link) {
                    ui.add(egui::Spinner::new().size(18.0).color(th.accent));
                } else if icon_button(ui, &th, "download", t("start")).clicked() {
                    act = Some((n, true));
                }
            });
            if r.double_clicked() {
                act = Some((n, true));
            }
            r.on_hover_text(&x.title).context_menu(|ui| {
                if ui.button(t("start")).clicked() {
                    act = Some((n, true));
                    ui.close();
                }
                if !x.page.is_empty() && ui.button(t("openDetails")).clicked() {
                    act = Some((n, false));
                    ui.close();
                }
            });
        }
    });
    app.search.found = list;
    if let Some((n, load)) = act {
        let (indexer, x) = app.search.found[n].clone();
        if load {
            grab(app, indexer, x);
        } else {
            app.run(Ask::OpenUrl { url: x.page });
        }
    }
}
