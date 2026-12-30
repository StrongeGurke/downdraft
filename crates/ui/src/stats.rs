//! Everything there is to know about one download, for those who like numbers.

use crate::{
    app::App,
    dialogs::{body_with, modal},
    protocol::Ask,
    shell,
    text::{date, duration, percent, rate, size, t, tf},
    theme::{bold, regular},
    widgets,
};
use downdraft_engine::{Detail, Failure, Id, Item, Kind, Peer, Status};
use eframe::egui::{self, pos2, vec2, Align, Rect, Sense, Ui};
use std::time::{Duration, Instant};

pub struct State {
    id: Id,
    detail: Detail,
    asked: Option<Instant>,
    waiting: bool,
    /// Column the peers are sorted by.
    order: usize,
}

impl State {
    pub fn new(id: Id) -> Self {
        Self { id, detail: Detail::default(), asked: None, waiting: false, order: 2 }
    }
}

pub fn show(app: &mut App, ctx: &egui::Context, s: &mut State) {
    let Some(i) = app.items.get(&s.id).cloned() else { return app.close() };
    // Asked for only while someone looks.
    if !s.waiting && s.asked.is_none_or(|a| a.elapsed() > Duration::from_secs(1)) {
        (s.waiting, s.asked) = (true, Some(Instant::now()));
        app.ask_or(Ask::Detail { id: s.id }, |app, r: Result<Detail, Failure>| {
            if let Some(crate::app::Dialog::Stats(s)) = &mut app.dialog {
                s.waiting = false;
                s.detail = r.unwrap_or_default();
            }
        });
    }
    if i.status == Status::Active || i.seeding {
        ctx.request_repaint_after(Duration::from_secs(1));
    }
    let end = {
        // The table needs the flags, everything else only reads.
        let mut art = std::mem::take(&mut app.art);
        let view = &*app;
        let mut inner = |ui: &mut Ui| {
            body_with(ui, 0.0, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                head(view, ui, &i, s);
                peers(view, &mut art, ui, &i, s);
            });
        };
        let end = modal_ref(view, ctx, &tf("statsOf", &[&i.file_name]), &mut inner);
        app.art = art;
        end
    };
    if end {
        app.close();
    }
}

fn modal_ref(app: &App, ctx: &egui::Context, title: &str, add: &mut dyn FnMut(&mut Ui)) -> bool {
    modal(app, ctx, title, 860.0, |ui| add(ui))
}

/// Speed over the whole time, in the steps the engine has recorded.
fn chart(app: &App, ui: &mut Ui, i: &Item) {
    let th = &app.th;
    let live = app.live.get(&i.id).map(|l| l.history.clone()).unwrap_or_default();
    let past: Vec<f32> = i.stats.history.iter().map(|&k| k as f32 * 1024.0).collect();
    let bars = if past.len() > 3 { past } else { live };
    let (r, over) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), Sense::hover());
    ui.painter().rect_filled(r, 10.0, th.bg);
    let inner = r.shrink2(vec2(12.0, 0.0)).with_min_y(r.top() + 26.0);
    widgets::paint_line(
        ui,
        Rect::from_min_size(r.min + vec2(12.0, 5.0), vec2(300.0, 18.0)),
        Align::Min,
        t("speedOverTime"),
        regular(13.0),
        th.dim,
    );
    let top = bars.iter().copied().fold(0.0, f32::max);
    widgets::paint_line(
        ui,
        Rect::from_min_size(r.min + vec2(0.0, 5.0), vec2(r.width() - 12.0, 18.0)),
        Align::Max,
        &rate(top as u64),
        regular(13.0),
        th.dim,
    );
    if bars.is_empty() {
        return;
    }
    // A line through all values, whatever the length of the download.
    let n = bars.len().max(2) as f32 - 1.0;
    let point = |k: usize, v: f32| {
        pos2(inner.left() + inner.width() * k as f32 / n, inner.bottom() - 6.0 - (inner.height() - 10.0) * v / top.max(1.0))
    };
    let line: Vec<_> = bars.iter().enumerate().map(|(k, &v)| point(k, v)).collect();
    for w in line.windows(2) {
        let base = inner.bottom() - 6.0;
        ui.painter().add(egui::Shape::convex_polygon(
            vec![w[0], w[1], pos2(w[1].x, base), pos2(w[0].x, base)],
            th.soft,
            egui::Stroke::NONE,
        ));
    }
    ui.painter().add(egui::Shape::line(line, egui::Stroke::new(1.8, th.accent)));
    if let Some(p) = over.hover_pos() {
        let k = (((p.x - inner.left()) / inner.width() * n).round().max(0.0) as usize).min(bars.len() - 1);
        let step = if i.stats.history.len() > 3 { u64::from(i.stats.step.max(1)) } else { 1 };
        ui.painter().vline(point(k, 0.0).x, inner.y_range(), egui::Stroke::new(1.0, th.dim));
        over.on_hover_text_at_pointer(format!("{}  ·  {}", rate(bars[k] as u64), duration((k as u64 * step) as f64)));
    }
}

fn head(app: &App, ui: &mut Ui, i: &Item, s: &State) {
    let th = &app.th;
    chart(app, ui, i);
    if i.kind == Kind::Http && i.status != Status::Completed && !i.segments.is_empty() {
        segments(app, ui, i);
    }
    let live = app.live.get(&i.id).cloned().unwrap_or_default();
    let (st, d, info) = (&i.stats, &s.detail, &i.info);
    let on = i.status == Status::Active;
    let some = |yes: bool, v: String| if yes { v } else { String::new() };
    let wasted = st.received.saturating_sub(i.downloaded);
    let left = [
        (t("speed"), some(on, rate(live.speed))),
        (t("average"), some(st.active_ms > 0, rate(st.average()))),
        (t("peak"), some(st.peak > 0, rate(st.peak))),
        (t("receivedAll"), some(st.received > 0, size(st.received))),
        (
            t("overhead"),
            some(
                i.kind != Kind::Remote && st.received > 0 && wasted > 1 << 16,
                format!("{} ({})", size(wasted), percent(wasted as f64 / st.received.max(1) as f64, 1)),
            ),
        ),
        (t("uploaded"), some(i.uploaded > 0, size(i.uploaded))),
        (
            t("ratioLabel"),
            i.total
                .filter(|&n| i.uploaded > 0 && n > 0)
                .map(|n| crate::text::decimal(i.uploaded as f64 / n as f64))
                .unwrap_or_default(),
        ),
        (t("connections"), some(on, live.connections.to_string())),
        (t("mostConnections"), some(st.most_connections > 0, st.most_connections.to_string())),
        (t("startedAt"), st.started_at.map(date).unwrap_or_default()),
        (t("activeTime"), some(st.active_ms > 0, duration(st.active_ms as f64 / 1000.0))),
        (t("finishedAt"), i.completed_at.map(date).unwrap_or_default()),
        (t("starts"), some(st.starts > 0, st.starts.to_string())),
    ];
    let done = if d.pieces_done > 0 || on { d.pieces_done.min(info.pieces.unwrap_or(0).into()) } else { 0 };
    let right = [
        (
            t("source"),
            if info.site.is_empty() { shell::kind(i.kind).into() } else { format!("{} ({})", info.site, shell::kind(i.kind)) },
        ),
        (t("route"), shell::route(app.settings.route_for(i)).into()),
        (t("author"), info.author.clone()),
        (t("duration"), info.duration.map(|n| duration(n as f64)).unwrap_or_default()),
        (t("publishedAt"), info.published.clone()),
        (t("description"), info.description.lines().next().unwrap_or("").into()),
        (t("contentType"), info.content_type.clone()),
        (t("serverSoftware"), info.server.clone()),
        (t("deliveredBy"), some(d.server != info.site, d.server.clone())),
        (t("modifiedAt"), info.modified.clone()),
        (t("createdBy"), info.created_by.clone()),
        (t("hash"), info.hash.clone()),
        (
            t("pieces"),
            info.pieces
                .map(|n| {
                    tf(
                        "piecesOf",
                        &[
                            &if done > 0 { done.to_string() } else { "–".into() },
                            &n.to_string(),
                            &size(info.piece_size.unwrap_or(0).into()),
                        ],
                    )
                })
                .unwrap_or_default(),
        ),
        (t("pieceTime"), d.piece_ms.map(|m| format!("{m} ms")).unwrap_or_default()),
        (t("seedsPeers"), some(d.known_peers > 0, format!("{} / {} / {}", d.peers.len(), d.known_peers, d.connecting))),
        (t("deadPeers"), some(d.dead > 0, d.dead.to_string())),
        (t("privateTorrent"), some(info.private, t("yes").into())),
        (t("trackers"), d.trackers.join(", ")),
    ];
    widgets::parted(
        ui,
        32.0,
        |ui| tight(ui, |ui| widgets::facts(ui, th, &left)),
        |ui| tight(ui, |ui| widgets::facts(ui, th, &right)),
    );
}

fn tight(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.spacing_mut().item_spacing.y = 3.0;
    add(ui);
}

/// Every connection with its own range of the file.
fn segments(app: &App, ui: &mut Ui, i: &Item) {
    let th = &app.th;
    let total = i.total.unwrap_or(1).max(1) as f32;
    let (r, over) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    widgets::paint_line(
        ui,
        Rect::from_min_size(r.min, vec2(r.width(), 18.0)),
        Align::Min,
        t("connectionsNow"),
        regular(13.0),
        th.dim,
    );
    let bar = r.with_min_y(r.top() + 22.0);
    ui.painter().rect_filled(bar, 5.0, th.track);
    let x = |n: u64| bar.left() + bar.width() * n as f32 / total;
    for (k, s) in i.segments.iter().enumerate() {
        let one = Rect::from_min_max(pos2(x(s.start), bar.top()), pos2(x(s.pos), bar.bottom()));
        ui.painter().rect_filled(one, 2.0, if s.remaining() == 0 { th.accent } else { th.tint(((k * 47) % 360) as f32) });
        ui.painter().vline(x(s.end), bar.y_range(), egui::Stroke::new(1.0, th.panel));
    }
    if let Some(p) = over.hover_pos().filter(|p| bar.contains(*p)) {
        let at = ((p.x - bar.left()) / bar.width() * total) as u64;
        if let Some(s) = i.segments.iter().find(|s| s.start <= at && at < s.end) {
            over.on_hover_text_at_pointer(format!(
                "{} – {}, {}",
                size(s.start),
                size(s.end),
                percent((s.pos - s.start) as f64 / (s.end - s.start).max(1) as f64, 0)
            ));
        }
    }
}

fn peers(app: &App, art: &mut crate::art::Fetched, ui: &mut Ui, i: &Item, s: &mut State) {
    if i.kind != Kind::Torrent || !(i.status == Status::Active || i.seeding) {
        return;
    }
    let th = &app.th;
    widgets::title(ui, &format!("{} ({})", t("peersNow"), s.detail.peers.len()));
    if s.detail.peers.is_empty() {
        return widgets::hint(ui, th, t("noPeers"));
    }
    let flags = app.settings.torrent.flags;
    let mut list: Vec<&Peer> = s.detail.peers.iter().collect();
    match s.order {
        0 => list.sort_by(|a, b| a.country.cmp(&b.country).then(a.address.cmp(&b.address))),
        1 => list.sort_by(|a, b| a.client.cmp(&b.client)),
        2 => list.sort_by_key(|p| std::cmp::Reverse(p.down)),
        3 => list.sort_by_key(|p| std::cmp::Reverse(p.up)),
        4 => list.sort_by_key(|p| std::cmp::Reverse(p.pieces)),
        _ => list.sort_by_key(|p| std::cmp::Reverse(p.errors)),
    }
    let width = ui.available_width();
    // Address, program, received, sent, pieces, errors.
    let at = [0.0, 0.36, 0.62, 0.75, 0.87, 0.94, 1.0].map(|f| f * width);
    let cell =
        |r: Rect, n: usize| Rect::from_min_max(pos2(r.left() + at[n], r.top()), pos2(r.left() + at[n + 1] - 10.0, r.bottom()));
    let (h, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    let names =
        [if flags { t("country") } else { t("address") }, t("client"), t("received"), t("sent"), t("pieces"), t("errors")];
    for (n, name) in names.iter().enumerate() {
        let c = cell(h, n);
        let r = ui.interact(c, ui.unique_id().with(("peer-head", n)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, s.order == n, *name));
        widgets::focus(ui, th, &r, 4.0);
        let ink = if s.order == n || r.hovered() { th.text } else { th.dim };
        widgets::paint_line(ui, c, if n < 2 { Align::Min } else { Align::Max }, name, bold(13.0), ink);
        if r.clicked() {
            s.order = n;
        }
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    for p in list.into_iter().take(100) {
        let (r, over) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        if over.hovered() {
            ui.painter().rect_filled(r.expand2(vec2(6.0, 0.0)), 6.0, th.hover);
        }
        let mut first = cell(r, 0);
        if flags {
            let flag = Rect::from_center_size(pos2(first.left() + 10.0, r.center().y), vec2(20.0, 15.0));
            if !art.flag(ui, flag, &p.country) {
                ui.painter().rect_filled(flag, 2.0, th.track);
            }
            first.min.x += 28.0;
        }
        widgets::paint_line(ui, first, Align::Min, &p.address, regular(13.5), th.text);
        widgets::paint_line(
            ui,
            cell(r, 1),
            Align::Min,
            if p.client.is_empty() { &p.connection } else { &p.client },
            regular(13.5),
            th.dim,
        );
        for (n, v) in [size(p.down), size(p.up), p.pieces.to_string(), p.errors.to_string()].iter().enumerate() {
            widgets::paint_line(ui, cell(r, n + 2), Align::Max, v, regular(13.5), th.text);
        }
        if !p.country.is_empty() && flags {
            over.on_hover_text(&p.country);
        }
    }
}
