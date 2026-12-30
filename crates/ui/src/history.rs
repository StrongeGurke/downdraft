//! What has been downloaded: totals for a period and the list of finished
//! downloads. Everything comes from a file on this computer.

use crate::{
    app::{App, Dialog, Tone},
    dialogs::{body, foot, modal},
    protocol::Ask,
    text::{date, failure, rate, size, t, tf},
    theme::{bold, regular},
    widgets::{self, button, icon_button, Look},
};
use downdraft_engine::{Record, Summary, Total};
use eframe::egui::{self, vec2, Align, Rect, Sense, Ui};

/// More rows than this are not worth drawing; the search narrows them down.
const ROWS: usize = 300;

#[derive(Default)]
pub struct State {
    list: bool,
    /// Days shown, 0 is all of them.
    days: u32,
    records: Vec<Record>,
    summary: Summary,
    query: String,
    /// 0 all, 1 successful, 2 failed.
    only: u8,
    asked: bool,
    /// Free and total bytes of the download drive.
    disk: Option<(u64, u64)>,
}

impl State {
    /// Opened on the list of downloads.
    pub fn list() -> Self {
        Self { list: true, ..Self::default() }
    }
}

fn since(days: u32) -> i64 {
    if days == 0 {
        return 0;
    }
    let now = chrono::Utc::now().timestamp_millis();
    now - i64::from(days) * 86_400_000
}

fn with(app: &mut App, f: impl FnOnce(&mut State)) {
    if let Some(Dialog::History(s)) = &mut app.dialog {
        f(s);
    }
}

fn load(app: &mut App, days: u32) {
    app.ask(Ask::DiskSpace, |app, v: Option<(u64, u64)>| with(app, |s| s.disk = v));
    app.ask(Ask::Summary { since: since(days) }, |app, v: Summary| with(app, |s| s.summary = v));
    app.ask(Ask::History, |app, mut v: Vec<Record>| {
        v.sort_by_key(|r| std::cmp::Reverse(r.at));
        with(app, |s| s.records = v);
    });
}

/// Records that the search and the filters leave.
fn matching(s: &State) -> Vec<&Record> {
    let query = s.query.to_lowercase();
    let from = since(s.days);
    s.records
        .iter()
        .filter(|r| r.at >= from && (s.only == 0 || r.ok == (s.only == 1)))
        .filter(|r| {
            let hay = [r.name.as_str(), &r.host, &r.url, &r.category, &r.tags.join(" ")].join(" ").to_lowercase();
            query.split_whitespace().all(|w| hay.contains(w))
        })
        .collect()
}

enum Act {
    Load(String),
    Forget(u64),
    Export(bool),
    Clear,
    Period(u32),
}

pub fn show(app: &mut App, ctx: &egui::Context, s: &mut State) {
    if !std::mem::replace(&mut s.asked, true) {
        let days = s.days;
        app.later.push(Box::new(move |app| load(app, days)));
    }
    let mut act = None;
    let view = &*app;
    let end = modal(view, ctx, t("historyPage"), 860.0, |ui| {
        body(ui, |ui| {
            let th = &view.th;
            widgets::segments(ui, th, &mut s.list, &[(false, t("overview").into()), (true, t("finished").into())]);
            let mut days = s.days;
            let periods = [(1, "periodDay"), (7, "periodWeek"), (30, "periodMonth"), (0, "periodAll")];
            if widgets::segments(ui, th, &mut days, &periods.map(|p| (p.0, t(p.1).to_owned()))) {
                act = Some(Act::Period(days));
            }
            if !view.settings.keep_history {
                widgets::hint(ui, th, t("historyOff"));
            }
            if s.list {
                list(view, ui, s, &mut act);
            } else {
                overview(view, ui, s);
            }
        });
        foot(ui, |ui| {
            let th = &view.th;
            if button(ui, th, "", t("exportCsv"), Look::Plain).on_hover_text(t("exportHint")).clicked() {
                act = Some(Act::Export(true));
            }
            if button(ui, th, "", t("exportJson"), Look::Plain).on_hover_text(t("exportHint")).clicked() {
                act = Some(Act::Export(false));
            }
            if !s.records.is_empty() && button(ui, th, "trash-2", t("clearHistory"), Look::Danger).clicked() {
                act = Some(Act::Clear);
            }
        });
    });
    match act {
        None => {}
        Some(Act::Load(url)) => app.later.push(Box::new(move |app| app.open_add(vec![url]))),
        Some(Act::Forget(number)) => {
            s.records.retain(|r| r.number != number);
            app.run(Ask::ForgetHistory { numbers: vec![number] });
        }
        Some(Act::Period(days)) => {
            s.days = days;
            app.later.push(Box::new(move |app| load(app, days)));
        }
        Some(Act::Export(csv)) => app.ask(Ask::ExportHistory { csv }, move |app, text: String| {
            let name = if csv { "downdraft-history.csv" } else { "downdraft-history.json" };
            if let Some(file) = rfd::FileDialog::new().set_file_name(name).save_file() {
                match std::fs::write(file, text) {
                    Ok(()) => app.notify(t("exported").into(), Tone::Good, None),
                    Err(e) => app.notify(failure("io", &e.to_string()), Tone::Bad, None),
                }
            }
        }),
        Some(Act::Clear) => {
            app.later.push(Box::new(|app| app.open(Dialog::ClearHistory)));
        }
    }
    if end {
        app.close();
    }
}

fn overview(app: &App, ui: &mut Ui, s: &State) {
    let th = &app.th;
    let n = &app.now;
    let count = |of: &[downdraft_engine::Status]| app.ids(of).len().to_string();
    let connections: u32 = app.live.values().map(|l| l.connections).sum();
    use downdraft_engine::Status;
    let now = [
        (t("speed"), rate(n.speed)),
        (t("uploadSpeed"), rate(n.up)),
        (t("active"), count(&[Status::Active])),
        (t("queued"), count(&[Status::Queued])),
        (t("connections"), connections.to_string()),
    ];
    let total = [
        (t("totalData"), size(s.summary.bytes)),
        (t("completed"), s.summary.completed.to_string()),
        (t("failed"), s.summary.failed.to_string()),
    ];
    widgets::parted(ui, 32.0, |ui| widgets::facts(ui, th, &now), |ui| widgets::facts(ui, th, &total));

    let days: Vec<f32> = s.summary.days.iter().map(|d| d.1 as f32).collect();
    for (label, bars) in [(t("lastMinute"), &n.history), (t("perDay"), &days)] {
        if bars.iter().all(|v| *v <= 0.0) {
            continue;
        }
        widgets::title(ui, label);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
        ui.painter().rect_filled(r, 10.0, th.bg);
        widgets::graph(ui, r.shrink(8.0), bars, bars.len(), &[], th.accent, th.accent);
    }
    disk(app, ui, s);
    if s.summary.completed + s.summary.failed == 0 {
        return widgets::hint(ui, th, t("historyEmpty"));
    }
    let queue = |id: &str| app.queue_name(id);
    let category = |id: &str| app.type_name(id);
    let host = |h: &str| h.to_owned();
    widgets::parted(
        ui,
        32.0,
        |ui| totals(app, ui, t("byDomain"), &s.summary.hosts, &host),
        |ui| {
            totals(app, ui, t("byType"), &s.summary.categories, &category);
            totals(app, ui, t("byQueue"), &s.summary.queues, &queue);
        },
    );
}

/// The drive downloads go to, and what finished ones take up by type.
fn disk(app: &App, ui: &mut Ui, s: &State) {
    let th = &app.th;
    let mut by_type: Vec<Total> = Vec::new();
    for i in app.items.values().filter(|i| i.status == downdraft_engine::Status::Completed && !i.moved) {
        let bytes = i.total.unwrap_or(i.downloaded);
        // Cloud jobs leave nothing here.
        if i.kind == downdraft_engine::Kind::Remote || bytes == 0 {
            continue;
        }
        match by_type.iter_mut().find(|t| t.name == i.category) {
            Some(t) => (t.count, t.bytes) = (t.count + 1, t.bytes + bytes),
            None => by_type.push(Total { name: i.category.clone(), count: 1, bytes }),
        }
    }
    by_type.sort_by_key(|t| std::cmp::Reverse(t.bytes));
    widgets::title(ui, t("diskTitle"));
    let mut facts = vec![(t("onThisPc"), size(by_type.iter().map(|t| t.bytes).sum()))];
    if let Some((free, total)) = s.disk {
        facts.insert(0, (t("freeSpace"), format!("{} / {}", size(free), size(total))));
    }
    widgets::facts(ui, th, &facts);
    if !by_type.is_empty() {
        totals(app, ui, t("byType"), &by_type, &|id| app.type_name(id));
    }
}

fn totals(app: &App, ui: &mut Ui, label: &str, list: &[Total], name: &dyn Fn(&str) -> String) {
    let th = &app.th;
    widgets::title(ui, label);
    for x in list.iter().take(8) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        let right = format!("{}  ·  {}", x.count, size(x.bytes));
        let used = widgets::paint_line(ui, r, Align::Max, &right, regular(13.0), th.dim);
        let left = r.with_max_x(r.right() - used - 12.0);
        widgets::paint_line(ui, left, Align::Min, &name(&x.name), regular(14.0), th.text);
    }
}

fn list(app: &App, ui: &mut Ui, s: &mut State, act: &mut Option<Act>) {
    let th = &app.th;
    widgets::input(ui, &mut s.query, t("search"));
    widgets::segments(ui, th, &mut s.only, &[(0, t("onlyAll").into()), (1, t("onlyOk").into()), (2, t("onlyFailed").into())]);
    let found = matching(s);
    if found.is_empty() {
        return widgets::hint(ui, th, t("historyEmpty"));
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().id_salt("history").max_height(320.0).show_rows(ui, 46.0, found.len().min(ROWS), |ui, rows| {
        for r in &found[rows] {
            let (at, over) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            if over.hovered() {
                ui.painter().rect_filled(at, 8.0, th.hover);
            }
            let text = at.shrink2(vec2(8.0, 4.0)).with_max_x(at.right() - 90.0);
            let (top, bottom) = text.split_top_bottom_at_fraction(0.5);
            widgets::paint_line(ui, top, Align::Min, &r.name, bold(14.0), th.text);
            let mut facts = vec![date(r.at), r.host.clone(), size(r.size)];
            if !r.ok {
                facts.push(failure(&r.error, t("failed")));
            }
            facts.retain(|f| !f.is_empty());
            let ink = if r.ok { th.dim } else { th.bad };
            widgets::paint_line(ui, bottom, Align::Min, &facts.join("  ·  "), regular(13.0), ink);
            let buttons = Rect::from_min_max(egui::pos2(at.right() - 82.0, at.top() + 6.0), at.max - vec2(4.0, 6.0));
            let mut side =
                ui.new_child(egui::UiBuilder::new().max_rect(buttons).layout(egui::Layout::right_to_left(Align::Center)));
            if icon_button(&mut side, th, "trash-2", t("forget")).clicked() {
                *act = Some(Act::Forget(r.number));
            }
            if !r.url.is_empty() && icon_button(&mut side, th, "rotate-cw", t("loadAgain")).clicked() {
                *act = Some(Act::Load(r.url.clone()));
            }
        }
    });
    if found.len() > ROWS {
        widgets::hint(ui, th, &tf("andMore", &[&(found.len() - ROWS).to_string()]));
    }
}
