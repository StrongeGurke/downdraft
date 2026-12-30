//! The downloads. Only rows on the screen are drawn.

use crate::{
    app::{App, Dialog},
    protocol::Ask,
    stats,
    text::{duration, failure, percent, rate, size, t, tf},
    theme::{bold, regular},
    widgets::{self, icon_button, Look},
};
use downdraft_engine::{Id, Item, Kind, Priority, ScanState, Stage, Status, MAIN_QUEUE};
use eframe::egui::{self, pos2, vec2, Align, Key, Rect, Sense, Ui};

const ROW: f32 = 66.0;
const COMPACT_ROW: f32 = 40.0;

fn row_height(app: &App) -> f32 {
    if app.settings.compact {
        COMPACT_ROW
    } else {
        ROW
    }
}

pub fn stage(s: Stage) -> &'static str {
    match s {
        Stage::Transfer | Stage::Connecting => t("stage_connecting"),
        Stage::Cloud => t("stage_cloud"),
        Stage::Verifying => t("stage_verifying"),
        Stage::Repairing => t("stage_repairing"),
        Stage::Extracting => t("stage_extracting"),
        Stage::Scanning => t("stage_scanning"),
        Stage::Converting => t("stage_converting"),
        Stage::Uploading => t("stage_uploading"),
    }
}

/// The state of a download in a few words.
pub fn describe(app: &App, i: &Item) -> String {
    let live = app.live.get(&i.id);
    let error = i.error.as_ref().map(|e| failure(&e.code, &e.message));
    match i.status {
        Status::Active if i.stage != Stage::Transfer => match live.and_then(|l| l.percent) {
            Some(p) => format!("{} · {p} %", stage(i.stage)),
            None => stage(i.stage).into(),
        },
        Status::Active => match live.map_or(0, |l| l.speed) {
            0 => t("connecting").into(),
            speed => {
                let left = i.total.filter(|_| speed > 1000).map(|n| n.saturating_sub(i.downloaded) as f64 / speed as f64);
                left.map_or(rate(speed), |l| format!("{} · {}", rate(speed), tf("left", &[&duration(l)])))
            }
        },
        Status::Failed => error.unwrap_or_else(|| t("failed").into()),
        Status::Queued => t("queued").into(),
        Status::Paused => t("paused").into(),
        Status::Completed => {
            if let Some(e) = error {
                return e;
            }
            if let Some(r) = i.report.as_ref().filter(|r| r.is_threat()) {
                return tf("vtFlagged", &[&r.flagged.to_string(), &r.total.to_string()]);
            }
            if i.seeding {
                return format!("{} · {}", t("seeding"), rate(app.seeds.get(&i.id).map_or(0, |s| s.speed)));
            }
            match (i.scan, i.kind, i.moved) {
                (Some(ScanState::Clean), ..) => t("doneClean"),
                (_, Kind::Remote, _) => t("doneCloud"),
                (_, _, true) => t("doneMoved"),
                _ => t("done"),
            }
            .into()
        }
    }
}

fn bad(i: &Item) -> bool {
    i.status == Status::Failed || i.report.as_ref().is_some_and(|r| r.is_threat())
}

/// Progress, with all segments at their place in the file.
pub fn bar(ui: &Ui, app: &App, i: &Item, rect: Rect) {
    let th = &app.th;
    let p = ui.painter();
    let radius = rect.height() / 2.0;
    p.rect_filled(rect, radius, th.track);
    let color = match i.status {
        Status::Active | Status::Completed => th.accent,
        Status::Failed => th.bad,
        _ => th.dim,
    };
    let part = |from: f64, to: f64| {
        let x = |s: f64| rect.left() + rect.width() * s.clamp(0.0, 1.0) as f32;
        Rect::from_min_max(pos2(x(from), rect.top()), pos2(x(to), rect.bottom()))
    };
    let total = i.total.unwrap_or(0) as f64;
    let work = i.status == Status::Active && !matches!(i.stage, Stage::Transfer | Stage::Cloud);
    if i.kind == Kind::Http && total > 0.0 && !i.segments.is_empty() && !work {
        for s in i.segments.iter().filter(|s| s.pos > s.start) {
            p.rect_filled(part(s.start as f64 / total, s.pos as f64 / total), radius, color);
        }
        return;
    }
    let percent = app.live.get(&i.id).and_then(|l| l.percent);
    let share = match (work, percent) {
        (true, Some(n)) => f64::from(n) / 100.0,
        _ if i.status == Status::Completed => 1.0,
        _ if total > 0.0 => i.downloaded as f64 / total,
        _ => 0.0,
    };
    if share > 0.0 {
        let r = part(0.0, share);
        // Never narrower than its round ends.
        p.rect_filled(r.with_max_x(r.right().max(r.left() + rect.height())), radius, color);
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let ids = app.visible();
    if ids.is_empty() {
        return empty(app, ui);
    }
    keys(app, ui, &ids);
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut scroll = egui::ScrollArea::vertical().id_salt(("list", app.selection.len() < 2)).auto_shrink([false, false]);
    if let Some(to) = ui.data_mut(|d| d.remove_temp::<f32>(egui::Id::unique("scroll-to"))) {
        scroll = scroll.vertical_scroll_offset(to);
    }
    let out = scroll.show_rows(ui, row_height(app), ids.len(), |ui, range| {
        for n in range {
            let Some(i) = app.items.get(&ids[n]).cloned() else { continue };
            row(app, ui, n, &i, &ids);
        }
    });
    ui.data_mut(|d| d.insert_temp(egui::Id::unique("scroll-at"), (out.state.clamped_offset().y, out.inner_rect.height())));
}

fn row(app: &mut App, ui: &mut Ui, n: usize, i: &Item, ids: &[Id]) {
    let th = app.th;
    let (height, compact) = (row_height(app), app.settings.compact);
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let rect = full.shrink2(vec2(10.0, 0.0));
    let r = ui.interact(rect, egui::Id::unique(("row", i.id)), Sense::click());
    let state = describe(app, i);
    let chosen = app.selection.contains(&i.id);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, chosen, format!("{}, {state}", i.file_name)));
    if chosen || r.hovered() || r.context_menu_opened() {
        ui.painter().rect_filled(rect, 10.0, if chosen { th.soft } else { th.hover });
    }
    widgets::focus(ui, &th, &r, 10.0);
    app.want_logo(i.id);
    let side = if compact { 28.0 } else { 42.0 };
    let tile = Rect::from_min_size(rect.min + vec2(10.0, (height - side) / 2.0), egui::Vec2::splat(side));
    app.art.tile(ui, &th, tile, i);

    let tools = Rect::from_min_max(pos2(rect.right() - 138.0, rect.top()), rect.max);
    let body = Rect::from_min_max(pos2(tile.right() + 14.0, rect.top() + 7.0), pos2(tools.left() - 6.0, rect.bottom()));
    let done = i.status == Status::Completed;
    if compact {
        one_line(app, ui, i, &state, Rect::from_min_max(pos2(body.left(), rect.top()), pos2(body.right(), rect.bottom())));
    } else {
        let line = |k: f32| Rect::from_min_size(pos2(body.left(), body.top() + k), vec2(body.width(), 20.0));
        let shift = if done { 7.0 } else { 0.0 };
        let head = line(shift);
        let place = Rect::from_min_max(pos2(head.left() + head.width() * 0.42, head.top()), head.max);
        let used = widgets::paint_line(ui, place, Align::Max, &state, regular(14.5), if bad(i) { th.bad } else { th.dim });
        widgets::paint_line(
            ui,
            Rect::from_min_max(head.min, pos2(head.right() - used - 16.0, head.bottom())),
            Align::Min,
            &i.file_name,
            bold(14.5),
            th.text,
        );
        if !done {
            bar(ui, app, i, Rect::from_min_size(pos2(body.left(), body.top() + 24.0), vec2(body.width(), 5.0)));
        }
        let foot = line(if done { 28.0 } else { 33.0 });
        let kind = extension(&i.file_name);
        let amount = match (done, i.total) {
            (true, _) => size(i.total.unwrap_or(i.downloaded)),
            (false, Some(n)) => format!("{} / {}", size(i.downloaded), size(n)),
            (false, None) => size(i.downloaded),
        };
        let left = [kind, amount, i.info.site.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
        widgets::paint_line(ui, foot, Align::Min, &left, regular(13.0), th.dim);
        let right = match i.total.filter(|&n| n > 0) {
            Some(n) if done && i.seeding => tf("ratio", &[&crate::text::decimal(i.uploaded as f64 / n as f64)]),
            Some(n) if !done => percent(i.downloaded as f64 / n as f64, usize::from(i.status == Status::Active)),
            _ => String::new(),
        };
        widgets::paint_line(ui, foot, Align::Max, &right, regular(13.0), th.dim);
    }

    let mut buttons = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tools.shrink2(vec2(6.0, (height - 32.0) / 2.0)))
            .layout(egui::Layout::right_to_left(Align::Center)),
    );
    buttons.spacing_mut().item_spacing.x = 0.0;
    if icon_button(&mut buttons, &th, "x", t("remove")).clicked() {
        app.open(Dialog::Remove { ids: vec![i.id], files: false });
    }
    if done && i.kind != Kind::Remote {
        if icon_button(&mut buttons, &th, "folder", t("reveal")).clicked() {
            app.run(Ask::RevealFile { id: i.id });
        }
    } else if !done {
        let on = matches!(i.status, Status::Active | Status::Queued);
        if icon_button(&mut buttons, &th, if on { "pause" } else { "play" }, t(if on { "pause" } else { "resume" })).clicked() {
            app.toggle(&[i.id]);
        }
    } else {
        buttons.add_space(32.0);
    }
    if icon_button(&mut buttons, &th, "chart-column", t("stats")).clicked() {
        app.open(Dialog::Stats(Box::new(crate::stats::State::new(i.id))));
    }
    if playable(i) && icon_button(&mut buttons, &th, "circle-play", t("watch")).clicked() {
        app.run(Ask::Play { id: i.id, file: None });
    }

    if r.clicked() || r.secondary_clicked() && !chosen {
        select(app, ui, n, ids);
        r.request_focus();
    }
    if r.double_clicked() {
        primary(app, i);
    }
    r.context_menu(|ui| menu(app, ui));
}

/// A row of the compact list: name and state, the progress as a thin line.
fn one_line(app: &App, ui: &mut Ui, i: &Item, state: &str, body: Rect) {
    let th = app.th;
    let text = Rect::from_center_size(body.center(), vec2(body.width(), 20.0));
    let place = Rect::from_min_max(pos2(text.left() + text.width() * 0.45, text.top()), text.max);
    let used = widgets::paint_line(ui, place, Align::Max, state, regular(13.5), if bad(i) { th.bad } else { th.dim });
    let name = Rect::from_min_max(text.min, pos2(text.right() - used - 16.0, text.bottom()));
    widgets::paint_line(ui, name, Align::Min, &i.file_name, bold(13.5), th.text);
    if i.status != Status::Completed {
        bar(ui, app, i, Rect::from_min_size(pos2(body.left(), body.bottom() - 5.0), vec2(body.width(), 3.0)));
    }
}

pub fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((a, e)) if !a.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()) => e.to_uppercase(),
        _ => String::new(),
    }
}

fn primary(app: &mut App, i: &Item) {
    match (i.status, i.kind) {
        (Status::Completed, Kind::Remote) => {}
        (Status::Completed, _) if i.moved => app.run(Ask::RevealFile { id: i.id }),
        (Status::Completed, _) => app.open_file(i.id),
        _ => app.details = true,
    }
}

fn select(app: &mut App, ui: &Ui, n: usize, ids: &[Id]) {
    let keys = ui.input(|i| i.modifiers);
    let id = ids[n];
    if keys.shift {
        let (a, b) = (app.anchor.min(n), app.anchor.max(n));
        app.selection = ids[a..=b.min(ids.len() - 1)].to_vec();
        return;
    }
    if keys.command {
        match app.selection.iter().position(|x| *x == id) {
            Some(k) => drop(app.selection.remove(k)),
            None => app.selection.push(id),
        }
    } else {
        app.selection = vec![id];
    }
    app.anchor = n;
}

/// Works like any other list in Windows.
fn keys(app: &mut App, ui: &Ui, ids: &[Id]) {
    if app.dialog.is_some() || app.asking.is_some() || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let (step, shift, all, delete, enter, space) = ui.input(|i| {
        let steps = [
            (Key::ArrowDown, 1),
            (Key::ArrowUp, -1),
            (Key::PageDown, 8),
            (Key::PageUp, -8),
            (Key::Home, -1_000_000),
            (Key::End, 1_000_000),
        ];
        let step: i64 = steps.iter().filter(|(k, _)| i.key_pressed(*k)).map(|s| s.1).sum();
        (
            step,
            i.modifiers.shift,
            i.modifiers.command && i.key_pressed(Key::A),
            i.key_pressed(Key::Delete),
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Space),
        )
    });
    if all {
        app.selection = ids.to_vec();
    }
    if step != 0 {
        let last = app.selection.last().and_then(|id| ids.iter().position(|x| x == id)).map_or(-1, |n| n as i64);
        let n = (last + step).clamp(0, ids.len() as i64 - 1) as usize;
        if shift {
            app.selection.retain(|x| *x != ids[n]);
            app.selection.push(ids[n]);
        } else {
            app.selection = vec![ids[n]];
            app.anchor = n;
        }
        let (at, height) = ui.data(|d| d.get_temp::<(f32, f32)>(egui::Id::unique("scroll-at"))).unwrap_or((0.0, 400.0));
        let y = n as f32 * row_height(app);
        let to = if y < at {
            Some(y)
        } else if y + row_height(app) > at + height {
            Some(y + row_height(app) - height)
        } else {
            None
        };
        if let Some(to) = to {
            ui.data_mut(|d| d.insert_temp(egui::Id::unique("scroll-to"), to));
            ui.ctx().request_repaint();
        }
    }
    let chosen = app.selection.clone();
    if chosen.is_empty() {
        return;
    }
    if delete {
        app.open(Dialog::Remove { ids: chosen, files: false });
    } else if enter {
        if let Some(i) = app.items.get(&chosen[chosen.len() - 1]).cloned() {
            primary(app, &i);
        }
    } else if space {
        app.toggle(&chosen);
    }
}

/// Whether it makes sense to play a download, by its largest file.
pub fn playable(i: &Item) -> bool {
    let media = |n: &str| ["VIDEO", "AUDIO"].contains(&media_kind(n));
    let any = if i.files.is_empty() { media(&i.file_name) } else { i.files.iter().any(|f| f.selected && media(&f.path)) };
    let now = match i.kind {
        Kind::Http | Kind::Torrent | Kind::Hls => matches!(i.status, Status::Active | Status::Completed),
        Kind::Usenet | Kind::Video => i.status == Status::Completed,
        Kind::Remote => false,
    };
    any && now && !i.moved
}

pub fn media_kind(name: &str) -> &'static str {
    match extension(name).as_str() {
        "MP4" | "M4V" | "MKV" | "WEBM" | "MOV" | "AVI" | "TS" | "M2TS" | "WMV" | "FLV" | "MPG" | "MPEG" => "VIDEO",
        "MP3" | "FLAC" | "M4A" | "OGG" | "OPUS" | "WAV" => "AUDIO",
        _ => "",
    }
}

/// What can be done with the selection.
pub fn menu(app: &mut App, ui: &mut Ui) {
    ui.set_min_width(220.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let rows: Vec<Item> = app.selection.iter().filter_map(|id| app.items.get(id)).cloned().collect();
    if rows.is_empty() {
        return ui.close();
    }
    let ids: Vec<Id> = rows.iter().map(|r| r.id).collect();
    let one = (rows.len() == 1).then(|| rows[0].clone());
    let here = |r: &Item| !r.moved && r.kind != Kind::Remote;
    let finished = rows.iter().all(|r| r.status == Status::Completed && here(r));
    let open = rows.iter().any(|r| r.status != Status::Completed);
    let entry = |ui: &mut Ui, on: bool, label: &str| {
        on && ui.add(egui::Button::new(label).frame(false).min_size(vec2(ui.available_width(), 28.0)).right_text("")).clicked()
    };
    let mut act: Option<crate::app::Later> = None;
    if let Some(r) = one.clone() {
        let id = r.id;
        if entry(ui, r.status == Status::Completed && here(&r), t("open")) {
            act = Some(Box::new(move |a| a.open_file(id)));
        }
        if entry(ui, playable(&r), t("watch")) {
            act = Some(Box::new(move |a| a.run(Ask::Play { id, file: None })));
        }
        if entry(ui, here(&r), t("reveal")) {
            act = Some(Box::new(move |a| a.run(Ask::RevealFile { id })));
        }
    }
    let list = ids.clone();
    if entry(ui, rows.iter().any(|r| matches!(r.status, Status::Active | Status::Queued)), t("pause")) {
        act = Some(Box::new(move |a| a.run(Ask::Pause { ids: list })));
    }
    let list = ids.clone();
    if entry(ui, rows.iter().any(|r| matches!(r.status, Status::Paused | Status::Failed)), t("resume")) {
        act = Some(Box::new(move |a| a.run(Ask::Resume { ids: list })));
    }
    let list = ids.clone();
    if entry(ui, true, t("restart")) {
        act = Some(Box::new(move |a| a.run(Ask::Restart { ids: list })));
    }
    if rows.iter().any(|r| r.kind == Kind::Torrent) {
        ui.separator();
        let list: Vec<Id> = rows.iter().filter(|r| r.seeding).map(|r| r.id).collect();
        if entry(ui, !list.is_empty(), t("seedStop")) {
            act = Some(Box::new(move |a| a.run(Ask::SetSeeding { ids: list, on: false })));
        }
        let list = ids.clone();
        if entry(ui, finished && rows.iter().all(|r| r.kind == Kind::Torrent && !r.seeding), t("seedStart")) {
            act = Some(Box::new(move |a| a.run(Ask::SetSeeding { ids: list, on: true })));
        }
        if let Some(r) = one.as_ref().filter(|r| r.kind == Kind::Torrent) {
            let id = r.id;
            if entry(ui, true, t("trackers")) {
                act = Some(Box::new(move |a| crate::dialogs::open_trackers(a, id)));
            }
        }
    }
    if open || finished && !app.settings.destinations.is_empty() {
        ui.separator();
    }
    let list = ids.clone();
    if entry(ui, open, t("prioritize")) {
        act = Some(Box::new(move |a| a.run(Ask::Prioritize { ids: list })));
    }
    for (priority, label) in
        [(Priority::High, "priority_high"), (Priority::Normal, "priority_normal"), (Priority::Low, "priority_low")]
    {
        let list = ids.clone();
        if entry(ui, open && rows.iter().any(|r| r.priority != priority), t(label)) {
            act = Some(Box::new(move |a| a.run(Ask::SetPriority { ids: list, priority })));
        }
    }
    let list = ids.clone();
    let text = one.as_ref().map_or(String::new(), |r| r.tags.join(", "));
    if entry(ui, true, t("editTags")) {
        act = Some(Box::new(move |a| a.open(crate::app::Dialog::Tags { ids: list, text })));
    }
    let live: Vec<Id> = rows.iter().filter(|r| r.record && r.status == Status::Active).map(|r| r.id).collect();
    if entry(ui, !live.is_empty(), t("stopRecording")) {
        act = Some(Box::new(move |a| a.run(Ask::FinishRecording { ids: live })));
    }
    let list = ids.clone();
    let packed = |r: &Item| ["zip", "7z", "rar", "tar", "gz", "001"].contains(&extension(&r.file_name).to_lowercase().as_str());
    if entry(ui, finished && rows.iter().all(packed), t("unpackNow")) {
        act = Some(Box::new(move |a| a.run(Ask::Unpack { ids: list })));
    }
    if open && app.queues.len() > 1 {
        for q in app.queues.iter().filter(|q| rows.iter().any(|r| r.queue != q.id)) {
            let (list, queue) = (ids.clone(), q.id.clone());
            let name = if q.id == MAIN_QUEUE { t("mainQueue").to_owned() } else { q.name.clone() };
            if entry(ui, true, &tf("moveTo", &[&name])) {
                act = Some(Box::new(move |a| a.run(Ask::MoveToQueue { ids: list, queue })));
            }
        }
    }
    if finished {
        for d in &app.settings.destinations {
            let (list, destination) = (ids.clone(), d.id.clone());
            if entry(ui, true, &tf("copyTo", &[&d.name])) {
                act = Some(Box::new(move |a| a.run(Ask::SendTo { ids: list, destination })));
            }
        }
    }
    ui.separator();
    let urls = rows.iter().map(|r| r.url.clone()).collect::<Vec<_>>().join("\n");
    if entry(ui, true, t("copyUrl")) {
        act = Some(Box::new(move |a| a.copy(urls)));
    }
    if let Some(r) = one {
        let (id, url) = (r.id, r.url.clone());
        let idle = !matches!(r.status, Status::Active | Status::Completed);
        if entry(ui, idle && matches!(r.kind, Kind::Http | Kind::Hls), t("changeUrl")) {
            act = Some(Box::new(move |a| a.open(Dialog::Address { id, text: url })));
        }
        if entry(ui, true, t("details")) {
            act = Some(Box::new(|a| a.details = true));
        }
        if entry(ui, true, t("stats")) {
            act = Some(Box::new(move |a| a.open(Dialog::Stats(Box::new(stats::State::new(id))))));
        }
    }
    ui.separator();
    if entry(ui, true, t("remove")) {
        act = Some(Box::new(move |a| a.open(Dialog::Remove { ids, files: false })));
    }
    if let Some(act) = act {
        act(app);
        ui.close();
    }
}

fn empty(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let all = app.items.is_empty();
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 90.0).max(20.0));
        if !all {
            return widgets::hint(ui, &th, t("emptyFilter"));
        }
        ui.label(egui::RichText::new(t("emptyTitle")).font(bold(24.0)));
        ui.set_max_width(520.0);
        ui.label(egui::RichText::new(t("emptyBody")).color(th.dim));
        ui.add_space(10.0);
        if widgets::button(ui, &th, "plus", t("add"), Look::Plain).clicked() {
            app.open_add(Vec::new());
        }
    });
}
