//! Colours, fonts and the look of standard elements.

use eframe::egui::{
    self,
    epaint::{
        text::{HintingTarget, SmoothHinting},
        Shadow,
    },
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Stroke, TextStyle,
};
use std::sync::Arc;

/// Accents as hues.
pub const ACCENTS: [(&str, f32); 7] =
    [("leaf", 155.0), ("teal", 195.0), ("sky", 245.0), ("violet", 295.0), ("rose", 5.0), ("ember", 45.0), ("sun", 85.0)];

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub accent: Color32,
    pub soft: Color32,
    pub on_accent: Color32,
    pub bg: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub track: Color32,
    pub text: Color32,
    /// Of a switch that is off.
    pub knob: Color32,
    pub dim: Color32,
    pub bad: Color32,
    pub good: Color32,
    pub gold: Color32,
}

/// Perceptually even colours, as in CSS.
pub fn oklch(l: f32, c: f32, hue: f32) -> Color32 {
    let (sin, cos) = hue.to_radians().sin_cos();
    let (a, b) = (c * cos, c * sin);
    let cube = |x: f32| x * x * x;
    let (l1, m1, s1) = (
        cube(l + 0.396_337_78 * a + 0.215_803_76 * b),
        cube(l - 0.105_561_346 * a - 0.063_854_17 * b),
        cube(l - 0.089_484_18 * a - 1.291_485_5 * b),
    );
    let channel = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let x = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (x * 255.0).round() as u8
    };
    Color32::from_rgb(
        channel(4.076_741_7 * l1 - 3.307_711_6 * m1 + 0.230_969_94 * s1),
        channel(-1.268_438 * l1 + 2.609_757_4 * m1 - 0.341_319_4 * s1),
        channel(-0.004_196_086_3 * l1 - 0.703_418_6 * m1 + 1.707_614_7 * s1),
    )
}

impl Theme {
    pub fn new(dark: bool, accent: &str) -> Self {
        let hue = ACCENTS.iter().find(|a| a.0 == accent).map_or(155.0, |a| a.1);
        let ink = |l, c| oklch(l, c, 285.0);
        let (l, c) = if dark { (0.82, 0.135) } else { (0.525, 0.125) };
        let main = oklch(l, c, hue);
        if dark {
            let panel = ink(0.236, 0.025);
            Self {
                dark,
                accent: main,
                soft: mix(panel, main, 0.17),
                on_accent: oklch(0.2, 0.04, hue),
                bg: ink(0.198, 0.022),
                panel,
                raised: ink(0.288, 0.029),
                line: ink(0.325, 0.03),
                hover: ink(0.268, 0.027),
                track: ink(0.32, 0.03),
                text: ink(0.955, 0.008),
                knob: ink(0.955, 0.008),
                dim: ink(0.745, 0.022),
                bad: oklch(0.75, 0.14, 20.0),
                good: oklch(0.82, 0.135, 155.0),
                gold: oklch(0.82, 0.12, 85.0),
            }
        } else {
            let panel = ink(0.987, 0.004);
            Self {
                dark,
                accent: main,
                soft: mix(panel, main, 0.17),
                on_accent: ink(0.99, 0.005),
                bg: ink(0.95, 0.01),
                panel,
                raised: Color32::WHITE,
                line: ink(0.89, 0.014),
                hover: ink(0.955, 0.008),
                track: ink(0.9, 0.014),
                text: ink(0.26, 0.035),
                knob: Color32::WHITE,
                dim: ink(0.47, 0.03),
                bad: oklch(0.54, 0.18, 22.0),
                good: oklch(0.55, 0.125, 155.0),
                gold: oklch(0.6, 0.12, 85.0),
            }
        }
    }

    /// A colour of its own for a kind of thing, equally bright as the accent.
    pub fn tint(&self, hue: f32) -> Color32 {
        if self.dark {
            oklch(0.82, 0.12, hue)
        } else {
            oklch(0.5, 0.125, hue)
        }
    }

    pub fn tile(&self, hue: f32) -> Color32 {
        mix(self.panel, self.tint(hue), 0.18)
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        // Avoid fractional glyph variants, which soften small text on low-DPI
        // displays. The font faces below also use horizontal grid-fitting.
        v.text_options.font_hinting = true;
        v.text_options.subpixel_binning = false;
        v.override_text_color = Some(self.text);
        v.weak_text_color = Some(self.dim);
        v.hyperlink_color = self.accent;
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.bg;
        v.text_edit_bg_color = Some(self.bg);
        v.selection.bg_fill = mix(self.bg, self.accent, 0.35);
        v.selection.stroke = Stroke::new(1.0, self.accent);
        v.window_stroke = Stroke::new(1.0, self.line);
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(90) };
        v.menu_corner_radius = CornerRadius::same(10);
        let round = CornerRadius::same(8);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, self.panel),
            (&mut v.widgets.inactive, self.raised),
            (&mut v.widgets.hovered, mix(self.raised, self.text, 0.08)),
            (&mut v.widgets.active, mix(self.raised, self.text, 0.12)),
            (&mut v.widgets.open, self.raised),
        ] {
            w.corner_radius = round;
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, self.line);
            w.fg_stroke = Stroke::new(1.0, self.text);
            // Nothing grows or moves under the pointer.
            w.expansion = 0.0;
        }
        ctx.set_visuals(v);
        ctx.all_styles_mut(|s| {
            s.animation_time = 0.0;
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
            s.spacing.interact_size = egui::vec2(34.0, 34.0);
            s.spacing.combo_width = 100.0;
            s.spacing.scroll = egui::style::ScrollStyle {
                bar_width: 6.0,
                floating_allocated_width: 10.0,
                ..egui::style::ScrollStyle::floating()
            };
            s.interaction.selectable_labels = false;
            s.interaction.tooltip_delay = 0.4;
            for (style, size) in
                [(TextStyle::Body, 14.5), (TextStyle::Button, 14.5), (TextStyle::Small, 13.0), (TextStyle::Heading, 20.0)]
            {
                let family =
                    if matches!(style, TextStyle::Body | TextStyle::Small) { FontFamily::Proportional } else { bold_family() };
                s.text_styles.insert(style, FontId::new(size, family));
            }
        });
    }
}

pub fn mix(a: Color32, b: Color32, share: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * share).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Headings keep the serif face of the logo; at small sizes it gives way to the
/// interface face.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, if size >= 18.0 { FontFamily::Name("display".into()) } else { bold_family() })
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// A face that comes with Windows. It is hinted for low resolutions, and
/// nothing of it is shipped with the app.
///
/// Only `Mono` fits its outlines horizontally too; the smooth targets leave
/// the stems grey. The patched epaint also spaces it by the hinted widths.
fn crisp(data: FontData, hinting_target: HintingTarget) -> FontData {
    data.tweak(FontTweak { hinting: Some(true), hinting_target, subpixel_binning: Some(false), ..Default::default() })
}

fn system_font(file: &str) -> Option<FontData> {
    let windows = std::env::var_os("WINDIR")?;
    std::fs::read(std::path::Path::new(&windows).join("Fonts").join(file))
        .ok()
        .map(FontData::from_owned)
        .map(|d| crisp(d, HintingTarget::Mono))
}

pub fn fonts(ctx: &egui::Context, serif: bool) {
    let mut f = FontDefinitions::empty();
    let serif_regular = FontData::from_static(include_bytes!("../assets/SourceSerif4-Regular.ttf"));
    let serif_bold = FontData::from_static(include_bytes!("../assets/SourceSerif4-Semibold.ttf"));
    for (name, data) in [("serif", serif_regular), ("serif-bold", serif_bold)] {
        // The serif is not made for full hinting and would space unevenly.
        let smooth =
            HintingTarget::Smooth(SmoothHinting { light: false, symmetric_rendering: false, preserve_linear_metrics: false });
        f.font_data.insert(name.into(), Arc::new(crisp(data, smooth)));
    }
    // The serif faces stay behind the system ones, for Windows without them.
    let mut family = |name: FontFamily, system: &str, fallback: &str| {
        let mut faces = vec![fallback.to_owned()];
        if let Some(data) = (!serif).then(|| system_font(system)).flatten() {
            f.font_data.insert(system.into(), Arc::new(data));
            faces.insert(0, system.into());
        }
        f.families.insert(name, faces);
    };
    family(FontFamily::Proportional, "segoeui.ttf", "serif");
    family(FontFamily::Monospace, "segoeui.ttf", "serif");
    family(bold_family(), "seguisb.ttf", "serif-bold");
    f.families.insert(FontFamily::Name("display".into()), vec!["serif-bold".into()]);
    ctx.set_fonts(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_fonts_use_crisp_antialiased_hinting() {
        let tweak = crisp(FontData::from_static(b"font fixture"), HintingTarget::Mono).tweak;
        assert_eq!(tweak.hinting, Some(true));
        assert_eq!(tweak.hinting_target, HintingTarget::Mono);
        assert_eq!(tweak.subpixel_binning, Some(false));
    }

    #[test]
    fn converts_colours_like_a_browser() {
        assert_eq!(oklch(1.0, 0.0, 0.0), Color32::WHITE);
        // oklch(62.8% 0.2577 29.23) is pure red.
        let red = oklch(0.628, 0.2577, 29.23);
        assert!(red.r() >= 254 && red.g() <= 2 && red.b() <= 2, "{red:?}");
    }

    #[test]
    fn texts_can_be_read_everywhere() {
        let light = |c: Color32| {
            let f = |v: u8| (f32::from(v) / 255.0).powf(2.2);
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b()) + 0.05
        };
        for dark in [true, false] {
            for (name, hue) in ACCENTS {
                let t = Theme::new(dark, name);
                for (a, b) in [
                    (t.text, t.panel),
                    (t.dim, t.panel),
                    (t.dim, t.bg),
                    (t.bad, t.panel),
                    (t.on_accent, t.accent),
                    (t.text, t.soft),
                    (t.tint(hue), t.tile(hue)),
                ] {
                    let (x, y) = (light(a).max(light(b)), light(a).min(light(b)));
                    assert!(x / y >= 3.9, "{name} dark {dark}: {:.1}", x / y);
                }
            }
        }
    }
}
