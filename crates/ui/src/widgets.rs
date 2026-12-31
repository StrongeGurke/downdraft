//! The few building blocks everything is made of.

use crate::{
    art,
    text::t,
    theme::{bold, mix, regular, Theme},
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Layout, Margin, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Main,
    Danger,
}

/// Text on one line that ends with an ellipsis if there is no room.
pub fn line(ui: &mut Ui, text: &str, font: FontId, color: Color32, width: f32) -> Response {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.label(job)
}

/// Paints such a line at a place. Returns its width.
pub fn paint_line(ui: &Ui, at: Rect, align: Align, text: &str, font: FontId, color: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(at.width().max(0.0));
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let x = match align {
        Align::Max => at.right() - galley.size().x,
        Align::Center => at.center().x - galley.size().x / 2.0,
        Align::Min => at.left(),
    };
    let width = galley.size().x;
    ui.painter().galley(pos2(x, at.center().y - galley.size().y / 2.0), galley, color);
    width
}

pub fn button(ui: &mut Ui, th: &Theme, symbol: &str, text: &str, look: Look) -> Response {
    button_in(ui, th, symbol, text, look, None)
}

/// A button of a given width, or as wide as its contents.
pub fn button_in(ui: &mut Ui, th: &Theme, symbol: &str, text: &str, look: Look, width: Option<f32>) -> Response {
    let on = ui.is_enabled();
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.into(), bold(14.5), th.text));
    let symbol_width = if symbol.is_empty() {
        0.0
    } else if text.is_empty() {
        18.0
    } else {
        26.0
    };
    let inner = symbol_width + galley.size().x;
    let (rect, r) = ui.allocate_exact_size(vec2(width.unwrap_or(inner + 28.0), 34.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, text));
    let (fill, ink) = match look {
        Look::Main => (th.accent, th.on_accent),
        Look::Plain => (th.raised, th.text),
        Look::Danger => (th.raised, th.bad),
    };
    let fill = if on && r.is_pointer_button_down_on() {
        mix(fill, th.text, 0.16)
    } else if on && r.hovered() {
        mix(fill, th.text, 0.08)
    } else {
        fill
    };
    let fade = |c: Color32| if on { c } else { mix(th.panel, c, 0.45) };
    ui.painter().rect_filled(rect, 8.0, fade(fill));
    if look != Look::Main {
        ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, th.line), StrokeKind::Inside);
    }
    focus(ui, th, &r, 8.0);
    let mut x = rect.center().x - inner / 2.0;
    if !symbol.is_empty() {
        art::put(ui, symbol, pos2(x + 9.0, rect.center().y), 18.0, fade(ink));
        x += symbol_width;
    }
    ui.painter().galley_with_override_text_color(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fade(ink));
    r
}

/// Shows where the keyboard is.
pub fn focus(ui: &Ui, th: &Theme, r: &Response, radius: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.0), radius + 2.0, Stroke::new(2.0, th.accent), StrokeKind::Outside);
    }
}

pub fn icon_button(ui: &mut Ui, th: &Theme, symbol: &str, tip: &str) -> Response {
    let on = ui.is_enabled();
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
    if on && r.hovered() {
        ui.painter().rect_filled(rect, 8.0, th.hover);
    }
    focus(ui, th, &r, 8.0);
    let color = if !on {
        mix(th.panel, th.dim, 0.4)
    } else if r.hovered() {
        th.text
    } else {
        th.dim
    };
    art::put(ui, symbol, rect.center(), 18.0, color);
    r.on_hover_text(tip)
}

pub fn link(ui: &mut Ui, th: &Theme, text: &str) -> Response {
    let r = ui.add(egui::Label::new(egui::RichText::new(text).font(bold(14.5)).color(th.accent)).sense(Sense::click()));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, text));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn hint(ui: &mut Ui, th: &Theme, text: &str) {
    ui.label(egui::RichText::new(text).font(regular(13.5)).color(th.dim));
}

pub fn colored(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(egui::RichText::new(text).color(color));
}

pub fn title(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    let r = ui.label(egui::RichText::new(text).font(bold(16.5)));
    found(ui, text, r.rect);
}

fn seek_id() -> egui::Id {
    egui::Id::unique("sought-setting")
}

/// The setting with this name is scrolled to and marked.
pub fn seek(ctx: &egui::Context, label: Option<&str>) {
    ctx.data_mut(|d| match label {
        Some(label) => {
            d.insert_temp(seek_id(), (label.to_owned(), 2_u8));
        }
        None => d.remove::<(String, u8)>(seek_id()),
    });
}

fn found(ui: &mut Ui, label: &str, rect: Rect) {
    let Some((sought, scrolls)) = ui.data(|d| d.get_temp::<(String, u8)>(seek_id())) else { return };
    if sought != label {
        return;
    }
    // Twice, because the page is only measured after the first time.
    if scrolls > 0 {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
        ui.data_mut(|d| d.insert_temp(seek_id(), (sought, scrolls - 1)));
        ui.ctx().request_repaint();
    }
    let mark = Rect::from_min_max(pos2(rect.left() - 9.0, rect.top()), pos2(rect.left() - 6.0, rect.bottom()));
    ui.painter().rect_filled(mark, 1.0, ui.visuals().selection.stroke.color);
}

/// A switch with its label and an explanation. Returns whether it was used.
pub fn toggle(ui: &mut Ui, th: &Theme, on: &mut bool, label: &str, explanation: &str) -> bool {
    let width = ui.available_width();
    let texts = width - 56.0;
    let wrap = |text: &str, font, color| egui::text::LayoutJob::simple(text.to_owned(), font, color, texts);
    let a = ui.fonts_mut(|f| f.layout_job(wrap(label, regular(14.5), th.text)));
    let b = (!explanation.is_empty()).then(|| ui.fonts_mut(|f| f.layout_job(wrap(explanation, regular(13.0), th.dim))));
    let height = a.size().y + b.as_ref().map_or(0.0, |b| b.size().y + 1.0);
    let (rect, mut r) = ui.allocate_exact_size(vec2(width, (height + 10.0).max(34.0)), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, label));
    found(ui, label, rect);
    let p = ui.painter();
    let mut y = rect.center().y - height / 2.0;
    p.galley(pos2(rect.left(), y), a.clone(), th.text);
    y += a.size().y + 1.0;
    if let Some(b) = b {
        p.galley(pos2(rect.left(), y), b, th.dim);
    }
    let track = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(40.0, 22.0));
    p.rect_filled(track, 11.0, if *on { th.accent } else { th.track });
    let x = if *on { track.right() - 11.0 } else { track.left() + 11.0 };
    p.circle_filled(pos2(x, track.center().y), 8.0, if *on { th.on_accent } else { th.knob });
    if r.has_focus() {
        p.rect_stroke(track.expand(2.0), 13.0, Stroke::new(2.0, th.accent), StrokeKind::Outside);
    }
    r.changed()
}

/// A few choices next to each other.
pub fn segments<T: PartialEq + Clone>(ui: &mut Ui, th: &Theme, value: &mut T, options: &[(T, String)]) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, th.bg);
    let inner = rect.shrink(3.0);
    let width = (inner.width() - 3.0 * (options.len() as f32 - 1.0)) / options.len() as f32;
    let mut changed = false;
    for (i, (v, label)) in options.iter().enumerate() {
        let one = Rect::from_min_size(pos2(inner.left() + i as f32 * (width + 3.0), inner.top()), vec2(width, inner.height()));
        let r = ui.interact(one, ui.unique_id().with(("segment", i, label)), Sense::click());
        let on = *value == *v;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
        if on {
            ui.painter().rect_filled(one, 8.0, th.raised);
            ui.painter().rect_stroke(one, 8.0, Stroke::new(1.0, th.line), StrokeKind::Inside);
        }
        focus(ui, th, &r, 8.0);
        paint_line(
            ui,
            one.shrink2(vec2(6.0, 0.0)),
            Align::Center,
            label,
            bold(14.0),
            if on || r.hovered() { th.text } else { th.dim },
        );
        if r.clicked() && !on {
            *value = v.clone();
            changed = true;
        }
    }
    changed
}

/// A list that opens on a click.
pub fn select<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    options: &[(T, String)],
) -> bool {
    let current = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1.as_str());
    let mut changed = false;
    let r = egui::ComboBox::from_id_salt(id).width(ui.available_width()).truncate().selected_text(current).show_ui(ui, |ui| {
        for (v, label) in options {
            if ui.selectable_label(*value == *v, label).clicked() && *value != *v {
                *value = v.clone();
                changed = true;
            }
        }
    });
    named(ui, r.response, current);
    changed
}

/// A label above something.
pub fn field<R>(ui: &mut Ui, th: &Theme, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let shown = ui.label(egui::RichText::new(label).font(regular(13.5)).color(th.dim));
        found(ui, label, shown.rect);
        let name = shown.id;
        let before: Option<egui::Id> = ui.data_mut(|d| d.get_temp(label_id())).flatten();
        ui.data_mut(|d| d.insert_temp(label_id(), Some(name)));
        let r = add(ui);
        ui.data_mut(|d| d.insert_temp(label_id(), before));
        r
    })
    .inner
}

fn label_id() -> egui::Id {
    egui::Id::unique("label of the field")
}

/// Tells screen readers what a field is for: the label above it, or its hint.
pub fn named(ui: &Ui, r: Response, hint: &str) -> Response {
    match ui.data_mut(|d| d.get_temp::<Option<egui::Id>>(label_id())).flatten() {
        Some(label) => r.labelled_by(label),
        None if hint.is_empty() => r,
        None => r.accessible_name(hint),
    }
}

/// Two columns of equal width.
pub fn halves(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    parted(ui, 14.0, left, right);
}

/// Two columns with a gap between them.
pub fn parted(ui: &mut Ui, gap: f32, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        let inner = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing.x = gap;
        ui.columns(2, |c| {
            c.iter_mut().for_each(|c| c.spacing_mut().item_spacing = inner);
            left(&mut c[0]);
            right(&mut c[1]);
        });
    });
}

pub fn input(ui: &mut Ui, text: &mut String, placeholder: &str) -> Response {
    let width = ui.available_width();
    let edit = egui::TextEdit::singleline(text).hint_text(placeholder);
    let r = ui.add_sized([width, 34.0], edit.margin(Margin::symmetric(10, 6)).align(egui::Align2::LEFT_CENTER));
    named(ui, r, placeholder)
}

pub fn password(ui: &mut Ui, text: &mut String, placeholder: &str) -> Response {
    let width = ui.available_width();
    let edit = egui::TextEdit::singleline(text).password(true).hint_text(placeholder);
    let r = ui.add_sized([width, 34.0], edit.margin(Margin::symmetric(10, 6)).align(egui::Align2::LEFT_CENTER));
    named(ui, r, placeholder)
}

pub fn lines(ui: &mut Ui, text: &mut String, rows: usize, placeholder: &str) -> Response {
    let edit = egui::TextEdit::multiline(text).desired_width(ui.available_width()).desired_rows(rows).hint_text(placeholder);
    let r = ui.add(edit.margin(Margin::symmetric(10, 8)));
    named(ui, r, placeholder)
}

/// A whole number that is only taken over when it is complete.
pub fn number(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: u64,
    range: std::ops::RangeInclusive<u64>,
) -> Option<u64> {
    let id = ui.unique_id().with(id);
    let mut text = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.to_string());
    let r = input(ui, &mut text, "");
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    let was = ui.data_mut(|d| d.remove_temp::<String>(id));
    let new = was.and(text.trim().parse::<u64>().ok())?.clamp(*range.start(), *range.end());
    (r.lost_focus() && new != value).then_some(new)
}

/// Text that is only taken over when the field is left.
pub fn setting(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, value: &str, placeholder: &str) -> Option<String> {
    let id = ui.unique_id().with(id);
    let mut text = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.to_owned());
    let r = input(ui, &mut text, placeholder);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|d| d.remove_temp::<String>(id));
    (r.lost_focus() && text.trim() != value).then(|| text.trim().to_owned())
}

pub fn card<R>(ui: &mut Ui, th: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(mix(th.panel, th.raised, 0.45))
        .stroke(Stroke::new(1.0, th.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A row with things at the left and at the right.
pub fn row(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, 34.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        right(ui);
        let rest = ui.available_size();
        ui.allocate_ui_with_layout(rest, Layout::left_to_right(Align::Center), |ui| {
            ui.shrink_clip_rect(ui.max_rect().expand2(vec2(3.0, 8.0)));
            left(ui);
        });
    });
}

pub fn chip(ui: &mut Ui, th: &Theme, text: &str) {
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.into(), regular(12.5), th.dim));
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 18.0, 22.0), Sense::hover());
    ui.painter().rect_filled(rect, 11.0, th.track);
    ui.painter().galley(pos2(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0), galley, th.dim);
}

/// Something is going on and nobody knows for how long.
pub fn wait(ui: &mut Ui, th: &Theme, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(16.0).color(th.accent));
        ui.label(egui::RichText::new(text).color(th.dim));
    });
}

/// Bars for values over time, the newest at the right.
pub fn graph(ui: &Ui, rect: Rect, bars: &[f32], count: usize, line: &[f32], color: Color32, line_color: Color32) {
    let ppp = ui.pixels_per_point();
    let step = (rect.width() * ppp / count as f32).max(2.0).floor();
    let gap = (step * 0.28).round().max(1.0);
    let top = bars.iter().chain(line).copied().fold(1.0, f32::max) * 1.08;
    let right = (rect.right() * ppp).round();
    let bottom = (rect.bottom() * ppp).round();
    let y = |v: f32| bottom - (v / top * rect.height() * ppp).round();
    let p = ui.painter().with_clip_rect(rect);
    for (i, &v) in bars.iter().rev().enumerate() {
        let x = right - (i as f32 + 1.0) * step;
        if v > 0.0 {
            p.rect_filled(
                Rect::from_min_max(pos2(x / ppp, y(v).min(bottom - 1.0) / ppp), pos2((x + step - gap) / ppp, bottom / ppp)),
                0.0,
                color,
            );
        }
    }
    if line.iter().any(|&v| v > 0.0) {
        let points = line
            .iter()
            .rev()
            .enumerate()
            .map(|(i, &v)| pos2((right - (i as f32 + 0.5) * step) / ppp, y(v).min(bottom - 1.0) / ppp));
        p.add(egui::Shape::line(points.collect(), Stroke::new(1.5, line_color)));
    }
}

/// Facts as label and value, both on one baseline.
pub fn facts(ui: &mut Ui, th: &Theme, list: &[(&str, String)]) {
    for (label, value) in list.iter().filter(|f| !f.1.is_empty()) {
        let width = ui.available_width();
        let name = ui.fonts_mut(|f| f.layout_no_wrap((*label).into(), regular(14.0), th.dim));
        let (rect, r) = ui.allocate_exact_size(vec2(width, 21.0), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{label}: {value}")));
        focus(ui, th, &r, 4.0);
        let used = name.size().x + 14.0;
        ui.painter().galley(pos2(rect.left(), rect.center().y - name.size().y / 2.0), name, th.dim);
        let place = Rect::from_min_max(pos2(rect.left() + used, rect.top()), rect.max);
        paint_line(ui, place, Align::Max, value, regular(14.0), th.text);
        r.on_hover_text(value).context_menu(|ui| {
            if ui.button(t("copyValue")).clicked() {
                ui.ctx().copy_text(value.clone());
                ui.close();
            }
        });
    }
}

pub fn centered(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
}
