//! Settings, and the assistant that asks for the most important ones first.

use crate::{
    app::{App, Then, Tone},
    art,
    dialogs::{foot, layer, Place},
    protocol::Ask,
    shell,
    text::{failure, size, t, tf},
    theme::{bold, Theme, ACCENTS},
    widgets::{
        self, button, card, field, halves, hint, icon_button, link, number, segments, select, setting, title, toggle, Look,
    },
};
use downdraft_engine::*;
use eframe::egui::{self, pos2, vec2, Align, Rect, Sense, Stroke, Ui};
use std::time::{Duration, Instant};

struct Page {
    id: &'static str,
    /// Key of the name.
    name: &'static str,
    symbol: &'static str,
    hue: f32,
    /// Heading of the group that starts here.
    group: Option<&'static str>,
    /// Keys of the settings on it, for the search.
    settings: &'static [&'static str],
}

const fn page_of(
    id: &'static str,
    name: &'static str,
    symbol: &'static str,
    hue: f32,
    settings: &'static [&'static str],
) -> Page {
    Page { id, name, symbol, hue, group: None, settings }
}

const fn starts(group: &'static str, page: Page) -> Page {
    Page { group: Some(group), ..page }
}

/// Everyday choices first, the specialised ones below.
const PAGES: [Page; 12] = [
    page_of(
        "general",
        "general",
        "settings",
        285.0,
        &[
            "downloadDir",
            "categoryDirs",
            "language",
            "clipboard",
            "notifications",
            "notifyAdded",
            "tray",
            "autostart",
            "autoUpdate",
            "keepHistory",
            "backupTitle",
            "setupAgain",
        ],
    ),
    page_of("look", "look", "palette", 350.0, &["theme", "compactList", "accent", "serifText", "islandMoves", "logosTitle"]),
    page_of("browser", "browser", "puzzle", 45.0, &["integration", "confirmBrowser", "extFirefox", "extChrome"]),
    page_of(
        "transfers",
        "pageTransfers",
        "gauge",
        155.0,
        &[
            "autoConnections",
            "maxConnections",
            "maxActive",
            "retries",
            "connectionsPer",
            "limit",
            "limitValue",
            "userAgent",
            "recordHours",
            "hostRules",
            "learnHosts",
            "focusMode",
            "focusFullscreen",
            "focusBattery",
            "focusMetered",
            "focusPrograms",
            "focusHold",
            "focusLimit",
            "focusActive",
            "profiles",
        ],
    ),
    starts(
        "grpPrivacy",
        page_of(
            "privacy",
            "privacy",
            "shield-check",
            195.0,
            &[
                "scanTitle",
                "scanWhat",
                "vtKey",
                "warnRisky",
                "httpsOnly",
                "stripTracking",
                "sendReferrer",
                "privateNotifications",
                "clearOnExit",
                "historyDays",
                "logosTitle",
                "flags",
            ],
        ),
    ),
    page_of(
        "network",
        "network",
        "globe",
        245.0,
        &["routeGeneral", "routeP2p", "diagnose", "vpnAdapter", "proxyUrl", "systemProxy", "route_tor"],
    ),
    starts(
        "grpSources",
        page_of("clouds", "pageClouds", "cloud", 230.0, &["cachedOnly", "cloudFirst", "addAccount", "addStorage"]),
    ),
    page_of(
        "p2p",
        "p2p",
        "magnet",
        155.0,
        &[
            "dht",
            "giveBack",
            "flags",
            "uploadLimit",
            "peers",
            "defaultApp",
            "trackersGlobal",
            "seedTitle",
            "maxSeeding",
            "usenet",
            "repair",
            "extract",
            "cleanup",
            "addServer",
        ],
    ),
    page_of("indexers", "indexers", "search", 300.0, &["indexers"]),
    starts("grpFiles", page_of("videos", "videos", "clapperboard", 20.0, &["quality", "format", "metadata", "updateYtdlp"])),
    page_of("types", "types", "file", 65.0, &["unpackLimit", "unpackFiles", "newType"]),
    starts("", page_of("about", "about", "info", 265.0, &["checkNow"])),
];
const REPO: &str = "https://github.com/StrongeGurke/downdraft";

/// Signing in with a code that is confirmed in the browser.
struct Code {
    account: String,
    provider: String,
    code: String,
    url: String,
    device: String,
    every: Duration,
    next: Instant,
    end: Instant,
    asking: bool,
}

#[derive(Default)]
pub struct State {
    page: usize,
    /// What is searched for.
    query: String,
    step: usize,
    code: Option<Code>,
    interfaces: Option<Vec<net::Interface>>,
    /// Keys and passwords while they are typed, by their name.
    typed: std::collections::HashMap<String, String>,
    trackers: Option<String>,
    /// Number of websites whose behaviour is remembered.
    hosts: Option<usize>,
    problem: String,
    open_type: String,
}

impl State {
    pub fn at(page: &str) -> Self {
        // Pages that have moved into others.
        let id = match page {
            "focusPage" => "transfers",
            "storage" => "clouds",
            other => other,
        };
        Self { page: PAGES.iter().position(|p| p.id == id).unwrap_or(0), ..Self::default() }
    }
}

/// The settings whose name or explanation contains every word, as page and key.
fn matches(query: &str) -> Vec<(usize, &'static str)> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut found = Vec::new();
    for (n, page) in PAGES.iter().enumerate() {
        for &key in page.settings {
            let hint = format!("{key}Hint");
            let hint = if crate::text::has(&hint) { t(&hint) } else { "" };
            let all = format!("{} {} {hint}", t(page.name), t(key)).to_lowercase();
            // Some settings are shown on two pages; once is enough.
            let seen = found.iter().any(|&(_, k)| k == key);
            if !seen && !words.is_empty() && words.iter().all(|w| all.contains(w)) {
                found.push((n, key));
            }
        }
    }
    found
}

fn sidebar(ui: &mut Ui, th: &Theme, s: &mut State, side: Rect) {
    let search = Rect::from_min_size(side.min + vec2(10.0, 2.0), vec2(194.0, 34.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(search), |ui| widgets::input(ui, &mut s.query, t("findSetting")));
    let list = Rect::from_min_max(pos2(side.left(), search.bottom() + 8.0), side.max);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(list).layout(egui::Layout::top_down(Align::Min)));
    egui::ScrollArea::vertical().id_salt("pages").auto_shrink([false, false]).show(&mut ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (n, page) in PAGES.iter().enumerate() {
            match page.group {
                Some("") => ui.add_space(8.0),
                Some(group) => {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.label(egui::RichText::new(t(group)).font(crate::theme::regular(12.5)).color(th.dim));
                    });
                }
                None => {}
            }
            let (row, _) = ui.allocate_exact_size(vec2(204.0, 29.0), Sense::hover());
            let r = row.with_min_x(row.left() + 10.0);
            let b = ui.interact(r, egui::Id::unique(("page", n)), Sense::click());
            let on = s.page == n && s.query.is_empty();
            b.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, t(page.name)));
            widgets::focus(ui, th, &b, 8.0);
            if b.has_focus() {
                ui.scroll_to_rect(r, None);
            }
            if on || b.hovered() {
                ui.painter().rect_filled(r, 8.0, if on { th.soft } else { th.hover });
            }
            art::put(ui, page.symbol, pos2(r.left() + 19.0, r.center().y), 18.0, th.tint(page.hue));
            let font = if on { bold(14.5) } else { crate::theme::regular(14.5) };
            let color = if on { th.text } else { th.dim };
            widgets::paint_line(ui, r.with_min_x(r.left() + 38.0), Align::Min, t(page.name), font, color);
            if b.clicked() {
                s.page = n;
                s.query.clear();
                widgets::seek(ui.ctx(), None);
            }
        }
    });
}

/// What the search has found. A click leads to the setting.
fn results(ui: &mut Ui, th: &Theme, s: &mut State) {
    let found = matches(&s.query);
    if found.is_empty() {
        hint(ui, th, t("findNothing"));
    }
    for (n, key) in found {
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t(key)));
        widgets::focus(ui, th, &b, 8.0);
        if b.hovered() {
            ui.painter().rect_filled(r, 8.0, th.hover);
        }
        let left = r.shrink2(vec2(10.0, 0.0));
        widgets::paint_line(ui, left.with_max_x(r.right() - 160.0), Align::Min, t(key), crate::theme::regular(14.5), th.text);
        widgets::paint_line(
            ui,
            left.with_min_x(r.right() - 150.0),
            Align::Max,
            t(PAGES[n].name),
            crate::theme::regular(13.0),
            th.dim,
        );
        if b.clicked() {
            s.page = n;
            s.query.clear();
            widgets::seek(ui.ctx(), Some(t(key)));
        }
    }
}

pub fn show(app: &mut App, ctx: &egui::Context, s: &mut State) {
    signing_in(app, ctx, s);
    let end = frame(app, ctx, t("settings"), 860.0, |app, ui| {
        let th = app.th;
        let height = (ui.ctx().content_rect().height() - 190.0).min(560.0);
        let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let (side, main) = full.split_left_right_at_x(full.left() + 214.0);
        sidebar(ui, &th, s, side);
        let mut ui = ui
            .new_child(egui::UiBuilder::new().max_rect(main.shrink2(vec2(6.0, 0.0))).layout(egui::Layout::top_down(Align::Min)));
        let searching = !s.query.trim().is_empty();
        egui::ScrollArea::vertical().id_salt(("settings", s.page, searching)).auto_shrink([false, false]).show(&mut ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 16, top: 4, bottom: 20 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                if searching {
                    results(ui, &th, s);
                } else {
                    page(app, ui, s, PAGES[s.page].id);
                }
            });
        });
    });
    if end {
        app.close();
    }
}

/// A dialog whose contents may change the app.
pub fn frame(app: &mut App, ctx: &egui::Context, name: &str, width: f32, add: impl FnOnce(&mut App, &mut Ui)) -> bool {
    let place = Place::of(app, ctx, app.motion.at());
    layer(&place, ctx, "dialog", name, width, |ui| add(app, ui))
}

fn page(app: &mut App, ui: &mut Ui, s: &mut State, id: &str) {
    match id {
        "general" => general(app, ui),
        "look" => look(app, ui),
        "transfers" => {
            transfers(app, ui, s);
            title(ui, t("focusPage"));
            focus(app, ui, s);
        }
        "videos" => videos(app, ui),
        "types" => types(app, ui, s),
        "privacy" => privacy(app, ui, s),
        "network" => network(app, ui, s),
        "p2p" => p2p(app, ui, s),
        "indexers" => indexers(app, ui, s),
        "clouds" => {
            clouds(app, ui, s);
            title(ui, t("storage"));
            storage(app, ui, s);
        }
        "browser" => browser(app, ui),
        _ => about(app, ui),
    }
}

// ---- pieces that are used in several places -----------------------------------------

/// A switch bound to a setting.
fn switch(app: &mut App, ui: &mut Ui, label: &str, hint: &str, get: impl Fn(&mut Settings) -> &mut bool) {
    let mut on = *get(&mut app.settings);
    if toggle(ui, &app.th.clone(), &mut on, label, hint) {
        app.change(|s| *get(s) = on);
    }
}

/// A whole number bound to a setting.
fn amount(
    app: &mut App,
    ui: &mut Ui,
    label: &str,
    value: u64,
    range: std::ops::RangeInclusive<u64>,
    set: impl FnOnce(&mut Settings, u64),
) {
    let th = app.th;
    if let Some(n) = field(ui, &th, label, |ui| number(ui, label, value, range)) {
        app.change(|s| set(s, n));
    }
}

/// Shows a folder with a button to choose another one.
pub fn folder(ui: &mut Ui, th: &Theme, value: &mut String, default: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let width = ui.available_width() - 104.0;
        changed = ui.allocate_ui(vec2(width, 34.0), |ui| widgets::input(ui, value, default)).inner.lost_focus();
        if widgets::button_in(ui, th, "", t("browse"), Look::Plain, Some(96.0)).clicked() {
            let start = if value.is_empty() { default } else { value.as_str() };
            if let Some(p) = rfd::FileDialog::new().set_directory(start).pick_folder() {
                *value = p.to_string_lossy().into_owned();
                changed = true;
            }
        }
    });
    changed
}

/// A field for a key or password. The stored value is never shown.
fn secret(app: &mut App, ui: &mut Ui, s: &mut State, key: &str, label: &str, then: impl FnOnce(&mut App) + 'static) {
    let th = app.th;
    let has = app.has_secret(key);
    let text = s.typed.entry(key.to_owned()).or_default();
    let r = field(ui, &th, label, |ui| widgets::password(ui, text, if has { "••••••••••••" } else { t("pasteKey") }));
    if r.lost_focus() && !text.trim().is_empty() {
        let value = std::mem::take(text);
        app.set_secret(key.into(), value, then);
    }
}

/// Result of a test, if there is one.
fn result(app: &App, ui: &mut Ui, name: &str) {
    match app.results.get(name) {
        Some(None) => widgets::wait(ui, &app.th, t("checkingNow")),
        Some(Some(Ok(text))) => widgets::colored(ui, text, app.th.good),
        Some(Some(Err(text))) => widgets::colored(ui, text, app.th.bad),
        None => {}
    }
}

pub fn seed_rule(ui: &mut Ui, th: &Theme, id: &str, label: &str, r: &mut SeedRule) -> bool {
    let before = r.clone();
    let mode = |ui: &mut Ui, r: &mut SeedRule| {
        let options = [
            (SeedMode::Never, "seed_never"),
            (SeedMode::Ratio, "seed_ratio"),
            (SeedMode::Time, "seed_time"),
            (SeedMode::Always, "seed_always"),
        ];
        field(ui, th, label, |ui| select(ui, ("seed", id), &mut r.mode, &options.map(|o| (o.0, t(o.1).to_owned()))));
    };
    match r.mode {
        SeedMode::Ratio | SeedMode::Time => {
            let c = std::cell::RefCell::new(r);
            halves(
                ui,
                |ui| mode(ui, &mut c.borrow_mut()),
                |ui| {
                    let mut r = c.borrow_mut();
                    if r.mode == SeedMode::Time {
                        if let Some(n) = field(ui, th, t("seedHours"), |ui| number(ui, ("hours", id), r.hours.into(), 1..=8760)) {
                            r.hours = n as u32;
                        }
                    } else if let Some(v) =
                        field(ui, th, t("seedRatio"), |ui| setting(ui, ("ratio", id), &r.ratio.to_string(), "1"))
                    {
                        r.ratio = v.replace(',', ".").parse::<f32>().unwrap_or(1.0).clamp(0.1, 100.0);
                    }
                },
            );
            *c.into_inner() != before
        }
        _ => {
            mode(ui, r);
            *r != before
        }
    }
}

pub fn video_choice(ui: &mut Ui, th: &Theme, v: &mut VideoOptions, heights: &[u32]) -> bool {
    let before = v.clone();
    let mut list: Vec<u32> = if heights.is_empty() {
        vec![2160, 1440, 1080, 720, 480]
    } else {
        heights.iter().copied().filter(|h| *h >= 240).collect()
    };
    list.extend(v.quality.parse::<u32>().ok());
    list.sort_unstable_by(|a, b| b.cmp(a));
    list.dedup();
    let c = std::cell::RefCell::new(&mut *v);
    halves(
        ui,
        |ui| {
            let mut options = vec![("best".to_owned(), t("qualityBest").to_owned())];
            options.extend(list.iter().map(|h| (h.to_string(), format!("{h}p"))));
            options.push(("audio".into(), t("audioOnly").into()));
            field(ui, th, t("quality"), |ui| select(ui, "quality", &mut c.borrow_mut().quality, &options));
        },
        |ui| {
            let mut v = c.borrow_mut();
            let name = |f: &str| if matches!(f, "best" | "auto") { t("asIs").to_owned() } else { f.to_uppercase() };
            if v.quality == "audio" {
                let options = ["mp3", "m4a", "opus", "flac", "best"].map(|f| (f.to_owned(), name(f)));
                field(ui, th, t("format"), |ui| select(ui, "audio", &mut v.audio, &options));
            } else {
                let options = ["mp4", "mkv", "auto"].map(|f| (f.to_owned(), name(f)));
                field(ui, th, t("format"), |ui| select(ui, "container", &mut v.container, &options));
            }
        },
    );
    if v.quality != "audio" {
        toggle(ui, th, &mut v.subtitles, t("subtitles"), "");
        if v.subtitles {
            if let Some(l) = field(ui, th, t("languages"), |ui| setting(ui, "languages", &v.languages, "en.*,de.*")) {
                v.languages = l;
            }
        }
    }
    *v != before
}

#[derive(Debug, Clone)]
pub enum ToolAct {
    Install(Vec<String>),
    Remove(String),
}

/// One optional program: what it is, and a button to get it.
pub struct ToolView {
    tool: crate::protocol::Tool,
    received: Option<u64>,
}

impl ToolView {
    pub fn new(app: &App, id: &str) -> Self {
        let tool = app.tools.iter().find(|x| x.id == id).cloned().unwrap_or_default();
        Self { received: app.installing.get(id).copied(), tool }
    }

    pub fn show(&self, ui: &mut Ui, th: &Theme, why: &str) -> Option<ToolAct> {
        let (x, mut act) = (&self.tool, None);
        let about = tf("componentBy", &[&x.publisher, &x.license, &size(x.size)]);
        let text = if why.is_empty() { about } else { format!("{why} {about}") };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 36.0), Sense::hover());
            art::put(ui, if x.installed { "check" } else { "puzzle" }, r.center(), 18.0, th.accent);
            let width = ui.available_width() - 130.0;
            ui.allocate_ui(vec2(width, 36.0), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let version = if x.external { t("found") } else { &x.version };
                    ui.label(egui::RichText::new(format!("{}  {version}", x.name)).font(bold(14.5)));
                    ui.add(egui::Label::new(egui::RichText::new(text).font(crate::theme::regular(13.0)).color(th.dim)).wrap());
                });
            });
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if let Some(n) = self.received {
                    let share = n as f32 / x.size.max(1) as f32;
                    let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                    crate::island::ring(ui, r.center(), 9.0, share, th.track, th.accent);
                } else if !x.installed {
                    if button(ui, th, "", t("install"), Look::Plain).clicked() {
                        act = Some(ToolAct::Install(vec![x.id.clone()]));
                    }
                } else if !x.external && icon_button(ui, th, "trash-2", t("uninstall")).clicked() {
                    act = Some(ToolAct::Remove(x.id.clone()));
                }
            });
        });
        act
    }
}

pub fn tool_act(app: &mut App, act: Option<ToolAct>) {
    let done = |app: &mut App, tools| app.tools = tools;
    match act {
        None => {}
        Some(ToolAct::Remove(id)) => app.ask(Ask::RemoveComponent { id }, done),
        Some(ToolAct::Install(mut ids)) => {
            if ids.is_empty() {
                return;
            }
            let id = ids.remove(0);
            app.installing.insert(id.clone(), 0);
            app.ask_or(Ask::InstallComponent { id: id.clone() }, move |app, r: Result<Vec<crate::protocol::Tool>, Failure>| {
                app.installing.remove(&id);
                match r {
                    Ok(tools) => {
                        app.tools = tools;
                        // One after the other.
                        tool_act(app, Some(ToolAct::Install(ids)));
                    }
                    Err(e) => app.problem(&e),
                }
            });
        }
    }
}

/// The three programs videos need, installed with one click.
pub fn video_tools(app: &App, ui: &mut Ui, act: &mut Option<ToolAct>) {
    let th = &app.th;
    let ids = [("yt-dlp", "whyYtdlp"), ("ffmpeg", "whyFfmpeg"), ("deno", "whyDeno")];
    let missing: Vec<String> = ids.iter().filter(|x| !app.installed(x.0)).map(|x| x.0.to_owned()).collect();
    if !missing.is_empty() && app.installing.is_empty() {
        let bytes = app.tools.iter().filter(|x| missing.contains(&x.id)).map(|x| x.size).sum();
        if button(ui, th, "download", &tf("installAll", &[&size(bytes)]), Look::Main).clicked() {
            *act = Some(ToolAct::Install(missing));
        }
    }
    for (id, why) in ids {
        if let Some(a) = ToolView::new(app, id).show(ui, th, t(why)) {
            *act = Some(a);
        }
    }
}

fn tool(app: &mut App, ui: &mut Ui, id: &str, why: &str) {
    let act = ToolView::new(app, id).show(ui, &app.th, why);
    tool_act(app, act);
}

/// Where torrents and Usenet go unless something else is chosen.
fn cloud_first(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let mut options = vec![((String::new(), false), t("thisPc").to_owned())];
    for a in &app.settings.accounts {
        let Some(p) = app.provider(&a.id).filter(|p| p.torrents || p.usenet) else { continue };
        let name = app.account_name(&a.id);
        options.push(((a.id.clone(), false), tf("viaCloud", &[&name])));
        if p.library {
            options.push(((a.id.clone(), true), tf("onlyCloud", &[&name])));
        }
    }
    if options.len() < 2 {
        return;
    }
    let mut value = (app.settings.cloud_first.clone(), app.settings.cloud_keep && !app.settings.cloud_first.is_empty());
    if field(ui, &th, t("cloudFirst"), |ui| select(ui, "cloud-first", &mut value, &options)) {
        app.change(|s| (s.cloud_first, s.cloud_keep) = value);
    }
}

fn accents(app: &mut App, ui: &mut Ui) {
    switch(app, ui, t("compactList"), "", |s| &mut s.compact);
    let th = app.th;
    field(ui, &th, t("accent"), |ui| {
        ui.horizontal(|ui| {
            for (id, hue) in ACCENTS {
                let (r, b) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                let on = app.settings.accent == id;
                b.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, id));
                widgets::focus(ui, &th, &b, 16.0);
                ui.painter().circle_filled(r.center(), 14.0, th.tint(hue));
                if on {
                    ui.painter().circle_stroke(r.center(), 17.0, Stroke::new(2.0, th.tint(hue)));
                }
                if b.clicked() {
                    app.change(|s| s.accent = id.into());
                }
            }
        });
    });
}

fn theme_choice(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let mut v = app.settings.theme.clone();
    let options = [("dark", t("dark")), ("light", t("light")), ("system", t("system"))].map(|o| (o.0.to_owned(), o.1.to_owned()));
    if field(ui, &th, t("theme"), |ui| segments(ui, &th, &mut v, &options)) {
        app.change(|s| s.theme = v);
    }
}

fn language(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let mut v = app.settings.language.clone();
    if field(ui, &th, t("language"), |ui| {
        segments(ui, &th, &mut v, &[("en".into(), "English".into()), ("de".into(), "Deutsch".into())])
    }) {
        app.change(|s| s.language = v);
    }
}

fn logos(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let mut v = app.settings.logos;
    let options = [(Logos::Offline, t("logos_offline")), (Logos::Contacted, t("logos_contacted")), (Logos::All, t("logos_all"))]
        .map(|o| (o.0, o.1.to_owned()));
    if field(ui, &th, t("logosTitle"), |ui| select(ui, "logos", &mut v, &options)) {
        app.change(|s| s.logos = v);
        app.art.forget();
    }
    hint(ui, &th, t("logosHint"));
}

fn download_dir(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let mut dir = app.settings.download_dir.to_string_lossy().into_owned();
    let before = dir.clone();
    let id = ui.unique_id().with("dir");
    dir = ui.data_mut(|d| d.get_temp(id)).unwrap_or(dir);
    let done = field(ui, &th, t("downloadDir"), |ui| folder(ui, &th, &mut dir, ""));
    ui.data_mut(|d| {
        if done {
            d.remove_temp::<String>(id);
        } else {
            d.insert_temp(id, dir.clone());
        }
    });
    if done && dir != before {
        app.change(|s| s.download_dir = dir.into());
    }
}

// ---- pages ------------------------------------------------------------------------

fn general(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    download_dir(app, ui);
    switch(app, ui, t("categoryDirs"), t("categoryDirsHint"), |s| &mut s.use_category_dirs);
    language(app, ui);
    switch(app, ui, t("clipboard"), "", |s| &mut s.watch_clipboard);
    switch(app, ui, t("notifications"), "", |s| &mut s.notifications);
    if app.settings.notifications {
        switch(app, ui, t("notifyAdded"), "", |s| &mut s.notify_added);
    }
    switch(app, ui, t("tray"), t("trayHint"), |s| &mut s.close_to_tray);
    switch(app, ui, t("autostart"), "", |s| &mut s.autostart);
    switch(app, ui, t("autoUpdate"), t("autoUpdateHint"), |s| &mut s.auto_update);
    switch(app, ui, t("keepHistory"), t("keepHistoryHint"), |s| &mut s.keep_history);
    backup(app, ui);
    if button(ui, &th, "", t("setupAgain"), Look::Plain).clicked() {
        app.later.push(Box::new(|app| app.open(crate::app::Dialog::Setup(State::default()))));
    }
}

fn look(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    theme_choice(app, ui);
    accents(app, ui);
    switch(app, ui, t("serifText"), t("serifTextHint"), |s| &mut s.serif_text);
    let mut on = app.settings.effects != "off";
    if toggle(ui, &th, &mut on, t("islandMoves"), t("effectsHint")) {
        app.change(|s| s.effects = if on { "full" } else { "off" }.into());
    }
    logos(app, ui);
    if button(ui, &th, "trash-2", t("clearLogos"), Look::Plain).clicked() {
        app.ask(Ask::ClearLogos, |app, _: serde_json::Value| {
            app.art.forget();
            app.notify(t("cleared").into(), Tone::Good, None);
        });
    }
}

fn transfers(app: &mut App, ui: &mut Ui, state: &mut State) {
    switch(app, ui, t("autoConnections"), t("autoConnectionsHint"), |s| &mut s.auto_connections);
    if app.settings.auto_connections {
        let n = app.settings.max_connections.into();
        amount(app, ui, t("maxConnections"), n, 1..=32, |s, n| s.max_connections = n as u32);
    }
    switch(app, ui, t("limit"), "", |s| &mut s.limit_enabled);
    let s = app.settings.clone();
    let c = std::cell::RefCell::new(&mut *app);
    halves(
        ui,
        |ui| {
            amount(&mut c.borrow_mut(), ui, t("maxActive"), s.max_active as u64, 1..=32, |s, n| s.max_active = n as usize);
            amount(&mut c.borrow_mut(), ui, t("retries"), s.retries.into(), 0..=100, |s, n| s.retries = n as u32);
        },
        |ui| {
            amount(&mut c.borrow_mut(), ui, t("connectionsPer"), s.connections.into(), 1..=32, |s, n| s.connections = n as u32);
            amount(&mut c.borrow_mut(), ui, t("limitValue"), s.speed_limit >> 20, 1..=100_000, |s, n| s.speed_limit = n << 20);
        },
    );
    let th = app.th;
    if let Some(v) = field(ui, &th, t("userAgent"), |ui| setting(ui, "agent", &s.user_agent, "")) {
        app.change(|s| s.user_agent = v);
    }
    amount(app, ui, t("recordHours"), s.record_hours.into(), 1..=72, |s, n| s.record_hours = n as u32);
    hosts(app, ui, state);
}

/// What has been learned about servers, and limits the user sets for them.
fn hosts(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    title(ui, t("hostRules"));
    switch(app, ui, t("learnHosts"), "", |s| &mut s.learn_hosts);
    if s.hosts.is_none() {
        s.hosts = Some(0);
        app.ask(Ask::HostProfiles, |app, l: Vec<(String, HostProfile)>| {
            if let Some(crate::app::Dialog::Settings(s)) = &mut app.dialog {
                s.hosts = Some(l.len());
            }
        });
    }
    let known = s.hosts.unwrap_or(0);
    if known > 0 {
        let mut forget = false;
        widgets::row(
            ui,
            |ui| {
                ui.label(tf("learnedHosts", &[&known.to_string()]));
            },
            |ui| forget = button(ui, &th, "", t("forgetHosts"), Look::Plain).clicked(),
        );
        if forget {
            app.run(Ask::ClearHosts);
            s.hosts = Some(0);
        }
    }
    for (n, rule) in app.settings.host_rules.clone().iter().enumerate() {
        card(ui, &th, |ui| {
            let mut x = rule.clone();
            let mut gone = false;
            field(ui, &th, t("host"), |ui| {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 40.0;
                    if let Some(h) =
                        ui.allocate_ui(vec2(width, 34.0), |ui| setting(ui, ("rule", n), &rule.host, "example.org")).inner
                    {
                        x.host = h.trim().to_lowercase();
                    }
                    gone = icon_button(ui, &th, "trash-2", t("remove")).clicked();
                });
            });
            let c = std::cell::RefCell::new(&mut x);
            halves(
                ui,
                |ui| {
                    if let Some(v) =
                        field(ui, &th, t("limitKib"), |ui| number(ui, ("host-limit", n), rule.speed_limit / 1024, 0..=10_000_000))
                    {
                        c.borrow_mut().speed_limit = v * 1024;
                    }
                },
                |ui| {
                    let now = rule.connections.map_or(String::new(), |n| n.to_string());
                    if let Some(v) = field(ui, &th, t("connections"), |ui| setting(ui, ("host-many", n), &now, t("defaultValue")))
                    {
                        c.borrow_mut().connections = v.parse::<u32>().ok().map(|n| n.clamp(1, 32));
                    }
                },
            );
            if gone {
                app.change(|s| drop(s.host_rules.remove(n)));
            } else if x != *rule {
                app.change(|s| s.host_rules[n] = x);
            }
        });
    }
    if button(ui, &th, "plus", t("addRule"), Look::Plain).clicked() {
        app.change(|s| s.host_rules.push(HostRule::default()));
    }
}

fn focus(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    hint(ui, &th, t("focusHint"));
    let mut on = app.focused;
    if toggle(ui, &th, &mut on, t("focusMode"), "") {
        app.run(Ask::SetFocus { on });
    }
    switch(app, ui, t("focusFullscreen"), "", |s| &mut s.focus.fullscreen);
    switch(app, ui, t("focusBattery"), "", |s| &mut s.focus.battery);
    switch(app, ui, t("focusMetered"), "", |s| &mut s.focus.metered);
    let listed = app.settings.focus.programs.join(", ");
    if let Some(v) = field(ui, &th, t("focusPrograms"), |ui| setting(ui, "focus-programs", &listed, "game.exe, obs64.exe")) {
        let programs = v.split([',', ';']).map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect();
        app.change(|s| s.focus.programs = programs);
    }
    switch(app, ui, t("focusHold"), "", |s| &mut s.focus.hold_low);
    let f = app.settings.focus.clone();
    amount(app, ui, t("focusLimit"), f.speed_limit / 1024, 0..=10_000_000, |s, n| s.focus.speed_limit = n * 1024);
    amount(app, ui, t("focusActive"), f.max_active as u64, 1..=32, |s, n| s.focus.max_active = n as usize);
    amount(app, ui, t("connectionsPer"), f.connections.into(), 1..=32, |s, n| s.focus.connections = n as u32);

    title(ui, t("profiles"));
    hint(ui, &th, t("profilesHint"));
    for p in app.settings.presets.clone() {
        let key = format!("preset_{}", p.id);
        let built_in = crate::text::has(&key);
        let name = if built_in && p.name.is_empty() { t(&key).to_owned() } else { p.name.clone() };
        let (mut apply, mut gone) = (false, false);
        widgets::row(
            ui,
            |ui| {
                ui.label(egui::RichText::new(name).font(bold(14.5)));
            },
            |ui| {
                gone = !built_in && icon_button(ui, &th, "trash-2", t("remove")).clicked();
                apply = button(ui, &th, "", t("apply"), Look::Plain).clicked();
            },
        );
        if gone {
            app.change(|s| s.presets.retain(|x| x.id != p.id));
        }
        if apply {
            app.change(|s| p.apply(s));
            app.notify(t("applied").into(), Tone::Good, None);
        }
    }
    let name = s.typed.entry("preset".into()).or_default();
    field(ui, &th, t("profileName"), |ui| widgets::input(ui, name, ""));
    let name = name.trim().to_owned();
    if button(ui, &th, "plus", t("saveProfile"), Look::Plain).clicked() && !name.is_empty() {
        let id = format!("own{}", random_hex(4));
        app.change(|s| {
            let preset = Preset::capture(s, &id, &name);
            s.presets.push(preset);
        });
        s.typed.remove("preset");
    }
}

fn backup(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    title(ui, t("backupTitle"));
    hint(ui, &th, t("backupHint"));
    // Kept only while it is typed.
    let id = egui::Id::unique("backup-password");
    let mut password = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    field(ui, &th, t("backupPassword"), |ui| widgets::password(ui, &mut password, t("backupPasswordHint")));
    ui.data_mut(|d| d.insert_temp(id, password.clone()));
    let usable = password.is_empty() || password.chars().count() >= 10;
    ui.horizontal(|ui| {
        if ui.add_enabled_ui(usable, |ui| button(ui, &th, "", t("backupSave"), Look::Plain)).inner.clicked() {
            ui.data_mut(|d| d.remove::<String>(id));
            app.ask(Ask::ExportBackup { password }, |app, text: String| {
                if let Some(file) = rfd::FileDialog::new().set_file_name("downdraft-backup.json").save_file() {
                    match std::fs::write(file, text) {
                        Ok(()) => app.notify(t("exported").into(), Tone::Good, None),
                        Err(e) => app.notify(failure("io", &e.to_string()), Tone::Bad, None),
                    }
                }
            });
        }
        if button(ui, &th, "", t("backupLoad"), Look::Plain).clicked() {
            if let Some(file) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                // A backup is a few kilobytes; anything huge is something else.
                let small = std::fs::metadata(&file).is_ok_and(|m| m.len() < 8 << 20);
                match small.then(|| std::fs::read_to_string(&file)) {
                    Some(Ok(text)) => {
                        app.ask(Ask::PreviewBackup { text: text.clone() }, move |app, preview: BackupPreview| {
                            app.open(crate::app::Dialog::Import { text, preview, password: String::new() });
                        });
                    }
                    _ => app.notify(failure("invalid", ""), Tone::Bad, None),
                }
            }
        }
    });
}

fn videos(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    hint(ui, &th, t("videosHint"));
    let mut act = None;
    card(ui, &th, |ui| video_tools(app, ui, &mut act));
    tool_act(app, act);
    let mut v = app.settings.video.clone();
    let mut changed = video_choice(ui, &th, &mut v, &[]);
    changed |= toggle(ui, &th, &mut v.metadata, t("metadata"), "");
    if app.installed("yt-dlp") && app.installed("ffmpeg") {
        if button(ui, &th, "refresh-cw", t("updateYtdlp"), Look::Plain).clicked() {
            app.test("ytdlp".into(), Ask::UpdateVideoTool, |_, v| tf("ytdlpVersion", &[v.as_str().unwrap_or("?")]));
        }
        result(app, ui, "ytdlp");
    }
    if changed {
        app.change(|s| s.video = v);
    }
}

fn types(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    hint(ui, &th, t("typesHint"));
    let limits = app.settings.extract_limits.clone();
    amount(app, ui, t("unpackLimit"), limits.max_gib.into(), 1..=100_000, |s, n| s.extract_limits.max_gib = n as u32);
    amount(app, ui, t("unpackFiles"), limits.max_files.into(), 1..=10_000_000, |s, n| s.extract_limits.max_files = n as u32);
    for c in app.settings.categories.clone() {
        let name = app.type_name(&c.id);
        let open = s.open_type == c.id;
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, true, &name));
        widgets::focus(ui, &th, &b, 8.0);
        if b.hovered() || open {
            ui.painter().rect_filled(r, 8.0, th.hover);
        }
        art::put(ui, &c.id, pos2(r.left() + 19.0, r.center().y), 18.0, th.tint(art::hue(&c.id)));
        widgets::paint_line(
            ui,
            Rect::from_min_max(pos2(r.left() + 40.0, r.top()), pos2(r.left() + 180.0, r.bottom())),
            Align::Min,
            &name,
            bold(14.5),
            th.text,
        );
        widgets::paint_line(
            ui,
            Rect::from_min_max(pos2(r.left() + 190.0, r.top()), pos2(r.right() - 34.0, r.bottom())),
            Align::Min,
            &c.extensions.join(" "),
            crate::theme::regular(13.0),
            th.dim,
        );
        art::put(ui, if open { "chevron-down" } else { "chevron-right" }, pos2(r.right() - 17.0, r.center().y), 16.0, th.dim);
        if b.clicked() {
            s.open_type = if open { String::new() } else { c.id.clone() };
        }
        if open {
            card(ui, &th, |ui| one_type(app, ui, &c));
        }
    }
    if button(ui, &th, "plus", t("newType"), Look::Plain).clicked() {
        let id = format!("own{}", random_hex(4));
        s.open_type.clone_from(&id);
        let new = Category { id, name: t("newType").into(), dir: t("newType").into(), scan: true, ..Category::default() };
        app.change(|s| s.categories.push(new));
    }
}

fn one_type(app: &mut App, ui: &mut Ui, old: &Category) {
    let th = app.th;
    let mut c = old.clone();
    let own = !old.name.is_empty();
    let cell = std::cell::RefCell::new(&mut c);
    if own {
        if let Some(v) = field(ui, &th, t("name"), |ui| setting(ui, ("name", &old.id), &old.name, "")).filter(|v| !v.is_empty()) {
            cell.borrow_mut().name = v;
        }
    }
    if let Some(v) = field(ui, &th, t("endings"), |ui| setting(ui, ("endings", &old.id), &old.extensions.join(" "), "")) {
        let clean = |e: &str| e.trim_start_matches('.').to_lowercase();
        cell.borrow_mut().extensions = v.split([' ', ',', ';']).map(clean).filter(|e| !e.is_empty()).collect();
    }
    let default = t("defaultValue").to_owned();
    halves(
        ui,
        |ui| {
            let mut c = cell.borrow_mut();
            if let Some(v) = field(ui, &th, t("folder"), |ui| setting(ui, ("dir", &old.id), &old.dir.to_string_lossy(), "")) {
                c.dir = v.into();
            }
            if let Some(v) = field(ui, &th, t("connections"), |ui| {
                setting(
                    ui,
                    ("many", &old.id),
                    &old.connections.map_or(String::new(), |n| n.to_string()),
                    &app.settings.connections.to_string(),
                )
            }) {
                c.connections = v.parse::<u32>().ok().map(|n| n.clamp(1, 32));
            }
            let mut routes = vec![(None, default.clone())];
            routes.extend([Route::Direct, Route::Vpn, Route::Proxy, Route::Tor].map(|r| (Some(r), shell::route(r).to_owned())));
            field(ui, &th, t("route"), |ui| select(ui, ("route", &old.id), &mut c.route, &routes));
            let after = [
                (AfterAction::None, "after_none"),
                (AfterAction::Open, "after_open"),
                (AfterAction::Reveal, "after_reveal"),
                (AfterAction::Extract, "after_extract"),
            ];
            field(ui, &th, t("after"), |ui| {
                select(ui, ("after", &old.id), &mut c.after, &after.map(|o| (o.0, t(o.1).to_owned())))
            });
        },
        |ui| {
            let mut c = cell.borrow_mut();
            if let Some(v) =
                field(ui, &th, t("speedLimitItem"), |ui| number(ui, ("limit", &old.id), old.speed_limit / 1024, 0..=10_000_000))
            {
                c.speed_limit = v * 1024;
            }
            let mut queues = vec![(None, default.clone())];
            queues.extend(app.queues.iter().map(|q| (Some(q.id.clone()), app.queue_name(&q.id))));
            field(ui, &th, t("queue"), |ui| select(ui, ("queue", &old.id), &mut c.queue, &queues));
            let rules = [
                (BrowserRule::Default, "browser_default"),
                (BrowserRule::Ask, "browser_ask"),
                (BrowserRule::Start, "browser_start"),
                (BrowserRule::Ignore, "browser_ignore"),
            ];
            field(ui, &th, t("browserRule"), |ui| {
                select(ui, ("browser", &old.id), &mut c.browser, &rules.map(|o| (o.0, t(o.1).to_owned())))
            });
            let mut places = vec![(None, t("nowhere").to_owned())];
            places.extend(app.settings.destinations.iter().map(|d| (Some(d.id.clone()), d.name.clone())));
            field(ui, &th, t("copyToLabel"), |ui| select(ui, ("upload", &old.id), &mut c.upload, &places));
        },
    );
    toggle(ui, &th, &mut c.own_dir, t("ownDir"), "");
    toggle(ui, &th, &mut c.scan, t("scanType"), "");
    toggle(ui, &th, &mut c.remove_archive, t("removeArchive"), "");
    if own && button(ui, &th, "trash-2", t("deleteType"), Look::Danger).clicked() {
        return app.change(|s| s.categories.retain(|x| x.id != old.id));
    }
    if serde_json::to_string(&c).ok() != serde_json::to_string(old).ok() {
        app.change(|s| {
            if let Some(x) = s.categories.iter_mut().find(|x| x.id == c.id) {
                *x = c;
            }
        });
    }
}

fn scan(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    let mut v = app.settings.scan;
    let options = [(ScanMode::Selected, "scanmode_selected"), (ScanMode::All, "scanmode_all"), (ScanMode::Off, "scanmode_off")];
    if field(ui, &th, t("scanWhat"), |ui| select(ui, "scan", &mut v, &options.map(|o| (o.0, t(o.1).to_owned())))) {
        app.change(|s| s.scan = v);
    }
    if app.has_scanner {
        hint(ui, &th, t("scanHint"));
    } else {
        widgets::colored(ui, t("scanMissing"), th.bad);
    }
    title(ui, "VirusTotal");
    secret(app, ui, s, "service:virustotal", t("vtKey"), |app| {
        if app.settings.reputation == Reputation::Off {
            app.change(|s| s.reputation = Reputation::Lookup);
        }
        app.test("virustotal".into(), Ask::CheckReputationKey, |_, _| t("works").into());
    });
    if link(ui, &th, t("getKey")).clicked() {
        app.run(Ask::OpenUrl { url: "https://www.virustotal.com/gui/my-apikey".into() });
    }
    result(app, ui, "virustotal");
    if app.has_secret("service:virustotal") {
        let mut v = app.settings.reputation;
        let options = [(Reputation::Off, "vt_off"), (Reputation::Lookup, "vt_lookup"), (Reputation::Upload, "vt_upload")];
        if field(ui, &th, t("vtWhat"), |ui| select(ui, "vt", &mut v, &options.map(|o| (o.0, t(o.1).to_owned())))) {
            app.change(|s| s.reputation = v);
        }
    }
    hint(ui, &th, t(if app.settings.reputation == Reputation::Upload { "vtUploadHint" } else { "vtHint" }));
}

fn privacy(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    title(ui, t("scanTitle"));
    scan(app, ui, s);
    title(ui, t("securityTitle"));
    security(app, ui);
    title(ui, t("privacyTitle"));
    switch(app, ui, t("warnRisky"), t("warnRiskyHint"), |s| &mut s.privacy.warn_risky);
    switch(app, ui, t("httpsOnly"), t("httpsOnlyHint"), |s| &mut s.privacy.https_only);
    switch(app, ui, t("stripTracking"), t("stripTrackingHint"), |s| &mut s.privacy.strip_tracking);
    switch(app, ui, t("sendReferrer"), t("sendReferrerHint"), |s| &mut s.privacy.send_referrer);
    switch(app, ui, t("privateNotifications"), "", |s| &mut s.privacy.private_notifications);
    switch(app, ui, t("clearOnExit"), t("clearOnExitHint"), |s| &mut s.privacy.clear_on_exit);
    let days = app.settings.privacy.history_days;
    amount(app, ui, t("historyDays"), days.into(), 0..=3650, |s, n| s.privacy.history_days = n as u32);
    logos(app, ui);
    switch(app, ui, t("flags"), t("flagsHint"), |s| &mut s.torrent.flags);
    hint(ui, &th, t("noTelemetry"));
}

/// What is switched on, in plain words and without a score.
fn security(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let s = &app.settings;
    let scan = if !app.has_scanner {
        t("secNoScanner").to_owned()
    } else {
        let mode = match s.scan {
            ScanMode::Off => "scanmode_off",
            ScanMode::All => "scanmode_all",
            ScanMode::Selected => "scanmode_selected",
        };
        tf("secScan", &[t(mode)])
    };
    let vt = match s.reputation {
        Reputation::Off => "secVt_off",
        Reputation::Lookup => "secVt_lookup",
        Reputation::Upload => "secVt_upload",
    };
    let lines = [
        tf("secRoute", &[shell::route(s.route), shell::route(s.p2p_route)]),
        scan,
        t(vt).into(),
        t(if s.privacy.https_only { "secHttps" } else { "secHttp" }).into(),
        t("secOpen").into(),
    ];
    card(ui, &th, |ui| lines.iter().for_each(|l| hint(ui, &th, l)));
}

fn routes() -> [(Route, String); 4] {
    [Route::Direct, Route::Vpn, Route::Proxy, Route::Tor].map(|r| (r, shell::route(r).to_owned()))
}

fn network(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    for (label, p2p) in [(t("routeGeneral"), false), (t("routeP2p"), true)] {
        let mut r = if p2p { app.settings.p2p_route } else { app.settings.route };
        field(ui, &th, label, |ui| {
            ui.horizontal(|ui| {
                let width = ui.available_width() - 90.0;
                let changed = ui.allocate_ui(vec2(width, 34.0), |ui| select(ui, ("way", p2p), &mut r, &routes())).inner;
                if changed {
                    app.change(|s| *(if p2p { &mut s.p2p_route } else { &mut s.route }) = r);
                }
                if widgets::button_in(ui, &th, "", t("check"), Look::Plain, Some(82.0)).clicked() {
                    app.test(format!("route{p2p}"), Ask::CheckRoute { route: r }, |_, v| {
                        let v: RouteCheck = serde_json::from_value(v).unwrap_or_default();
                        if v.tor {
                            format!("{} (Tor)", v.ip)
                        } else {
                            v.ip
                        }
                    });
                }
            });
        });
        result(app, ui, &format!("route{p2p}"));
        if link(ui, &th, t("diagnose")).clicked() {
            app.test(format!("diagnose{p2p}"), Ask::Diagnose { route: r }, |_, v| {
                serde_json::from_value(v).map(|r| report(&r)).unwrap_or_default()
            });
        }
        result(app, ui, &format!("diagnose{p2p}"));
    }
    hint(ui, &th, t("routeHint"));
    hint(ui, &th, t("checkHint"));
    title(ui, "VPN");
    if s.interfaces.is_none() {
        s.interfaces = Some(Vec::new());
        app.ask(Ask::Interfaces, |app, l: Vec<net::Interface>| {
            if let Some(crate::app::Dialog::Settings(s)) = &mut app.dialog {
                s.interfaces = Some(l);
            }
        });
    }
    let mut v = app.settings.vpn_interface.clone();
    let mut list = vec![(String::new(), t("vpnAuto").to_owned())];
    for i in s.interfaces.iter().flatten() {
        list.push((i.name.clone(), if i.up { i.name.clone() } else { format!("{} ({})", i.name, t("offline")) }));
    }
    if !list.iter().any(|x| x.0 == v) {
        list.push((v.clone(), v.clone()));
    }
    if field(ui, &th, t("vpnAdapter"), |ui| select(ui, "vpn", &mut v, &list)) {
        app.change(|s| s.vpn_interface = v);
    }
    hint(ui, &th, t("vpnHint"));
    title(ui, t("route_proxy"));
    let proxy = app.settings.proxy_url.clone();
    if let Some(v) = field(ui, &th, t("proxyUrl"), |ui| setting(ui, "proxy", &proxy, "socks5://127.0.0.1:1080")) {
        app.change(|s| s.proxy_url = v);
    }
    switch(app, ui, t("systemProxy"), "", |s| &mut s.use_system_proxy);
    title(ui, "Tor");
    card(ui, &th, |ui| tool(app, ui, "tor", ""));
    hint(ui, &th, t("torHint"));
}

/// What a route is made of, one fact per line.
fn report(r: &RouteReport) -> String {
    let mut lines = Vec::new();
    match &r.error {
        Some(e) => lines.push(failure(&e.code, &e.message)),
        None if r.ready => lines.push(format!("{} ({} ms)", t("routeReady"), r.millis)),
        None => {}
    }
    if !r.interface.is_empty() {
        lines.push(tf("routeInterface", &[&format!("{} {}", r.interface, r.address)]));
    }
    if !r.proxy.is_empty() {
        lines.push(tf("routeProxy", &[&r.proxy]));
    }
    if r.system_proxy {
        lines.push(t("routeSystemProxy").into());
    }
    let key = format!("dns_{}", r.dns);
    if crate::text::has(&key) {
        let servers = if r.dns_servers.is_empty() { String::new() } else { format!(" ({})", r.dns_servers.join(", ")) };
        lines.push(tf("routeDns", &[&format!("{}{servers}", t(&key))]));
    }
    if r.dns == "vpn" {
        lines.push(t("vpnIpv4").into());
    }
    if !r.exit.is_empty() {
        lines.push(tf("routeExit", &[&r.exit]));
    }
    lines.join("\n")
}

fn consent_card(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    let ok = app.consented();
    card(ui, &th, |ui| {
        widgets::row(
            ui,
            |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                art::put(
                    ui,
                    if ok { "shield-check" } else { "shield-alert" },
                    r.center(),
                    18.0,
                    if ok { th.good } else { th.bad },
                );
                ui.label(t(if ok { "consentGiven" } else { "consentMissing" }));
            },
            |ui| {
                if button(ui, &th, "", t("review"), Look::Plain).clicked() {
                    if app.consented() {
                        app.run(Ask::OpenUrl { url: format!("{REPO}/blob/main/DISCLAIMER.md") });
                    } else {
                        app.with_consent(Then::Nothing);
                    }
                }
            },
        );
    });
}

fn p2p(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    consent_card(app, ui);
    cloud_first(app, ui);
    title(ui, t("torrent"));
    switch(app, ui, t("dht"), t("dhtHint"), |s| &mut s.torrent.dht);
    switch(app, ui, t("giveBack"), t("giveBackHint"), |s| &mut s.torrent.upload);
    switch(app, ui, t("flags"), t("flagsHint"), |s| &mut s.torrent.flags);
    let v = app.settings.torrent.clone();
    let c = std::cell::RefCell::new(&mut *app);
    halves(
        ui,
        |ui| {
            amount(&mut c.borrow_mut(), ui, t("uploadLimit"), v.upload_limit / 1024, 0..=10_000_000, |s, n| {
                s.torrent.upload_limit = n * 1024
            })
        },
        |ui| amount(&mut c.borrow_mut(), ui, t("peers"), v.peers as u64, 5..=500, |s, n| s.torrent.peers = n as usize),
    );
    hint(ui, &th, t("defaultAppHint"));
    if button(ui, &th, "", t("defaultApp"), Look::Plain).clicked() {
        app.run(Ask::ChooseDefaults);
    }

    title(ui, t("trackersGlobal"));
    if s.trackers.is_none() {
        s.trackers = Some(String::new());
        app.ask(Ask::Trackers { id: None }, |app, l: Vec<String>| {
            if let Some(crate::app::Dialog::Settings(s)) = &mut app.dialog {
                s.trackers = Some(l.join("\n"));
            }
        });
    }
    let text = s.trackers.get_or_insert_default();
    widgets::lines(ui, text, 4, "udp://tracker.example.org:1337/announce");
    let list: Vec<String> = text.lines().map(Into::into).collect();
    if !s.problem.is_empty() {
        widgets::colored(ui, &s.problem, th.bad);
    }
    if button(ui, &th, "", t("save"), Look::Plain).clicked() {
        app.ask_or(Ask::SetTrackers { id: None, list }, |app, r: Result<Vec<String>, Failure>| {
            let mut done = None;
            if let Some(crate::app::Dialog::Settings(s)) = &mut app.dialog {
                match r {
                    Ok(l) => {
                        s.problem.clear();
                        s.trackers = Some(l.join("\n"));
                        done = Some(l.len());
                    }
                    Err(e) => s.problem = failure(&e.code, &e.message),
                }
            }
            if let Some(n) = done {
                app.notify(tf("trackersSaved", &[&n.to_string()]), Tone::Good, None);
            }
        });
    }
    hint(ui, &th, t("trackersHint"));

    title(ui, t("seedTitle"));
    let mut r = v.seed.clone();
    if seed_rule(ui, &th, "all", t("seedAfter"), &mut r) {
        app.change(|s| s.torrent.seed = r);
    }
    for (n, site) in v.seed_sites.iter().enumerate() {
        card(ui, &th, |ui| {
            let mut x = site.clone();
            let mut gone = false;
            field(ui, &th, t("seedSite"), |ui| {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 40.0;
                    if let Some(h) =
                        ui.allocate_ui(vec2(width, 34.0), |ui| setting(ui, ("site", n), &site.host, "tracker.example.org")).inner
                    {
                        x.host = h;
                    }
                    gone = icon_button(ui, &th, "trash-2", t("remove")).clicked();
                });
            });
            seed_rule(ui, &th, &format!("site{n}"), t("seedAfter"), &mut x.rule);
            if gone {
                app.change(|s| drop(s.torrent.seed_sites.remove(n)));
            } else if x != *site {
                app.change(|s| s.torrent.seed_sites[n] = x);
            }
        });
    }
    if button(ui, &th, "plus", t("seedAddSite"), Look::Plain).clicked() {
        app.change(|s| {
            s.torrent
                .seed_sites
                .push(SeedSite { host: String::new(), rule: SeedRule { mode: SeedMode::Always, ..SeedRule::default() } })
        });
    }
    amount(app, ui, t("maxSeeding"), v.max_seeding as u64, 1..=50, |s, n| s.torrent.max_seeding = n as usize);
    hint(ui, &th, t("seedHint"));

    title(ui, t("usenet"));
    for x in app.settings.usenet.servers.clone() {
        card(ui, &th, |ui| news(app, ui, s, &x));
    }
    if button(ui, &th, "plus", t("addServer"), Look::Plain).clicked() {
        app.change(|s| s.usenet.servers.push(NewsServer { id: random_hex(6), ..NewsServer::default() }));
    }
    switch(app, ui, t("repair"), "", |s| &mut s.usenet.repair);
    switch(app, ui, t("extract"), "", |s| &mut s.usenet.extract);
    switch(app, ui, t("cleanup"), "", |s| &mut s.usenet.cleanup);
    card(ui, &th, |ui| tool(app, ui, "7zip", t("why7zip")));
}

fn news(app: &mut App, ui: &mut Ui, s: &mut State, old: &NewsServer) {
    let th = app.th;
    let mut x = old.clone();
    let name = format!("news:{}", old.id);
    let (mut test, mut gone) = (false, false);
    widgets::row(
        ui,
        |ui| {
            ui.label(egui::RichText::new(if old.host.is_empty() { t("newsServer") } else { &old.host }).font(bold(14.5)));
        },
        |ui| {
            gone = icon_button(ui, &th, "trash-2", t("remove")).clicked();
            test = ui.add_enabled_ui(!old.host.is_empty(), |ui| button(ui, &th, "", t("check"), Look::Plain)).inner.clicked();
        },
    );
    result(app, ui, &name);
    let c = std::cell::RefCell::new((&mut x, &mut *app, &mut *s));
    halves(
        ui,
        |ui| {
            let (x, ..) = &mut *c.borrow_mut();
            if let Some(v) = field(ui, &th, t("server"), |ui| setting(ui, ("host", &old.id), &old.host, "news.example.com")) {
                x.host = v;
            }
            if let Some(v) = field(ui, &th, t("username"), |ui| setting(ui, ("user", &old.id), &old.username, "")) {
                x.username = v;
            }
            if let Some(v) = field(ui, &th, t("connections"), |ui| number(ui, ("many", &old.id), old.connections as u64, 1..=60))
            {
                x.connections = v as usize;
            }
        },
        |ui| {
            let (x, app, s) = &mut *c.borrow_mut();
            if let Some(v) = field(ui, &th, t("port"), |ui| number(ui, ("port", &old.id), old.port.into(), 1..=65_535)) {
                x.port = v as u16;
            }
            secret(app, ui, s, &name, t("password"), |_| {});
        },
    );
    if toggle(ui, &th, &mut x.tls, t("tls"), "") {
        x.port = match (x.tls, x.port) {
            (true, 119) => 563,
            (false, 563) => 119,
            (_, p) => p,
        };
    }
    toggle(ui, &th, &mut x.backup, t("backup"), "");
    if gone {
        app.change(|s| s.usenet.servers.retain(|y| y.id != old.id));
    } else if serde_json::to_string(&x).ok() != serde_json::to_string(old).ok() {
        app.change(|s| {
            if let Some(y) = s.usenet.servers.iter_mut().find(|y| y.id == x.id) {
                *y = x;
            }
        });
    } else if test {
        app.test(name, Ask::CheckNews { server: x }, |_, _| t("works").into());
    }
}

fn indexers(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    hint(ui, &th, t("indexersHint"));
    if !app.consented() {
        consent_card(app, ui);
    }
    for x in app.settings.indexers.clone() {
        card(ui, &th, |ui| indexer(app, ui, s, &x));
    }
    let kinds = [
        (IndexerKind::Prowlarr, "kind_prowlarr"),
        (IndexerKind::Torznab, "kind_torznab"),
        (IndexerKind::Newznab, "kind_newznab"),
        (IndexerKind::Web, "kind_web"),
    ];
    ui.horizontal_wrapped(|ui| {
        for (kind, name) in kinds {
            if button(ui, &th, "plus", t(name), Look::Plain).clicked() {
                let url = match kind {
                    IndexerKind::Prowlarr => "http://localhost:9696",
                    IndexerKind::Web => "https://example.org/search?q={query}",
                    _ => "",
                };
                let new = Indexer {
                    id: random_hex(6),
                    name: t(name).split(' ').next().unwrap_or("").into(),
                    kind,
                    url: url.into(),
                    enabled: kind != IndexerKind::Web,
                    ..Indexer::default()
                };
                app.change(|s| s.indexers.push(new));
            }
        }
    });
}

fn indexer(app: &mut App, ui: &mut Ui, s: &mut State, old: &Indexer) {
    let th = app.th;
    let mut x = old.clone();
    let key = format!("indexer:{}", old.id);
    let (mut test, mut gone) = (false, false);
    widgets::row(
        ui,
        |ui| {
            ui.label(egui::RichText::new(&old.name).font(bold(14.5)));
        },
        |ui| {
            gone = icon_button(ui, &th, "trash-2", t("remove")).clicked();
            test = ui
                .add_enabled_ui(!old.url.is_empty() && app.consented(), |ui| button(ui, &th, "", t("check"), Look::Plain))
                .inner
                .clicked();
        },
    );
    result(app, ui, &key);
    if let Some(v) = field(ui, &th, t("name"), |ui| setting(ui, ("name", &old.id), &old.name, "")).filter(|v| !v.is_empty()) {
        x.name = v;
    }
    let (place, help) = match old.kind {
        IndexerKind::Prowlarr => ("http://localhost:9696", t("prowlarrHint")),
        IndexerKind::Web => ("https://example.org/search?q={query}", t("webHint")),
        _ => ("https://indexer.example/api", t("torznabHint")),
    };
    if let Some(v) = field(ui, &th, t("address"), |ui| setting(ui, ("url", &old.id), &old.url, place)) {
        x.url = v;
    }
    if old.kind == IndexerKind::Web {
        let w = std::cell::RefCell::new(&mut x.web);
        let one = |ui: &mut Ui, label: &str, place: &str, get: fn(&mut WebRules) -> &mut String| {
            let mut rules = w.borrow_mut();
            let value = get(&mut rules);
            let now = value.clone();
            if let Some(v) = field(ui, &th, t(label), |ui| setting(ui, (label, &old.id), &now, place)) {
                *value = v;
            }
        };
        halves(
            ui,
            |ui| {
                one(ui, "rule_rows", "table tr.result", |r| &mut r.rows);
                one(ui, "rule_link", "a[href^=\"magnet:\"]@href", |r| &mut r.link);
                one(ui, "rule_seeders", "td.seeds", |r| &mut r.seeders);
                one(ui, "rule_date", "td.date", |r| &mut r.date);
            },
            |ui| {
                one(ui, "rule_title", "a.title", |r| &mut r.title);
                one(ui, "rule_size", "td.size", |r| &mut r.size);
                one(ui, "rule_leechers", "td.leeches", |r| &mut r.leechers);
            },
        );
        toggle(ui, &th, &mut x.web.usenet, t("rule_usenet"), "");
    } else {
        let again = (key.clone(), old.id.clone());
        secret(app, ui, s, &key, t("apiKey"), move |app| check_indexer(app, again.0, again.1));
    }
    hint(ui, &th, help);
    toggle(ui, &th, &mut x.enabled, t("searchNow"), "");
    if gone {
        app.change(|s| s.indexers.retain(|y| y.id != old.id));
    } else if x != *old {
        app.change(|s| {
            if let Some(y) = s.indexers.iter_mut().find(|y| y.id == x.id) {
                *y = x;
            }
        });
    } else if test {
        check_indexer(app, key, old.id.clone());
    }
}

fn check_indexer(app: &mut App, name: String, indexer: String) {
    if !app.consented() {
        return;
    }
    app.test(name, Ask::TestIndexer { indexer }, |_, v| {
        let list: Vec<String> = serde_json::from_value(v).unwrap_or_default();
        if list.is_empty() {
            t("works").into()
        } else {
            tf("worksWith", &[&list.len().to_string(), &list.join(", ")])
        }
    });
}

/// Asks from time to time whether the code has been confirmed.
fn signing_in(app: &mut App, ctx: &egui::Context, s: &mut State) {
    let Some(c) = &mut s.code else { return };
    ctx.request_repaint_after(Duration::from_secs(1));
    if Instant::now() > c.end {
        s.code = None;
        return;
    }
    if c.asking || Instant::now() < c.next {
        return;
    }
    (c.asking, c.next) = (true, Instant::now() + c.every);
    let account = c.account.clone();
    let ask = Ask::FinishSignIn { provider: c.provider.clone(), account: account.clone(), code: c.device.clone() };
    app.ask_or(ask, move |app, r: Result<bool, Failure>| {
        let done = r.unwrap_or(false);
        let code = match &mut app.dialog {
            Some(crate::app::Dialog::Settings(s) | crate::app::Dialog::Setup(s)) => &mut s.code,
            _ => return,
        };
        if let Some(c) = code {
            c.asking = false;
        }
        if done {
            *code = None;
            app.secrets.push(format!("account:{account}"));
            check_account(app, account);
        }
    });
}

fn check_account(app: &mut App, account: String) {
    app.test(format!("account:{account}"), Ask::AccountInfo { account }, |_, v| {
        let i: AccountInfo = serde_json::from_value(v).unwrap_or_default();
        let until = match i.expires.parse::<i64>() {
            Ok(n) => crate::text::date(n * 1000),
            Err(_) => i.expires.chars().take(10).collect(),
        };
        let mut parts = vec![t("works").to_owned(), i.plan];
        parts.extend((i.downloaded > 0).then(|| tf("loadedThere", &[&size(i.downloaded)])));
        parts.extend((!until.is_empty()).then(|| tf("untilDate", &[&until])));
        parts.retain(|p| !p.is_empty());
        parts.join(" · ")
    });
}

fn clouds(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    hint(ui, &th, t("cloudsHint"));
    switch(app, ui, t("cachedOnly"), t("cachedOnlyHint"), |s| &mut s.cached_only);
    for a in app.settings.accounts.clone() {
        let Some(p) = app.provider(&a.id) else { continue };
        let key = format!("account:{}", a.id);
        let name = app.account_name(&a.id);
        card(ui, &th, |ui| {
            let (mut test, mut gone) = (false, false);
            widgets::row(
                ui,
                |ui| {
                    ui.label(egui::RichText::new(&name).font(bold(14.5)));
                },
                |ui| {
                    gone = icon_button(ui, &th, "trash-2", t("remove")).clicked();
                    test = app.has_secret(&key) && button(ui, &th, "", t("check"), Look::Plain).clicked();
                    if p.sign_in && button(ui, &th, "", t("signIn"), Look::Main).clicked() {
                        sign_in(app, a.id.clone(), p.id);
                    }
                },
            );
            result(app, ui, &key);
            if let Some(c) = s.code.as_ref().filter(|c| c.account == a.id) {
                ui.horizontal(|ui| {
                    ui.label(t("signInCode"));
                    ui.add(egui::Label::new(egui::RichText::new(&c.code).font(bold(19.0))).selectable(true));
                    if link(ui, &th, t("openPage")).clicked() {
                        app.run(Ask::OpenUrl { url: c.url.clone() });
                    }
                });
            }
            let account = a.id.clone();
            secret(app, ui, s, &key, t("apiKey"), move |app| check_account(app, account));
            if link(ui, &th, t("getKey")).clicked() {
                app.run(Ask::OpenUrl { url: p.key_url.into() });
            }
            if p.links {
                let mut on = a.links;
                if toggle(ui, &th, &mut on, t("unlockLinks"), &tf("unlockLinksHint", &[p.name])) {
                    app.change(|s| s.accounts.iter_mut().filter(|x| x.id == a.id).for_each(|x| x.links = on));
                }
            }
            if gone {
                app.change(|s| s.accounts.retain(|x| x.id != a.id));
            } else if test {
                check_account(app, a.id.clone());
            }
        });
    }
    cloud_first(app, ui);
    let mut v = "";
    let mut list = vec![("", t("choose").to_owned())];
    list.extend(PROVIDERS.iter().map(|p| (p.id, p.name.to_owned())));
    if field(ui, &th, t("addAccount"), |ui| select(ui, "add-account", &mut v, &list)) {
        let links = PROVIDERS.iter().any(|p| p.id == v && p.links);
        app.change(|s| s.accounts.push(Account { id: random_hex(6), provider: v.into(), links, ..Account::default() }));
    }
}

fn sign_in(app: &mut App, account: String, provider: &str) {
    let provider = provider.to_owned();
    app.ask(Ask::StartSignIn { provider: provider.clone() }, move |app, i: SignIn| {
        app.run(Ask::OpenUrl { url: i.url.clone() });
        if let Some(crate::app::Dialog::Settings(s) | crate::app::Dialog::Setup(s)) = &mut app.dialog {
            let every = Duration::from_secs(i.interval.max(3));
            let now = Instant::now();
            s.code = Some(Code {
                account,
                provider,
                code: i.code,
                url: i.url,
                device: i.device_code,
                every,
                next: now + every,
                end: now + Duration::from_secs(600),
                asking: false,
            });
        }
    });
}

fn storage(app: &mut App, ui: &mut Ui, s: &mut State) {
    let th = app.th;
    hint(ui, &th, t("storageHint"));
    for d in app.settings.destinations.clone() {
        let Some(service) = SERVICES.iter().find(|x| x.id == d.kind) else { continue };
        let needs = if d.kind == "proton" { "proton" } else { "rclone" };
        let name = format!("storage:{}", d.id);
        card(ui, &th, |ui| {
            let (mut test, mut gone, mut sign) = (false, false, false);
            widgets::row(
                ui,
                |ui| {
                    ui.label(egui::RichText::new(&d.name).font(bold(14.5)));
                },
                |ui| {
                    gone = icon_button(ui, &th, "trash-2", t("remove")).clicked();
                    if app.installed(needs) {
                        test = button(ui, &th, "", t("check"), Look::Plain).clicked();
                        sign = service.fields.is_empty() && button(ui, &th, "", t("signIn"), Look::Main).clicked();
                    }
                },
            );
            result(app, ui, &name);
            if app.results.get(&name).is_some_and(|r| r.is_none())
                && !app.sign_in_page.is_empty()
                && link(ui, &th, t("openPage")).clicked()
            {
                app.run(Ask::OpenUrl { url: app.sign_in_page.clone() });
            }
            if !app.installed(needs) {
                tool(app, ui, needs, &tf("whyTool", &[&d.name]));
            }
            let mut x = d.clone();
            let c = std::cell::RefCell::new(&mut x);
            halves(
                ui,
                |ui| {
                    if let Some(v) =
                        field(ui, &th, t("name"), |ui| setting(ui, ("name", &d.id), &d.name, "")).filter(|v| !v.is_empty())
                    {
                        c.borrow_mut().name = v;
                    }
                },
                |ui| {
                    if let Some(v) = field(ui, &th, t("targetFolder"), |ui| setting(ui, ("path", &d.id), &d.path, "")) {
                        c.borrow_mut().path = v;
                    }
                },
            );
            for f in service.fields {
                let key = format!("storage:{}:{}", d.id, f.key);
                let label = match f.key {
                    "pass" | "password" => t("password").to_owned(),
                    "user" | "username" => t("username").into(),
                    "email" => t("email").into(),
                    "host" => t("server").into(),
                    "port" => t("port").into(),
                    "url" => t("address").into(),
                    "region" => t("region").into(),
                    "endpoint" => t("endpoint").into(),
                    "library" => t("libraryName").into(),
                    other => format!("{} ({other})", t("accessKey")),
                };
                let label = if f.optional { format!("{label}, {}", t("optional")) } else { label };
                secret(app, ui, s, &key, &label, |_| {});
            }
            toggle(ui, &th, &mut x.delete_local, t("deleteLocal"), t("deleteLocalHint"));
            if gone {
                app.run(Ask::ForgetStorage { destination: d.id.clone() });
                app.change(|s| s.destinations.retain(|y| y.id != d.id));
            } else if serde_json::to_string(&x).ok() != serde_json::to_string(&d).ok() {
                app.change(|s| s.destinations.iter_mut().filter(|y| y.id == x.id).for_each(|y| *y = x.clone()));
            } else if sign {
                app.sign_in_page.clear();
                app.test(name.clone(), Ask::SignInStorage { destination: d.id.clone() }, |_, _| t("works").into());
            } else if test {
                app.test(name.clone(), Ask::CheckStorage { destination: d.id.clone() }, |_, _| t("works").into());
            }
        });
    }
    let mut v = "";
    let mut list = vec![("", t("choose").to_owned())];
    list.extend(SERVICES.iter().map(|x| (x.id, x.name.to_owned())));
    if field(ui, &th, t("addStorage"), |ui| select(ui, "add-storage", &mut v, &list)) {
        let name = SERVICES.iter().find(|x| x.id == v).map_or("", |x| x.name);
        app.change(|s| {
            s.destinations.push(Destination {
                id: random_hex(4),
                name: name.into(),
                kind: v.into(),
                path: "Downdraft".into(),
                delete_local: false,
            })
        });
    }
}

fn extension(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    ui.label(t("extHint"));
    ui.horizontal(|ui| {
        if button(ui, &th, "puzzle", t("extFirefox"), Look::Main).clicked() {
            app.run(Ask::InstallExtension { browser: "firefox".into() });
        }
        if button(ui, &th, "", t("extChrome"), Look::Plain).clicked() {
            app.run(Ask::InstallExtension { browser: "chrome".into() });
        }
    });
}

fn browser(app: &mut App, ui: &mut Ui) {
    switch(app, ui, t("integration"), t("integrationHint"), |s| &mut s.browser_integration);
    switch(app, ui, t("confirmBrowser"), t("confirmBrowserHint"), |s| &mut s.confirm_browser);
    extension(app, ui);
}

fn about(app: &mut App, ui: &mut Ui) {
    let th = app.th;
    ui.label(egui::RichText::new(format!("Downdraft {}", app.version)).font(bold(22.0)));
    card(ui, &th, |ui| {
        let u = app.update.clone();
        let (text, label) = match &u.version {
            Some(v) if u.ready => (tf("updateReady", &[v]), t("updateRestart")),
            Some(v) if u.portable => (tf("updateReady", &[v]), t("openPage")),
            _ => (
                app.results.get("update").cloned().flatten().and_then(Result::ok).unwrap_or(t("autoUpdateHint").into()),
                t("checkNow"),
            ),
        };
        ui.label(text);
        if button(ui, &th, "refresh-cw", label, Look::Plain).clicked() {
            if u.ready {
                app.run(Ask::InstallUpdate);
            } else if u.version.is_some() && u.portable {
                app.run(Ask::OpenUrl { url: format!("{REPO}/releases/latest") });
            } else {
                app.ask(Ask::CheckUpdate, |app, u: crate::protocol::UpdateState| {
                    if u.version.is_none() {
                        app.results.insert("update".into(), Some(Ok(t("upToDate").into())));
                    }
                    app.update = u;
                });
            }
        }
    });
    ui.label(t("aboutBody"));
    hint(ui, &th, t("aboutLegal"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (label, path) in [
            ("sourceCode", ""),
            ("disclaimer", "/blob/main/DISCLAIMER.md"),
            ("privacyPolicy", "/blob/main/PRIVACY.md"),
            ("licenses", "/blob/main/THIRD-PARTY-NOTICES.md"),
            ("reportProblem", "/issues"),
        ] {
            if link(ui, &th, t(label)).clicked() {
                app.run(Ask::OpenUrl { url: format!("{REPO}{path}") });
            }
        }
    });
}

// ---- first start ---------------------------------------------------------------------

/// A few questions, each with a sensible answer already chosen.
pub fn setup(app: &mut App, ctx: &egui::Context, s: &mut State) {
    const STEPS: [&str; 7] = ["welcome", "wizBasics", "wizLooks", "wizBrowser", "wizP2p", "wizVideo", "wizSafety"];
    signing_in(app, ctx, s);
    let step = s.step;
    let mut to = None;
    let end = frame(app, ctx, t(STEPS[step]), 680.0, |app, ui| {
        let th = app.th;
        let height = (ui.ctx().content_rect().height() - 250.0).min(430.0);
        egui::ScrollArea::vertical()
            .id_salt(("setup", step))
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 18 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
                    match step {
                        0 => {
                            ui.label(t("welcomeBody"));
                            language(app, ui);
                            theme_choice(app, ui);
                            accents(app, ui);
                        }
                        1 => {
                            download_dir(app, ui);
                            switch(app, ui, t("categoryDirs"), t("categoryDirsHint"), |s| &mut s.use_category_dirs);
                            switch(app, ui, t("autostart"), "", |s| &mut s.autostart);
                            switch(app, ui, t("tray"), t("trayHint"), |s| &mut s.close_to_tray);
                            switch(app, ui, t("autoUpdate"), t("autoUpdateHint"), |s| &mut s.auto_update);
                        }
                        2 => {
                            widgets::colored(ui, t("privacyFirst"), th.good);
                            logos(app, ui);
                            switch(app, ui, t("flags"), t("flagsHint"), |s| &mut s.torrent.flags);
                        }
                        3 => {
                            extension(app, ui);
                            switch(app, ui, t("confirmBrowser"), t("confirmBrowserHint"), |s| &mut s.confirm_browser);
                            switch(app, ui, t("clipboard"), "", |s| &mut s.watch_clipboard);
                        }
                        4 => {
                            consent_card(app, ui);
                            if app.consented() {
                                let mut r = app.settings.p2p_route;
                                if field(ui, &th, t("routeP2p"), |ui| select(ui, "p2p-way", &mut r, &routes())) {
                                    app.change(|s| s.p2p_route = r);
                                }
                                hint(ui, &th, t("vpnHint"));
                                let mut r = app.settings.torrent.seed.clone();
                                if seed_rule(ui, &th, "setup", t("seedAfter"), &mut r) {
                                    app.change(|s| s.torrent.seed = r);
                                }
                            }
                            title(ui, t("clouds"));
                            clouds(app, ui, s);
                        }
                        5 => videos(app, ui),
                        _ => {
                            scan(app, ui, s);
                            ui.separator();
                            ui.label(t("wizDoneBody"));
                            hint(ui, &th, t("wizAgain"));
                        }
                    }
                });
            });
        foot(ui, |ui| {
            let last = step + 1 == STEPS.len();
            if button(ui, &th, "", t(if last { "letsGo" } else { "next" }), Look::Main).clicked() {
                to = Some(step + 1);
            }
            if button(ui, &th, "", t(if step == 0 { "skip" } else { "back" }), Look::Plain).clicked() {
                to = Some(if step == 0 { STEPS.len() } else { step - 1 });
            }
            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                for n in 0..STEPS.len() {
                    let (r, _) = ui.allocate_exact_size(vec2(6.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.5, if n == step { th.accent } else { th.track });
                }
            });
        });
    });
    match to {
        Some(n) if n < STEPS.len() => s.step = n,
        None if !end => {}
        _ => {
            app.change(|s| s.welcomed = true);
            app.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_can_be_found() {
        for page in &PAGES {
            assert!(crate::text::has(page.name), "{}", page.name);
            assert!(page.group.is_none_or(|g| g.is_empty() || crate::text::has(g)));
            for key in page.settings {
                assert!(crate::text::has(key), "{key}");
            }
        }
        crate::text::set_language("en");
        let pages = |q: &str| matches(q).iter().map(|&(n, _)| PAGES[n].id).collect::<Vec<_>>();
        assert!(pages("proxy").contains(&"network"));
        assert!(pages("NOTIFICATIONS file names").contains(&"privacy"));
        assert!(pages("  ").is_empty() && pages("qqqq").is_empty());
        assert_eq!(PAGES[State::at("storage").page].id, "clouds");
    }
}
