//! The frame around everything: title bar, sidebar, dashboard and details.

use crate::{
    app::{App, Dialog, View},
    art, cloud, list,
    protocol::Ask,
    search, settings, stats,
    text::{date, duration, failure, last, parts, percent, rate, size, t, tf},
    theme::{bold, regular},
    widgets::{self, icon_button, Look},
};
use downdraft_engine::{Id, Item, Kind, Queue, Route, ScanState, Stage, Status};
use eframe::egui::{
    self, pos2, vec2, Align, CursorIcon, Frame, Key, Margin, Rect, ResizeDirection, Sense, Stroke, Ui, ViewportCommand,
};

pub const TITLE: f32 = 52.0;
const SIDE: f32 = 224.0;
const BOOST_MINUTES: u32 = 30;

pub fn show(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, th.bg);
    let (title, rest) = full.split_top_bottom_at_y(full.top() + TITLE);
    title_bar(app, ui, title);
    let (side, main) = rest.split_left_right_at_x(rest.left() + SIDE);
    sidebar(app, &mut child(ui, side));
    let corner = egui::CornerRadius { nw: 14, ..Default::default() };
    ui.painter().rect(main.expand2(vec2(0.0, 0.0)), corner, th.panel, Stroke::new(1.0, th.line), egui::StrokeKind::Inside);
    let chosen = app.selection.last().and_then(|id| app.items.get(id)).cloned().filter(|_| app.details);
    let main = match &chosen {
        Some(i) => {
            let (left, right) = main.split_left_right_at_x(main.right() - 312.0);
            ui.painter().vline(right.left(), right.y_range(), Stroke::new(1.0, th.line));
            details(app, &mut child(ui, right.shrink2(vec2(1.0, 1.0))), i);
            left
        }
        None => main,
    };
    let mut ui = child(ui, main.shrink(1.0));
    ui.spacing_mut().item_spacing.y = 0.0;
    header(app, &mut ui);
    match app.view.clone() {
        View::Cloud(account) => cloud::show(app, &mut ui, &account),
        View::Search => search::show(app, &mut ui),
        _ => list::show(app, &mut ui),
    }
}

fn child(ui: &mut Ui, rect: Rect) -> Ui {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(Align::Min)));
    c.set_clip_rect(rect.intersect(ui.clip_rect()));
    c
}

/// The window has no frame of its own, so its edges are handled here.
pub fn edges(ctx: &egui::Context) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let (Some(p), false) = (ctx.pointer_hover_pos(), maximized) else { return };
    let r = ctx.content_rect();
    let (w, e, n, s) = (p.x < r.left() + 5.0, p.x > r.right() - 5.0, p.y < r.top() + 5.0, p.y > r.bottom() - 5.0);
    let (direction, cursor) = match (w, e, n, s) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (_, true, true, _) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (true, _, _, true) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (ResizeDirection::West, CursorIcon::ResizeWest),
        (_, true, ..) => (ResizeDirection::East, CursorIcon::ResizeEast),
        (_, _, true, _) => (ResizeDirection::North, CursorIcon::ResizeNorth),
        (_, _, _, true) => (ResizeDirection::South, CursorIcon::ResizeSouth),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

fn title_bar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let th = app.th;
    let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    let drag = ui.interact(rect, egui::Id::unique("title"), Sense::click_and_drag());
    if drag.double_clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    widgets::paint_line(ui, rect.with_min_x(rect.left() + 20.0), Align::Min, "Downdraft", bold(18.0), th.text);
    for (n, (symbol, tip, command)) in [
        ("x", t("close"), ViewportCommand::Close),
        ("square", t("maximize"), ViewportCommand::Maximized(!maximized)),
        ("minus", t("minimize"), ViewportCommand::Minimized(true)),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_min_size(pos2(rect.right() - 46.0 * (n as f32 + 1.0), rect.top()), vec2(46.0, TITLE));
        let b = ui.interact(r, egui::Id::unique(("window", n)), Sense::click());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
        let close = n == 0;
        if b.hovered() {
            ui.painter().rect_filled(r, 0.0, if close { egui::Color32::from_rgb(196, 43, 28) } else { th.hover });
        }
        let ink = if b.hovered() && close {
            egui::Color32::WHITE
        } else if b.hovered() {
            th.text
        } else {
            th.dim
        };
        art::put(ui, symbol, r.center(), 16.0, ink);
        if b.clicked() {
            ui.ctx().send_viewport_cmd(command);
        }
    }
}

// ---- sidebar ------------------------------------------------------------------

fn sidebar(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let height = ui.available_height();
    let mut below = 112.0;
    if app.update.version.is_some() && (app.update.ready || app.update.portable) {
        below += 62.0;
    }
    ui.spacing_mut().item_spacing.y = 1.0;
    egui::ScrollArea::vertical().id_salt("side").max_height(height - below - 8.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(6.0);
        nav(app, ui, View::Search, "search", t("searchPage"));
        ui.add_space(8.0);
        for id in ["all", "active", "unfinished", "completed", "failed"] {
            nav(app, ui, View::Status(id), id, t(id));
        }
        let add = head(app, ui, t("queues"), Some(t("newQueue")));
        if add {
            app.open(Dialog::Queue {
                queue: Box::new(Queue { id: String::new(), name: String::new(), ..Queue::default() }),
                new: true,
            });
        }
        for q in app.queues.clone() {
            let name = app.queue_name(&q.id);
            queue(app, ui, &q, &name);
        }
        let clouds: Vec<String> =
            app.settings.accounts.iter().map(|a| a.id.clone()).filter(|a| app.provider(a).is_some_and(|p| p.library)).collect();
        if !clouds.is_empty() {
            head(app, ui, t("clouds"), None);
            // One place for what is running anywhere.
            if clouds.len() > 1 {
                nav(app, ui, View::Cloud(String::new()), "cloud", t("allAccounts"));
            }
            for a in clouds {
                let name = app.account_name(&a);
                nav(app, ui, View::Cloud(a), "cloud", &name);
            }
        }
        // Only types that occur, otherwise the list would be long and empty.
        let mut types: Vec<String> = app.settings.categories.iter().map(|c| c.id.clone()).chain(["other".into()]).collect();
        types.retain(|id| app.items.values().any(|i| i.category == *id) || app.view == View::Category(id.clone()));
        if !types.is_empty() {
            head(app, ui, t("types"), None);
            for id in types {
                let name = app.type_name(&id);
                nav(app, ui, View::Category(id.clone()), &id, &name);
            }
        }
        ui.add_space(10.0);
    });
    let bottom = ui.max_rect().bottom();
    let mut ui = child(ui, Rect::from_min_max(pos2(ui.max_rect().left(), bottom - below), ui.max_rect().max));
    if let Some(v) = app.update.version.clone().filter(|_| app.update.ready || app.update.portable) {
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tf("updateReady", &[&v])));
        widgets::focus(&ui, &th, &b, 10.0);
        let r = r.shrink2(vec2(10.0, 0.0));
        ui.painter().rect_filled(r, 10.0, th.accent);
        art::put(&ui, "rotate-cw", pos2(r.left() + 20.0, r.center().y), 18.0, th.on_accent);
        let line = |y: f32| Rect::from_min_size(pos2(r.left() + 40.0, r.top() + y), vec2(r.width() - 48.0, 18.0));
        widgets::paint_line(&ui, line(9.0), Align::Min, &tf("updateReady", &[&v]), bold(13.5), th.on_accent);
        widgets::paint_line(
            &ui,
            line(27.0),
            Align::Min,
            t(if app.update.ready { "updateRestart" } else { "updatePortable" }),
            regular(13.0),
            th.on_accent,
        );
        if b.clicked() {
            if app.update.ready {
                app.run(Ask::InstallUpdate);
            } else {
                app.open_settings("about");
            }
        }
        ui.add_space(8.0);
    }
    let left = app.boost.and_then(|end| end.checked_duration_since(std::time::Instant::now())).map(|d| d.as_secs());
    // Only worth offering while something holds the speed back.
    if left.is_some() || app.focused || app.settings.limit_enabled {
        let (name, ink) = match left {
            Some(_) => (t("boostOn"), th.accent),
            None => (t("boost"), th.dim),
        };
        let count = left.map_or(String::new(), |s| format!("{} min", s.div_ceil(60)));
        if entry(app, &mut ui, "gauge", ink, name, &count, left.is_some()).on_hover_text(t("boostHint")).clicked() {
            let minutes = if left.is_some() { 0 } else { BOOST_MINUTES };
            app.boost =
                (minutes > 0).then(|| std::time::Instant::now() + std::time::Duration::from_secs(u64::from(minutes) * 60));
            app.run(Ask::Boost { minutes });
        }
        if left.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(20));
        }
    }
    let (name, ink) = if app.focused { (t("focusOn"), th.accent) } else { (t("focusMode"), th.dim) };
    if entry(app, &mut ui, "timer", ink, name, "", app.focused).on_hover_text(t("focusHint")).clicked() {
        let on = !app.focused;
        app.run(Ask::SetFocus { on });
    }
    let open = matches!(app.dialog, Some(Dialog::History(_)));
    if entry(app, &mut ui, "chart-column", th.dim, t("historyPage"), "", open).clicked() {
        app.open(Dialog::History(Box::default()));
    }
    let open = matches!(app.dialog, Some(Dialog::Settings(_)));
    if entry(app, &mut ui, "settings", th.dim, t("settings"), "", open).clicked() {
        app.open(Dialog::Settings(settings::State::default()));
    }
}

fn head(app: &App, ui: &mut Ui, text: &str, plus: Option<&str>) -> bool {
    ui.add_space(14.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    widgets::paint_line(ui, r.with_min_x(r.left() + 20.0), Align::Min, text, regular(13.5), app.th.dim);
    let Some(tip) = plus else { return false };
    let at = Rect::from_center_size(pos2(r.right() - 26.0, r.center().y), vec2(32.0, 32.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| icon_button(ui, &app.th, "plus", tip)).inner.clicked()
}

fn entry(app: &App, ui: &mut Ui, symbol: &str, tint: egui::Color32, text: &str, count: &str, on: bool) -> egui::Response {
    let th = &app.th;
    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    b.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, text));
    let r = r.shrink2(vec2(10.0, 0.0));
    if b.has_focus() {
        ui.painter().rect_stroke(r, 8.0, egui::Stroke::new(2.0, th.accent), egui::StrokeKind::Inside);
    }
    if on || b.hovered() {
        ui.painter().rect_filled(r, 8.0, if on { th.soft } else { th.hover });
    }
    art::put(ui, symbol, pos2(r.left() + 19.0, r.center().y), 18.0, tint);
    let ink = if on || b.hovered() { th.text } else { th.dim };
    let used = widgets::paint_line(ui, r.with_max_x(r.right() - 10.0), Align::Max, count, regular(13.0), th.dim);
    let place = Rect::from_min_max(pos2(r.left() + 38.0, r.top()), pos2(r.right() - used - 18.0, r.bottom()));
    widgets::paint_line(ui, place, Align::Min, text, if on { bold(14.5) } else { regular(14.5) }, ink);
    b
}

fn nav(app: &mut App, ui: &mut Ui, v: View, symbol: &str, text: &str) -> egui::Response {
    let n = app.items.values().filter(|i| app.fits(i, &v)).count();
    let count = if n == 0 { String::new() } else { n.to_string() };
    let tint = app.th.tint(art::hue(symbol));
    let r = entry(app, ui, symbol, tint, text, &count, app.view == v);
    if r.clicked() {
        app.view = v;
        app.selection.clear();
    }
    r
}

fn queue(app: &mut App, ui: &mut Ui, q: &Queue, name: &str) {
    let r = nav(app, ui, View::Queue(q.id.clone()), "queue", name);
    let near = ui.rect_contains_pointer(r.rect);
    if !near && q.running {
        return;
    }
    // Buttons cover the number while the pointer is there.
    let th = app.th;
    let place =
        Rect::from_min_max(pos2(r.rect.right() - 78.0, r.rect.top() + 1.0), pos2(r.rect.right() - 12.0, r.rect.bottom() - 1.0));
    if near {
        ui.painter().rect_filled(place, 8.0, th.raised);
    }
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::right_to_left(Align::Center)));
    ui.spacing_mut().item_spacing.x = 0.0;
    let (symbol, tip) = if q.running { ("pause", t("stopQueue")) } else { ("play", t("startQueue")) };
    if icon_button(&mut ui, &th, symbol, tip).clicked() {
        app.run(Ask::SetQueueRunning { id: q.id.clone(), running: !q.running });
    }
    if near && icon_button(&mut ui, &th, "pencil", t("editQueue")).clicked() {
        app.open(Dialog::Queue { queue: Box::new(q.clone()), new: false });
    }
}

// ---- dashboard ------------------------------------------------------------------

fn header(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let title = match &app.view {
        View::Status(s) => t(s).to_owned(),
        View::Category(c) => app.type_name(c),
        View::Queue(q) => app.queue_name(q),
        View::Cloud(a) if a.is_empty() => t("allAccounts").into(),
        View::Cloud(a) => app.account_name(a),
        View::Search => t("searchPage").into(),
    };
    let done: Vec<Id> = app.items.values().filter(|i| i.status == Status::Completed && !i.seeding).map(|i| i.id).collect();
    Frame::new().inner_margin(Margin { left: 20, right: 20, top: 14, bottom: 10 }).show(ui, |ui| {
        let wide = ui.available_width() > 560.0;
        let mut act = 0;
        let (query, focus) = (&mut app.query, std::mem::take(&mut app.focus_search));
        let filter = app.view != View::Search;
        widgets::row(
            ui,
            |ui| {
                let width = ui.available_width();
                widgets::line(ui, &title, bold(22.0), th.text, width);
            },
            |ui| {
                if widgets::button(ui, &th, "plus", if wide { t("add") } else { "" }, Look::Main)
                    .on_hover_text(t("add"))
                    .clicked()
                {
                    act = 1;
                }
                if !done.is_empty() && icon_button(ui, &th, "check", t("clearDone")).clicked() {
                    act = 2;
                }
                if filter {
                    ui.allocate_ui(vec2(if wide { 250.0 } else { 150.0 }, 34.0), |ui| {
                        let edit = egui::TextEdit::singleline(query).id_salt("filter").hint_text(t("search"));
                        let r = ui
                            .add_sized(
                                [ui.available_width(), 34.0],
                                edit.margin(Margin { left: 34, right: 10, top: 6, bottom: 6 }).align(egui::Align2::LEFT_CENTER),
                            )
                            .accessible_name(t("search"));
                        art::put(ui, "search", pos2(r.rect.left() + 18.0, r.rect.center().y), 16.0, th.dim);
                        if focus {
                            r.request_focus();
                        }
                    });
                }
            },
        );
        match act {
            1 => app.open_add(Vec::new()),
            2 => app.run(Ask::Remove { ids: done, files: false }),
            _ => {}
        }
    });
    let (board, _) = ui.allocate_exact_size(vec2(ui.available_width(), 112.0), Sense::hover());
    ui.painter().hline(board.x_range(), board.bottom(), Stroke::new(1.0, th.line));
    let inner = board.shrink2(vec2(20.0, 0.0));
    let n = app.now.clone();
    let (value, unit) = parts(n.speed);
    let p = ui.painter();
    p.text(pos2(inner.left(), inner.top() + 14.0), egui::Align2::LEFT_CENTER, t("network"), regular(13.5), th.dim);
    let number = p.text(pos2(inner.left(), inner.top() + 67.0), egui::Align2::LEFT_BOTTOM, value, bold(36.0), th.text);
    // Both stand on one line.
    p.text(pos2(number.right() + 7.0, inner.top() + 61.5), egui::Align2::LEFT_BOTTOM, format!("{unit}/s"), regular(17.0), th.dim);
    let mut routes: Vec<Route> = app.active().map(|i| app.settings.route_for(i)).filter(|r| *r != Route::Direct).collect();
    routes.sort_by_key(|r| r.as_str());
    routes.dedup();
    let mut x = inner.left();
    for r in routes {
        let g = ui.fonts_mut(|f| f.layout_no_wrap(route(r).into(), regular(12.5), th.dim));
        let c = Rect::from_min_size(pos2(x, inner.top() + 74.0), vec2(g.size().x + 18.0, 22.0));
        ui.painter().rect_filled(c, 11.0, th.track);
        ui.painter().galley(pos2(c.left() + 9.0, c.center().y - g.size().y / 2.0), g, th.dim);
        x = c.right() + 6.0;
    }
    let mut left = inner.left() + 176.0;
    if inner.width() > 520.0 {
        let facts = [
            (t("peak"), rate(n.peak), false),
            (t("diskSpeed"), rate(n.disk), true),
            (t("remaining"), n.left.map_or("–".into(), duration), false),
            (t("uploadSpeed"), rate(n.up), false),
        ];
        for (k, (label, value, mark)) in facts.iter().enumerate() {
            let line = Rect::from_min_size(pos2(left, inner.top() + 8.0 + 23.0 * k as f32), vec2(176.0, 22.0));
            let mut from = line.left();
            if *mark {
                ui.painter().rect_filled(
                    Rect::from_center_size(pos2(from + 5.0, line.center().y + 1.0), vec2(10.0, 3.0)),
                    1.5,
                    th.gold,
                );
                from += 16.0;
            }
            widgets::paint_line(ui, line.with_min_x(from), Align::Min, label, regular(14.0), th.dim);
            widgets::paint_line(ui, line, Align::Max, value, regular(14.0), th.text);
        }
        left += 204.0;
    }
    let graph = Rect::from_min_max(pos2(left, board.top() + 10.0), pos2(inner.right(), board.bottom()));
    if graph.width() > 60.0 {
        widgets::graph(ui, graph, &n.history, crate::app::HISTORY, &n.disk_history, th.accent, th.gold);
    }
}

pub fn route(r: Route) -> &'static str {
    match r {
        Route::Direct => t("route_direct"),
        Route::Vpn => t("route_vpn"),
        Route::Proxy => t("route_proxy"),
        Route::Tor => t("route_tor"),
    }
}

pub fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Http => t("http"),
        Kind::Hls => t("hls"),
        Kind::Torrent => t("torrent"),
        Kind::Usenet => t("usenet"),
        Kind::Video => t("video"),
        Kind::Remote => t("remote"),
    }
}

// ---- details --------------------------------------------------------------------

fn details(app: &mut App, ui: &mut Ui, i: &Item) {
    let th = app.th;
    egui::ScrollArea::vertical().id_salt("details").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let mut close = false;
            ui.horizontal_top(|ui| {
                let (tile, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                app.art.tile(ui, &th, tile, i);
                let width = ui.available_width() - 40.0;
                ui.allocate_ui(vec2(width, 34.0), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&i.file_name).font(bold(15.5))).wrap())
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                    close = icon_button(ui, &th, "x", t("close")).clicked()
                });
            });
            if close {
                app.details = false;
            }
            let live = app.live.get(&i.id).cloned().unwrap_or_default();
            if i.status == Status::Active && live.history.iter().any(|&v| v > 0.0) {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
                widgets::graph(ui, r, &live.history, crate::app::HISTORY, &[], th.accent, th.gold);
            }
            if i.status != Status::Completed {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
                list::bar(ui, app, i, r);
            }
            if let Some(e) = &i.error {
                widgets::card(ui, &th, |ui| {
                    widgets::colored(ui, &failure(&e.code, &e.message), th.bad);
                    if let Some(r) = app.remedy(i.id) {
                        if widgets::button(ui, &th, "", App::remedy_label(&r), Look::Plain).clicked() {
                            app.fix(r);
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if list::playable(i)
                    && widgets::button(ui, &th, "play", t("watch"), Look::Plain).on_hover_text(t("watchHint")).clicked()
                {
                    app.run(Ask::Play { id: i.id, file: None });
                }
                if widgets::button(ui, &th, "chart-column", t("stats"), Look::Plain).clicked() {
                    app.open(Dialog::Stats(Box::new(stats::State::new(i.id))));
                }
            });
            ui.spacing_mut().item_spacing.y = 5.0;
            widgets::facts(ui, &th, &facts(app, i, &live));
            if let Some(r) = &i.report {
                if widgets::link(ui, &th, t("vtOpen")).clicked() {
                    app.run(Ask::OpenUrl { url: format!("https://www.virustotal.com/gui/file/{}", r.hash) });
                }
            }
            files(app, ui, i);
            if i.status != Status::Completed && i.kind != Kind::Remote {
                ui.separator();
                let limit = widgets::field(ui, &th, t("speedLimitItem"), |ui| {
                    widgets::number(ui, ("limit", i.id), i.speed_limit / 1024, 0..=10_000_000)
                });
                let default = u64::from(app.settings.connections);
                let many = widgets::field(ui, &th, t("connections"), |ui| {
                    widgets::number(ui, ("many", i.id), i.connections.map_or(default, u64::from), 1..=32)
                });
                if limit.is_some() || many.is_some() {
                    let connections = many.map(|n| n as u32).or(i.connections);
                    app.run(Ask::Configure { id: i.id, limit: limit.map_or(i.speed_limit, |l| l * 1024), connections });
                }
            }
        });
    });
}

fn facts(app: &App, i: &Item, live: &crate::app::Live) -> Vec<(&'static str, String)> {
    let route_now = app.settings.route_for(i);
    let state = match i.status {
        Status::Active if i.stage == Stage::Transfer => rate(live.speed),
        Status::Active => list::stage(i.stage).into(),
        Status::Completed => t("completed").into(),
        Status::Failed => t("failed").into(),
        Status::Paused => t("paused").into(),
        Status::Queued => t("queued").into(),
    };
    let on = i.status == Status::Active;
    let some = |yes: bool, v: String| if yes { v } else { String::new() };
    vec![
        (t("status"), state),
        (t("progress"), i.total.filter(|&n| n > 0).map_or(size(i.downloaded), |n| percent(i.downloaded as f64 / n as f64, 1))),
        (t("size"), i.total.map_or(t("unknownSize").into(), size)),
        (t("connections"), some(on, live.connections.to_string())),
        (t("uploaded"), some(i.uploaded > 0, size(i.uploaded))),
        (t("author"), i.info.author.clone()),
        (t("duration"), i.info.duration.map(|d| duration(d as f64)).unwrap_or_default()),
        (t("route"), some(route_now != Route::Direct, route(route_now).into())),
        (t("cloud"), i.account.as_deref().map(|a| app.account_name(a)).unwrap_or_default()),
        (t("scan"), i.scan.map(scanned).unwrap_or_default()),
        (
            "VirusTotal",
            i.report
                .as_ref()
                .map(|r| {
                    if r.flagged == 0 {
                        tf("vtClean", &[&r.total.to_string()])
                    } else {
                        tf("vtSome", &[&r.flagged.to_string(), &r.total.to_string()])
                    }
                })
                .unwrap_or_default(),
        ),
        (t("queue"), app.queue_name(&i.queue)),
        (t("source"), if i.info.site.is_empty() { kind(i.kind).into() } else { i.info.site.clone() }),
        (t("folder"), i.dir.to_string_lossy().into_owned()),
        (t("added"), date(i.added_at)),
        (t("finishedAt"), i.completed_at.map(date).unwrap_or_default()),
    ]
}

fn scanned(s: ScanState) -> String {
    t(match s {
        ScanState::Clean => "scan_clean",
        ScanState::Threat => "scan_threat",
        ScanState::Unknown => "scan_unknown",
    })
    .into()
}

fn files(app: &mut App, ui: &mut Ui, i: &Item) {
    let th = app.th;
    let list: Vec<_> = i.files.iter().enumerate().filter(|(_, f)| f.selected).collect();
    if list.len() < 2 {
        return;
    }
    egui::CollapsingHeader::new(tf("nFiles", &[&list.len().to_string()])).id_salt(("files", i.id)).show(ui, |ui| {
        let can = list::playable(i);
        for (n, f) in list.iter().take(200) {
            let share =
                if i.status == Status::Completed { size(f.size) } else { percent(f.done as f64 / f.size.max(1) as f64, 0) };
            let play = can && !list::media_kind(&f.path).is_empty();
            widgets::row(
                ui,
                |ui| {
                    let w = ui.available_width();
                    widgets::line(ui, last(&f.path), regular(14.0), th.text, w).on_hover_text(&f.path);
                },
                |ui| {
                    widgets::hint(ui, &th, &share);
                    if play && icon_button(ui, &th, "play", t("playFile")).clicked() {
                        app.run(Ask::Play { id: i.id, file: Some(*n) });
                    }
                },
            );
        }
    });
}

/// Shortcuts, pasted links and dropped files.
pub fn input(app: &mut App, ctx: &egui::Context) {
    let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
    if !dropped.is_empty() {
        let list = App::read_files(&dropped);
        if !list.is_empty() {
            let s = crate::add::State::new(app, list);
            app.open(Dialog::Add(Box::new(s)));
        }
    }
    if app.dialog.is_some() || app.asking.is_some() || !app.ready {
        return;
    }
    let (find, new) = ctx.input(|i| (i.modifiers.command && i.key_pressed(Key::F), i.modifiers.command && i.key_pressed(Key::N)));
    if find {
        app.focus_search = true;
        app.search.focus = true;
    }
    if new {
        app.open_add(Vec::new());
    }
    if !ctx.egui_wants_keyboard_input() {
        let pasted =
            ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }));
        if let Some(text) = pasted {
            app.ask(Ask::Expand { text }, |app, urls: Vec<String>| {
                if !urls.is_empty() {
                    app.open_add(urls);
                }
            });
        }
    }
}
