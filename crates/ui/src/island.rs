//! The one thing that moves. It tells what is going on, opens on a click, and
//! dialogs grow out of it.

use crate::{
    app::{App, Tone},
    art,
    protocol::Ask,
    text::{duration, percent, rate, t, tf},
    theme::{bold, regular},
    widgets::{self, Look},
};
use downdraft_engine::Status;
use eframe::egui::{self, pos2, vec2, Align, Color32, Id, Layout, Order, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::time::Instant;

#[derive(Default, Clone, Copy)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

impl Spring {
    /// Moves towards the goal, overshoots once and settles. Returns whether it
    /// is still moving.
    pub fn step(&mut self, goal: f32, dt: f32, still: bool) -> bool {
        if still || self.at == 0.0 {
            (self.at, self.speed) = (goal, 0.0);
            return false;
        }
        // Small steps stay stable at any frame rate.
        let mut left = dt.min(0.05);
        while left > 0.0 {
            let h = left.min(0.004);
            self.speed += ((goal - self.at) * 260.0 - self.speed * 25.0) * h;
            self.at += self.speed * h;
            left -= h;
        }
        if (goal - self.at).abs() < 0.3 && self.speed.abs() < 4.0 {
            (self.at, self.speed) = (goal, 0.0);
            return false;
        }
        true
    }
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    width: Spring,
    height: Spring,
    /// What is shown and since when, to fade it in.
    shown: (u64, Option<Instant>),
    pub rect: Option<Rect>,
}

enum Face {
    Drop,
    Notice,
    Open,
    Install(String, f32),
    Active,
    Seeding(usize),
    Idle,
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let now = Instant::now();
    // One message after the other; more of them wait for less time.
    let waiting = app.notices.len() > 1;
    if let Some(n) = app.notices.first_mut() {
        let life = if waiting { n.life.min(std::time::Duration::from_millis(2600)) } else { n.life };
        let until = *n.until.get_or_insert(now + life);
        if now >= until {
            app.notices.remove(0);
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(until - now);
        }
    }
    let seeding = app.items.values().filter(|i| i.seeding && i.status == Status::Completed).count();
    let installing = app.installing.iter().next().and_then(|(id, n)| {
        let tool = app.tools.iter().find(|x| x.id == *id)?;
        Some((tool.name.clone(), *n as f32 / tool.size.max(1) as f32))
    });
    let face = if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
        Face::Drop
    } else if !app.notices.is_empty() {
        Face::Notice
    } else if app.island.open {
        Face::Open
    } else if let Some((name, share)) = installing {
        Face::Install(name, share)
    } else if app.active().next().is_some() {
        Face::Active
    } else if seeding > 0 {
        Face::Seeding(seeding)
    } else {
        Face::Idle
    };
    let key = match &face {
        Face::Drop => 1,
        Face::Notice => 100 + app.notices[0].text.len() as u64,
        Face::Open => 2,
        Face::Install(..) => 3,
        Face::Active => 4,
        Face::Seeding(_) => 5,
        Face::Idle => 6,
    };
    let still = app.settings.effects == "off" || app.demo;
    if app.island.shown.0 != key {
        app.island.shown = (key, Some(now));
    }
    let age = app.island.shown.1.map_or(1.0, |s| s.elapsed().as_secs_f32());
    let fade = if still { 1.0 } else { ((age - 0.04) / 0.14).clamp(0.0, 1.0) };
    if fade < 1.0 {
        ctx.request_repaint();
    }

    let th = app.th;
    let screen = ctx.content_rect();
    let size = vec2(app.island.width.at.max(80.0), app.island.height.at.max(38.0));
    let place = Rect::from_min_size(pos2((screen.center().x - size.x / 2.0).round(), 7.0), size);
    let radius = (size.y / 2.0).min(19.0);
    let area = egui::Area::new(Id::unique("island")).order(Order::Foreground).fixed_pos(place.min).constrain(false);
    let response = area.show(ctx, |ui| {
        ui.allocate_rect(place, Sense::click());
        let shadow = egui::epaint::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(if th.dark { 80 } else { 35 }),
        };
        ui.painter().add(shadow.as_shape(place, radius));
        ui.painter().rect_filled(place, radius, th.raised);
        ui.painter().rect_stroke(place, radius, Stroke::new(1.0, th.line), StrokeKind::Inside);
        // Contents have their final size from the start and are uncovered.
        let max = Rect::from_center_size(pos2(place.center().x, place.top()), vec2(560.0_f32.min(screen.width() - 40.0), 0.0));
        let max = Rect::from_min_size(max.min, vec2(max.width(), 500.0));
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(max).layout(Layout::top_down(Align::Center)));
        inner.set_clip_rect(place.shrink(1.0));
        inner.set_opacity(fade);
        content(app, &mut inner, &face)
    });
    let wanted = response.inner;
    let dt = ctx.input(|i| i.stable_dt);
    let moving = app.island.width.step(wanted.x, dt, still) | app.island.height.step(wanted.y, dt, still);
    if moving || app.island.width.at != wanted.x {
        ctx.request_repaint();
    }
    app.island.rect = Some(place);
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !place.contains(p)));
    if app.island.open && (outside || ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        app.island.open = false;
    }
}

/// Draws the contents and returns the size they need.
fn content(app: &mut App, ui: &mut Ui, face: &Face) -> Vec2 {
    let th = app.th;
    match face {
        Face::Drop => {
            let r = Rect::from_center_size(pos2(ui.max_rect().center().x, ui.max_rect().top() + 56.0), vec2(360.0, 112.0));
            art::put(ui, "download", r.center() - vec2(0.0, 16.0), 32.0, th.accent);
            widgets::centered(ui, r.translate(vec2(0.0, 24.0)), t("noDrop"), bold(17.0), th.accent);
            r.size()
        }
        Face::Notice => notice(app, ui),
        Face::Open => open(app, ui),
        Face::Install(name, share) => pill(app, ui, None, name, "", Some(*share)),
        Face::Active => {
            let known: Vec<_> = app.active().filter_map(|i| Some((i.downloaded, i.total?))).collect();
            let total: u64 = known.iter().map(|k| k.1).sum();
            let share = (total > 0).then(|| known.iter().map(|k| k.0).sum::<u64>() as f32 / total as f32);
            let mut more = app.now.left.map(|l| tf("left", &[&duration(l)])).unwrap_or_default();
            if let Some(s) = share {
                more = format!("{more}   {}", percent(s.into(), 0)).trim_start().to_owned();
            }
            pill(app, ui, None, &rate(app.now.speed), &more, share)
        }
        Face::Seeding(n) => pill(app, ui, Some("upload"), &rate(app.now.up), &tf("nSeeding", &[&n.to_string()]), None),
        Face::Idle => pill(app, ui, None, "", t("idle"), None),
    }
}

fn pill(app: &mut App, ui: &mut Ui, symbol: Option<&str>, main: &str, more: &str, share: Option<f32>) -> Vec2 {
    let th = app.th;
    let a = ui.fonts_mut(|f| f.layout_no_wrap(main.into(), bold(14.5), th.text));
    let b = ui.fonts_mut(|f| f.layout_no_wrap(more.into(), regular(14.5), th.dim));
    let gap = 10.0;
    let mut width = 30.0 + a.size().x + b.size().x;
    for there in [symbol.is_some() && !main.is_empty(), !main.is_empty() && !more.is_empty()] {
        width += if there { gap } else { 0.0 };
    }
    width += symbol.map_or(0.0, |_| 18.0) + share.map_or(0.0, |_| gap + 20.0);
    let size = vec2(width.round(), 38.0);
    let rect = Rect::from_min_size(pos2((ui.max_rect().center().x - size.x / 2.0).round(), ui.max_rect().top()), size);
    let r = ui.interact(rect, Id::unique("pill"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{main} {more}")));
    if r.clicked() {
        app.island.open = true;
    }
    let (mut x, y) = (rect.left() + 15.0, rect.center().y);
    if let Some(s) = symbol {
        art::put(ui, s, pos2(x + 9.0, y), 18.0, th.accent);
        x += 18.0 + gap;
    }
    if !main.is_empty() {
        ui.painter().galley(pos2(x, y - a.size().y / 2.0), a.clone(), th.text);
        x += a.size().x + gap;
    }
    if !more.is_empty() {
        ui.painter().galley(pos2(x, y - b.size().y / 2.0), b.clone(), th.dim);
        x += b.size().x + gap;
    }
    if let Some(s) = share {
        ring(ui, pos2(x + 10.0, y), 8.0, s, th.track, th.accent);
    }
    size
}

pub fn ring(ui: &Ui, center: egui::Pos2, radius: f32, share: f32, back: Color32, color: Color32) {
    let p = ui.painter();
    p.circle_stroke(center, radius, Stroke::new(3.0, back));
    let end = share.clamp(0.0, 1.0) * std::f32::consts::TAU;
    let n = (end * radius).ceil().max(2.0) as usize;
    let point = |i: usize| center + radius * Vec2::angled(end * i as f32 / n as f32 - std::f32::consts::FRAC_PI_2);
    if share > 0.0 {
        p.add(egui::Shape::line((0..=n).map(point).collect(), Stroke::new(3.0, color)));
    }
}

fn notice(app: &mut App, ui: &mut Ui) -> Vec2 {
    let th = app.th;
    let n = &app.notices[0];
    let (symbol, color) = match n.tone {
        Tone::Bad => ("triangle-alert", th.bad),
        Tone::Good => ("check", th.good),
        Tone::Info => ("info", th.accent),
    };
    let remedy = n.remedy.clone();
    let label = remedy.as_ref().map(App::remedy_label);
    let button = label.map_or(0.0, |l| ui.fonts_mut(|f| f.layout_no_wrap(l.into(), bold(14.5), th.text)).size().x + 38.0);
    let room = ui.max_rect().width() - 100.0 - button;
    let job =
        egui::text::LayoutJob::simple(n.text.clone(), regular(14.5), if n.tone == Tone::Bad { th.bad } else { th.text }, room);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let size = vec2((44.0 + galley.size().x + 14.0 + button + 38.0).round(), (galley.size().y + 26.0).max(48.0).round());
    let rect = Rect::from_min_size(pos2((ui.max_rect().center().x - size.x / 2.0).round(), ui.max_rect().top()), size);
    let y = rect.center().y;
    art::put(ui, symbol, pos2(rect.left() + 25.0, y), 18.0, color);
    ui.painter().galley(pos2(rect.left() + 44.0, y - galley.size().y / 2.0), galley, th.text);
    let right = Rect::from_min_max(pos2(rect.right() - button - 40.0, rect.top()), rect.max);
    let mut end = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        end = widgets::icon_button(ui, &th, "x", t("close")).clicked();
        if let (Some(l), Some(r)) = (label, remedy) {
            if widgets::button(ui, &th, "", l, Look::Main).clicked() {
                end = true;
                app.fix(r);
            }
        }
    });
    if end {
        app.notices.remove(0);
    }
    size
}

fn open(app: &mut App, ui: &mut Ui) -> Vec2 {
    let th = app.th;
    let width = 440.0;
    let top = ui.max_rect().top();
    let rect = Rect::from_min_size(pos2((ui.max_rect().center().x - width / 2.0).round(), top), vec2(width, 460.0));
    let mut inner =
        ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(16.0, 12.0))).layout(Layout::top_down(Align::Min)));
    let ui = &mut inner;
    ui.spacing_mut().item_spacing.y = 10.0;
    let busy = app.active().next().is_some();
    let (paused, running) = (app.ids(&[Status::Paused, Status::Failed]), app.ids(&[Status::Active, Status::Queued]));
    widgets::row(
        ui,
        |ui| {
            let text = if busy { rate(app.now.speed) } else { t("idle").into() };
            ui.label(egui::RichText::new(text).font(bold(19.0)));
        },
        |ui| {
            let mut act = None;
            if widgets::icon_button(ui, &th, "x", t("close")).clicked() {
                act = Some(0);
            }
            if ui.add_enabled_ui(!running.is_empty(), |ui| widgets::icon_button(ui, &th, "pause", t("pauseAll"))).inner.clicked()
            {
                act = Some(1);
            }
            if ui.add_enabled_ui(!paused.is_empty(), |ui| widgets::icon_button(ui, &th, "play", t("resumeAll"))).inner.clicked() {
                act = Some(2);
            }
            ui.data_mut(|d| d.insert_temp(Id::unique("island-act"), act));
        },
    );
    match ui.data_mut(|d| d.remove_temp::<Option<i32>>(Id::unique("island-act"))).flatten() {
        Some(0) => app.island.open = false,
        Some(1) => app.run(Ask::Pause { ids: running }),
        Some(2) => app.run(Ask::Resume { ids: paused }),
        _ => {}
    }
    let jobs: Vec<_> = app.active().cloned().collect();
    for i in jobs.iter().take(4) {
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let state = crate::list::describe(app, i);
        let head = Rect::from_min_size(line.min, vec2(line.width(), 20.0));
        let used = widgets::paint_line(ui, head, Align::Max, state.split(" · ").next().unwrap_or(""), regular(14.0), th.dim);
        widgets::paint_line(
            ui,
            Rect::from_min_max(head.min, pos2(head.right() - used - 14.0, head.bottom())),
            Align::Min,
            &i.file_name,
            regular(14.5),
            th.text,
        );
        crate::list::bar(ui, app, i, Rect::from_min_size(pos2(line.left(), line.bottom() - 4.0), vec2(line.width(), 4.0)));
    }
    if jobs.len() > 4 {
        widgets::hint(ui, &th, &tf("nMore", &[&(jobs.len() - 4).to_string()]));
    }
    let seeding = app.items.values().filter(|i| i.seeding).count();
    if seeding > 0 {
        widgets::hint(ui, &th, &format!("{}, {}", tf("nSeeding", &[&seeding.to_string()]), tf("uploads", &[&rate(app.now.up)])));
    }
    ui.horizontal(|ui| {
        let half = (ui.available_width() - 8.0) / 2.0;
        let on = app.settings.limit_enabled;
        let label = if on { tf("limitOn", &[&rate(app.settings.speed_limit)]) } else { t("limitOff").into() };
        if widgets::button_in(ui, &th, "gauge", &label, Look::Plain, Some(half)).clicked() {
            app.change(|s| s.limit_enabled = !on);
        }
        if widgets::button_in(ui, &th, "plus", t("add"), Look::Main, Some(half)).clicked() {
            app.open_add(Vec::new());
        }
    });
    vec2(width, (ui.min_rect().bottom() - top + 14.0).round())
}

/// Where dialogs start.
pub fn origin(app: &App, ctx: &egui::Context) -> egui::Pos2 {
    app.island.rect.map_or_else(|| ctx.content_rect().center_top(), |r| r.center())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spring_settles_at_any_frame_rate() {
        for rate in [30.0, 60.0, 165.0, 1000.0] {
            let mut s = Spring { at: 80.0, speed: 0.0 };
            let (mut time, mut top) = (0.0, 0.0f32);
            while s.step(440.0, 1.0 / rate, false) {
                time += 1.0 / rate;
                top = top.max(s.at);
                assert!(time < 1.5, "too slow at {rate}");
            }
            assert!(s.at == 440.0 && top < 475.0, "overshoots to {top} at {rate}");
        }
    }
}
