//! Symbols, flags and logos. All of them are part of the program; pictures of
//! other sites arrive as small PNG files from the engine.

use crate::{icons::ICONS, theme::Theme};
use downdraft_engine::{Id, Item, Kind};
use eframe::egui::{self, vec2, Color32, Image, ImageSource, Rect, TextureHandle, TextureOptions, Ui, Vec2};
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

/// Names of ours for some symbols.
fn alias(name: &str) -> &str {
    match name {
        "all" => "list",
        "active" => "arrow-down-to-line",
        "unfinished" => "clock",
        "completed" => "check",
        "failed" => "triangle-alert",
        "video" => "film",
        "audio" => "music",
        "document" => "file-text",
        "program" => "app-window",
        "ebook" => "book-open",
        "disk" => "disc-3",
        "subtitle" => "captions",
        "font" => "type",
        "data" => "database",
        "model" => "box",
        "torrent" => "magnet",
        "queue" => "layers",
        n if ICONS.binary_search_by(|i| i.0.cmp(n)).is_ok() => n,
        _ => "file",
    }
}

/// Some symbols are drawn at an angle or off centre; these sit straight.
fn adjust(name: &str) -> &'static str {
    match name {
        "magnet" => "rotate(-45 12 12)",
        "check" | "folder" | "gauge" => "translate(0 .5)",
        "cloud-download" | "cloud-upload" => "translate(0 -.5)",
        "play" => "translate(-.5 0)",
        _ => "",
    }
}

type Pictures = LazyLock<Mutex<HashMap<String, Arc<[u8]>>>>;
static MADE: Pictures = LazyLock::new(Mutex::default);

fn svg(uri: String, make: impl FnOnce() -> String) -> Image<'static> {
    let bytes = MADE.lock().unwrap().entry(uri.clone()).or_insert_with(|| make().into_bytes().into()).clone();
    Image::new(ImageSource::Bytes { uri: Cow::Owned(uri), bytes: egui::load::Bytes::Shared(bytes) })
}

/// White, so that any colour can be laid over it.
pub fn icon(name: &str, size: f32, color: Color32) -> Image<'static> {
    let name = alias(name);
    svg(format!("bytes://icon-{name}.svg"), || {
        let raw = ICONS.binary_search_by(|i| i.0.cmp(name)).map_or("", |i| ICONS[i].1);
        let body = raw.split_once("<svg").and_then(|(_, r)| r.split_once('>')).map_or("", |(_, r)| r).replace("</svg>", "");
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><g transform="{}">{}</g></svg>"##,
            adjust(name),
            body.replace("currentColor", "#fff")
        )
    })
    .fit_to_exact_size(Vec2::splat(size))
    .tint(color)
}

/// Draws a symbol centred at a point.
pub fn put(ui: &Ui, name: &str, center: egui::Pos2, size: f32, color: Color32) {
    // Whole pixels keep thin lines sharp.
    let p = ui.pixels_per_point();
    let min = ((center - Vec2::splat(size / 2.0)).to_vec2() * p).round() / p;
    icon(name, size, color).paint_at(ui, Rect::from_min_size(min.to_pos2(), Vec2::splat(size)));
}

struct Logo {
    name: &'static str,
    color: Color32,
    path: &'static str,
}

/// Logos by domain, from Simple Icons (CC0).
static LOGOS: LazyLock<HashMap<&str, Arc<Logo>>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for line in include_str!("../assets/logos.tsv").lines() {
        let f: Vec<&'static str> = line.split('\t').collect();
        let hex = u32::from_str_radix(f[1], 16).unwrap_or(0x80_80_80);
        let color = Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
        let logo = Arc::new(Logo { name: f[0], color, path: f[3] });
        for host in f[2].split(',') {
            map.insert(host, logo.clone());
        }
    }
    map
});

/// The logo of a host or of the domain it belongs to: `rr3.youtube.com` has
/// that of YouTube, but `notyoutube.com` has none.
fn known(host: &str) -> Option<&'static Arc<Logo>> {
    let mut rest = host;
    loop {
        if let Some(l) = LOGOS.get(rest) {
            return Some(l);
        }
        rest = rest.split_once('.')?.1;
    }
}

pub fn has_logo(host: &str) -> bool {
    known(host).is_some()
}

/// Colour that belongs to a kind of file.
pub fn hue(kind: &str) -> f32 {
    match kind {
        "video" => 300.0,
        "audio" => 350.0,
        "image" | "unfinished" => 85.0,
        "document" | "all" => 245.0,
        "ebook" => 65.0,
        "archive" | "usenet" => 45.0,
        "disk" => 200.0,
        "program" | "queue" => 265.0,
        "subtitle" => 175.0,
        "font" => 325.0,
        "data" => 215.0,
        "model" => 130.0,
        "torrent" | "active" => 155.0,
        "cloud" => 230.0,
        "completed" => 195.0,
        "failed" => 20.0,
        _ => 280.0,
    }
}

/// Pictures that came from the sites themselves.
#[derive(Default)]
pub struct Fetched {
    by_site: HashMap<String, Option<TextureHandle>>,
    asked: std::collections::HashSet<Id>,
    flags: Option<TextureHandle>,
}

impl Fetched {
    /// Whether the engine should be asked for the logo of a download.
    pub fn wanted(&mut self, item: &Item) -> bool {
        let site = &item.info.site;
        !site.is_empty() && !has_logo(site) && !self.by_site.contains_key(site) && self.asked.insert(item.id)
    }

    pub fn arrived(&mut self, ctx: &egui::Context, site: String, png: Option<&[u8]>) {
        let texture = png.and_then(|b| image::load_from_memory(b).ok()).map(|i| {
            let i = i.to_rgba8();
            let size = [i.width() as usize, i.height() as usize];
            ctx.load_texture(format!("logo-{site}"), egui::ColorImage::from_rgba_unmultiplied(size, &i), TextureOptions::LINEAR)
        });
        self.by_site.insert(site, texture);
    }

    pub fn forget(&mut self) {
        self.by_site.clear();
        self.asked.clear();
    }

    /// The tile in front of a download: the logo of its source, otherwise the
    /// first letter of the site, otherwise a symbol for the kind of file.
    pub fn tile(&self, ui: &Ui, th: &Theme, rect: Rect, item: &Item) {
        let site = item.info.site.as_str();
        let p = ui.painter();
        let radius = rect.width() * 0.22;
        if let Some(l) = known(site) {
            let light = 0.3 * f32::from(l.color.r()) + 0.59 * f32::from(l.color.g()) + 0.11 * f32::from(l.color.b());
            p.rect_filled(rect, radius, l.color);
            let ink = if light > 170.0 { Color32::from_gray(20) } else { Color32::WHITE };
            let side = rect.width() * 0.56;
            svg(format!("bytes://logo-{}.svg", l.name), || {
                format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#fff"><path d="{}"/></svg>"##, l.path)
            })
            .fit_to_exact_size(Vec2::splat(side))
            .tint(ink)
            .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(side)));
            return;
        }
        if let Some(Some(t)) = self.by_site.get(site) {
            p.rect_filled(rect, radius, th.raised);
            let s = t.resolution_vec2();
            let fit = s * (rect.width() * 0.66 / s.x.max(s.y));
            p.image(
                t.id(),
                Rect::from_center_size(rect.center(), fit),
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            return;
        }
        let letter = downdraft_engine::site(site).chars().next().filter(|c| c.is_alphabetic());
        if let Some(c) = letter {
            // The same site always gets the same colour.
            let sum = site.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b.into()));
            let hue = (sum % 12) as f32 * 30.0;
            p.rect_filled(rect, radius, th.tile(hue));
            p.text(
                rect.center() - vec2(0.0, 0.5),
                egui::Align2::CENTER_CENTER,
                c.to_uppercase(),
                crate::theme::bold(rect.width() * 0.46),
                th.tint(hue),
            );
            return;
        }
        let name = match item.kind {
            Kind::Torrent => "torrent",
            Kind::Usenet => "newspaper",
            Kind::Remote => "cloud",
            Kind::Video => "clapperboard",
            _ => item.category.as_str(),
        };
        let hue = hue(match item.kind {
            Kind::Torrent => "torrent",
            Kind::Usenet => "usenet",
            Kind::Remote => "cloud",
            _ => &item.category,
        });
        p.rect_filled(rect, radius, th.tile(hue));
        put(ui, name, rect.center(), rect.width() * 0.46, th.tint(hue));
    }

    /// Flag of a country in the space of a line of text.
    pub fn flag(&mut self, ui: &Ui, rect: Rect, code: &str) -> bool {
        let Some(i) = flag_index(code) else { return false };
        let sheet = self.flags.get_or_insert_with(|| {
            let i = image::load_from_memory(include_bytes!("../assets/flags.png"))
                .expect("the flags are part of the program")
                .to_rgba8();
            let size = [i.width() as usize, i.height() as usize];
            ui.ctx().load_texture("flags", egui::ColorImage::from_rgba_unmultiplied(size, &i), TextureOptions::LINEAR)
        });
        let rows = sheet.resolution()[1] as f32 / 30.0;
        let (x, y) = ((i % 16) as f32, (i / 16) as f32);
        // Half a pixel of distance to the neighbours.
        let (dx, dy) = (0.5 / 640.0, 0.5 / (rows * 30.0));
        let uv = Rect::from_min_max(
            egui::pos2(x / 16.0 + dx, y / rows + dy),
            egui::pos2((x + 1.0) / 16.0 - dx, (y + 1.0) / rows - dy),
        );
        ui.painter().image(sheet.id(), rect, uv, Color32::WHITE);
        true
    }
}

/// Position on the sheet, sixteen in a row, sorted by code.
fn flag_index(code: &str) -> Option<usize> {
    let all = include_str!("../assets/flags.txt");
    (code.len() == 2).then(|| all.as_bytes().chunks(2).position(|c| c == code.as_bytes()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_logos_by_domain() {
        for (host, name) in [
            ("youtube.com", "youtube"),
            ("rr3---sn.youtube.com", "youtube"),
            ("music.youtube.com", "youtubemusic"),
            ("objects.githubusercontent.com", "github"),
        ] {
            assert_eq!(known(host).map(|l| l.name), Some(name), "{host}");
        }
        for host in ["notyoutube.com", "youtube.com.evil.example", "", "com", "127.0.0.1"] {
            assert!(known(host).is_none(), "{host}");
        }
    }

    #[test]
    fn asks_only_once_and_never_for_included_logos() {
        let mut f = Fetched::default();
        let item = |id, site: &str| {
            let mut i = Item { id, ..Item::default() };
            i.info.site = site.into();
            i
        };
        assert!(!f.wanted(&item(1, "youtube.com")) && !f.wanted(&item(2, "")));
        assert!(f.wanted(&item(3, "a.example")) && !f.wanted(&item(3, "a.example")));
        f.by_site.insert("b.example".into(), None);
        assert!(!f.wanted(&item(4, "b.example")), "a site without a logo is remembered");
    }

    #[test]
    fn every_country_has_a_flag() {
        assert!(["AU", "DE", "US", "JP", "ZW"].iter().all(|c| flag_index(c).is_some()));
        assert_eq!([flag_index(""), flag_index("??"), flag_index("D")], [None; 3]);
    }

    #[test]
    fn symbols_are_sorted_and_readable() {
        assert!(ICONS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(ICONS.iter().all(|i| i.1.contains("<svg") && i.1.contains("</svg>")));
    }
}
