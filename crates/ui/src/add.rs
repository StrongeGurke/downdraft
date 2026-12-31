//! Adding downloads: checks what is behind a link before anything starts.

use crate::{
    app::{App, Dialog, Then, Tone},
    dialogs::{body, foot, modal},
    protocol::Ask,
    settings,
    text::{failure, last, size, t, tf},
    theme::{bold, regular},
    widgets::{self, button, icon_button, link, Look},
};
use downdraft_engine::*;
use eframe::egui::{self, vec2, Sense, Ui};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Goal {
    Here,
    Through,
    Cloud,
}

pub struct State {
    text: String,
    /// What came with the links, for example cookies from the browser.
    given: Vec<NewDownload>,
    /// Torrent and NZB files.
    sources: Vec<NewDownload>,
    urls: Vec<String>,
    /// When the check is due, and which one is the latest.
    due: Option<Instant>,
    turn: u64,
    checking: bool,
    probe: Option<Probe>,
    problem: Option<Failure>,
    wanted: Vec<bool>,
    /// Narrows a long list of files or videos.
    filter: String,
    name: String,
    dir: String,
    queue: String,
    route: Option<Route>,
    goal: Option<Goal>,
    account: String,
    airlock: bool,
    /// What the services say about having it already.
    cached: Vec<Availability>,
    cached_only: bool,
    record: bool,
    tags: String,
    priority: Priority,
    as_video: bool,
    video: VideoOptions,
    seed: Option<SeedRule>,
    upload: String,
    user: String,
    password: String,
    referer: String,
    checksum: String,
    limit: String,
    connections: String,
    trackers: String,
    private: bool,
    more: bool,
    busy: bool,
    focus: bool,
}

impl State {
    pub fn new(app: &App, given: Vec<NewDownload>) -> Self {
        let (sources, links): (Vec<_>, Vec<_>) = given.into_iter().partition(|d| d.source.is_some());
        Self {
            text: links.iter().map(|d| d.url.as_str()).collect::<Vec<_>>().join("\n"),
            referer: links.first().and_then(|d| d.referer.clone()).unwrap_or_default(),
            given: links,
            sources,
            urls: Vec::new(),
            due: Some(Instant::now()),
            turn: 0,
            checking: false,
            probe: None,
            problem: None,
            wanted: Vec::new(),
            filter: String::new(),
            name: String::new(),
            dir: String::new(),
            queue: MAIN_QUEUE.into(),
            route: None,
            goal: None,
            account: String::new(),
            airlock: false,
            cached: Vec::new(),
            cached_only: app.settings.cached_only,
            record: false,
            tags: String::new(),
            priority: Priority::default(),
            as_video: false,
            video: app.settings.video.clone(),
            seed: None,
            upload: String::new(),
            user: String::new(),
            password: String::new(),
            checksum: String::new(),
            limit: String::new(),
            connections: String::new(),
            trackers: String::new(),
            private: false,
            more: false,
            busy: false,
            focus: true,
        }
    }

    /// More downloads from outside while the dialog is open.
    pub fn extend(&mut self, given: Vec<NewDownload>) {
        for d in given {
            if d.source.is_some() {
                self.sources.push(d);
            } else {
                if !self.text.is_empty() {
                    self.text.push('\n');
                }
                self.text.push_str(&d.url);
                self.given.push(d);
            }
        }
        self.look_again();
    }

    pub fn look_again(&mut self) {
        self.due = Some(Instant::now());
    }

    fn later(&mut self) {
        self.due = Some(Instant::now() + Duration::from_millis(300));
    }

    fn count(&self) -> usize {
        self.urls.len() + self.sources.len()
    }

    fn kind(&self) -> Kind {
        match &self.probe {
            Some(p) => p.kind,
            None if self.urls.iter().any(|u| u.starts_with("magnet:")) => Kind::Torrent,
            None => Kind::Http,
        }
    }

    /// A link with everything that belongs to it, and to no other one.
    fn base(&self, url: &str) -> NewDownload {
        let given = self.given.iter().find(|d| d.url == url).cloned().unwrap_or_default();
        let secrets = Secrets { username: self.user.clone(), password: self.password.clone(), ..given.secrets };
        let referer = Some(self.referer.clone()).filter(|r| !r.is_empty());
        let video = self.as_video.then(|| self.video.clone());
        NewDownload { url: url.into(), referer, secrets, route: self.route, video, ..given }
    }
}

/// Changes the open dialog, if it is still the same check.
fn with(app: &mut App, turn: u64, f: impl FnOnce(&mut State)) {
    if let Some(Dialog::Add(s)) = &mut app.dialog {
        if s.turn == turn {
            f(s);
        }
    }
}

fn check(app: &mut App, s: &mut State) {
    s.due = None;
    s.turn += 1;
    let turn = s.turn;
    app.ask(Ask::Expand { text: s.text.clone() }, move |app, urls: Vec<String>| {
        let mut next = None;
        with(app, turn, |s| {
            s.urls = urls;
            (s.probe, s.problem, s.checking) = (None, None, false);
            s.cached.clear();
            if s.count() == 1 {
                let download =
                    s.sources.first().cloned().map_or_else(|| s.base(&s.urls[0]), |d| NewDownload { route: s.route, ..d });
                s.checking = true;
                next = Some(download);
            }
        });
        let Some(download) = next else { return };
        app.ask_or(Ask::Probe { download: Box::new(download) }, move |app, r: Result<Probe, Failure>| {
            with(app, turn, |s| {
                s.checking = false;
                match r {
                    Ok(p) => {
                        s.wanted = match &p.video {
                            Some(v) if !v.entries.is_empty() => vec![true; v.entries.len()],
                            _ => p.files.iter().map(|f| f.selected).collect(),
                        };
                        s.probe = Some(p);
                    }
                    Err(e) => s.problem = Some(e),
                }
            });
            ask_cached(app, turn);
        });
    });
}

/// TorBox and the like may have a torrent already.
fn ask_cached(app: &mut App, turn: u64) {
    let Some(Dialog::Add(s)) = &app.dialog else { return };
    // Only asked on its own if torrents go to a service anyway, as asking tells
    // it what the torrent is.
    if s.turn == turn && s.kind() == Kind::Torrent && !app.settings.cloud_first.is_empty() {
        availability(app, turn);
    }
}

fn availability(app: &mut App, turn: u64) {
    let Some(Dialog::Add(s)) = &app.dialog else { return };
    let source = s.probe.as_ref().and_then(|p| p.source.clone()).or_else(|| s.sources.first().and_then(|d| d.source.clone()));
    let ask = Ask::Availability { url: s.urls.first().cloned().unwrap_or_default(), source };
    app.ask_or(ask, move |app, r: Result<Vec<Availability>, Failure>| with(app, turn, |s| s.cached = r.unwrap_or_default()));
}

pub fn submit(app: &mut App, start: bool) {
    let Some(Dialog::Add(mut s)) = app.dialog.take() else { return };
    let downloads = collect(app, &s);
    if downloads.is_empty() || s.busy {
        app.dialog = Some(Dialog::Add(s));
        return;
    }
    s.busy = true;
    let title = match (&s.probe, downloads.len()) {
        (Some(p), 1) if !p.file_name.is_empty() => p.file_name.clone(),
        (_, 1) => last(&downloads[0].url).to_owned(),
        (_, n) => tf("nLinks", &[&n.to_string()]),
    };
    let quiet = start && downloads.len() == 1;
    let own: Vec<String> = s.trackers.lines().filter(|l| !l.trim().is_empty()).map(Into::into).collect();
    app.dialog = Some(Dialog::Add(s));
    // Trackers of the user have to be there before the first announce.
    let begin = start && own.is_empty();
    app.ask_or(Ask::Add { downloads, start: begin }, move |app, r: Result<Vec<Id>, Failure>| match r {
        Ok(ids) => {
            app.selection = ids.first().copied().into_iter().collect();
            app.close();
            if !quiet {
                app.notify(tf("tAdded", &[&title]), Tone::Good, None);
            }
            if own.is_empty() {
                return;
            }
            let id = ids.first().copied();
            app.ask(Ask::SetTrackers { id, list: own }, move |app, _: Vec<String>| {
                if start {
                    app.run(Ask::Resume { ids });
                }
            });
        }
        Err(e) => {
            if let Some(Dialog::Add(s)) = &mut app.dialog {
                (s.busy, s.problem) = (false, Some(e));
            }
        }
    });
}

fn partner(app: &App, s: &State) -> Option<String> {
    let kind = s.kind();
    let fits = |id: &str| {
        app.provider(id).is_some_and(|p| match kind {
            Kind::Torrent => p.torrents,
            Kind::Usenet => p.usenet,
            _ if !s.sources.is_empty() && s.probe.is_none() => p.torrents || p.usenet,
            _ => p.links || p.web,
        })
    };
    let list: Vec<&str> = app.settings.accounts.iter().map(|a| a.id.as_str()).filter(|a| fits(a)).collect();
    if s.account == AUTO_ACCOUNT && !list.is_empty() {
        return Some(AUTO_ACCOUNT.into());
    }
    let named = |id: &str| list.iter().find(|a| **a == id).copied();
    named(&s.account).or(named(&app.settings.cloud_first)).or(list.first().copied()).map(Into::into)
}

fn goal(app: &App, s: &State, partner: Option<&str>) -> Goal {
    let Some(p) = partner else { return Goal::Here };
    let p2p = s.kind().is_p2p() || !s.sources.is_empty();
    s.goal.unwrap_or(match (p2p && app.settings.cloud_first == p, app.settings.cloud_keep) {
        (true, true) => Goal::Cloud,
        (true, false) => Goal::Through,
        _ => Goal::Here,
    })
}

fn collect(app: &App, s: &State) -> Vec<NewDownload> {
    let partner = partner(app, s);
    let goal = goal(app, s, partner.as_deref());
    let single = s.count() == 1;
    let text = |v: &str| Some(v.trim().to_owned()).filter(|v| !v.is_empty());
    let entries = s.probe.as_ref().and_then(|p| p.video.as_ref()).map(|v| v.entries.as_slice()).unwrap_or_default();
    let some = s.probe.as_ref().is_some_and(|p| !p.files.is_empty()) && s.wanted.iter().any(|w| !w);
    let common = |d: NewDownload| NewDownload {
        dir: text(&s.dir).map(PathBuf::from),
        queue: Some(s.queue.clone()),
        connections: s.connections.trim().parse().ok(),
        speed_limit: s.limit.trim().parse::<u64>().unwrap_or(0) * 1024,
        route: s.route,
        account: partner.clone().filter(|_| goal != Goal::Here),
        keep: goal == Goal::Cloud && partner.as_deref() != Some(AUTO_ACCOUNT),
        cached_only: (goal != Goal::Here).then_some(s.cached_only),
        record: s.record && s.probe.as_ref().is_some_and(|p| p.live),
        tags: s.tags.split(',').map(str::trim).filter(|t| !t.is_empty()).map(Into::into).collect(),
        priority: s.priority,
        airlock: goal == Goal::Cloud && s.airlock,
        upload: text(&s.upload),
        incognito: s.private,
        seed: s.seed.clone().filter(|_| goal == Goal::Here),
        select: (single && some).then(|| s.wanted.iter().enumerate().filter(|w| *w.1).map(|w| w.0).collect()),
        ..d
    };
    if !entries.is_empty() {
        let one = |e: &Entry| {
            common(NewDownload {
                url: e.url.clone(),
                file_name: Some(e.title.clone()),
                video: Some(s.video.clone()),
                ..NewDownload::default()
            })
        };
        return entries.iter().zip(&s.wanted).filter(|e| *e.1).map(|e| one(e.0)).collect();
    }
    let film = s.probe.as_ref().filter(|p| p.kind == Kind::Video && single);
    let links = s.urls.iter().map(|u| {
        let mut d = s.base(u);
        if single {
            d.file_name = text(&s.name).or(d.file_name).or(film.map(|p| p.file_name.clone()));
            d.checksum = text(&s.checksum);
            // The contents of a magnet link are known already.
            d.source = s.probe.as_ref().and_then(|p| p.source.clone());
            d.video = film.map(|_| s.video.clone());
        }
        common(d)
    });
    let files = s.sources.iter().map(|d| {
        let mut d = d.clone();
        d.file_name = text(&s.name).filter(|_| single);
        common(d)
    });
    links.chain(files).collect()
}

pub fn show(app: &mut App, ctx: &egui::Context, s: &mut State) {
    if s.due.is_some_and(|d| d <= Instant::now()) {
        check(app, s);
    } else if let Some(d) = s.due {
        ctx.request_repaint_after(d - Instant::now());
    }
    let view = &*app;
    let mut act = Act::None;
    let ready = s.count() > 0 && !s.busy;
    let cloud = goal(view, s, partner(view, s).as_deref()) == Goal::Cloud;
    let end = modal(view, ctx, t("add"), 640.0, |ui| {
        body(ui, |ui| form(view, ui, s, &mut act));
        foot(ui, |ui| {
            let th = &view.th;
            if ui
                .add_enabled_ui(ready, |ui| button(ui, th, if cloud { "cloud" } else { "download" }, t("start"), Look::Main))
                .inner
                .clicked()
            {
                act = Act::Submit(true);
            }
            if ui.add_enabled_ui(ready, |ui| button(ui, th, "", t("later"), Look::Plain)).inner.clicked() {
                act = Act::Submit(false);
            }
        });
    });
    match act {
        Act::None => {}
        Act::Consent => app.with_consent(Then::Probe),
        // Runs after this dialog has been put back.
        Act::Submit(start) => {
            let p2p = s.kind().is_p2p() || !s.sources.is_empty();
            if p2p && !app.consented() {
                app.with_consent(Then::Submit(start));
            } else {
                app.later.push(Box::new(move |app| submit(app, start)));
            }
        }
        Act::Settings(page) => app.open_settings(page),
        Act::Tool(a) => settings::tool_act(app, Some(a)),
        Act::Availability => {
            let turn = s.turn;
            app.later.push(Box::new(move |app| availability(app, turn)));
        }
        Act::Show(id) => {
            app.view = crate::app::View::Status("all");
            app.query.clear();
            app.selection = vec![id];
            app.close();
        }
    }
    if end {
        app.close();
    }
}

enum Act {
    None,
    Consent,
    Submit(bool),
    Settings(&'static str),
    Tool(settings::ToolAct),
    Availability,
    Show(Id),
}

fn form(app: &App, ui: &mut Ui, s: &mut State, act: &mut Act) {
    let th = &app.th;
    let many = s.text.contains('\n');
    widgets::field(ui, th, t(if s.count() > 1 { "addresses" } else { "address" }), |ui| {
        ui.horizontal_top(|ui| {
            let width = ui.available_width() - 118.0;
            let r = ui
                .allocate_ui(vec2(width, 10.0), |ui| {
                    widgets::lines(ui, &mut s.text, if many { 5 } else { 2 }, "https://  magnet:")
                })
                .inner;
            if std::mem::take(&mut s.focus) {
                r.request_focus();
            }
            if r.has_focus() && !many && s.count() > 0 && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                s.text = s.text.trim_end().to_owned();
                *act = Act::Submit(true);
            }
            if r.changed() {
                s.later();
            }
            if widgets::button_in(ui, th, "magnet", t("chooseFileShort"), Look::Plain, Some(110.0))
                .on_hover_text(t("chooseFile"))
                .clicked()
            {
                if let Some(files) = rfd::FileDialog::new().add_filter("Torrent, NZB", &["torrent", "nzb"]).pick_files() {
                    s.sources.extend(App::read_files(&files));
                    s.look_again();
                }
            }
        });
    });
    if !s.sources.is_empty() {
        let mut gone = None;
        ui.horizontal_wrapped(|ui| {
            for (n, d) in s.sources.iter().enumerate() {
                widgets::chip(ui, th, d.file_name.as_deref().unwrap_or("?"));
                if icon_button(ui, th, "x", t("remove")).clicked() {
                    gone = Some(n);
                }
            }
        });
        if let Some(n) = gone {
            s.sources.remove(n);
            s.look_again();
        }
    }
    status(app, ui, s, act);

    let tools = ["yt-dlp", "ffmpeg"].iter().all(|x| app.installed(x));
    let page = s.probe.as_ref().is_some_and(|p| p.page && p.video.is_none());
    let missing = s.problem.as_ref().is_some_and(|e| e.code == "missing");
    if page && !tools || missing {
        widgets::card(ui, th, |ui| {
            ui.label(t("pageHint"));
            let mut a = None;
            settings::video_tools(app, ui, &mut a);
            if let Some(a) = a {
                *act = Act::Tool(a);
            }
        });
        if missing && tools {
            s.look_again();
        }
    } else if page && link(ui, th, t("findVideo")).clicked() {
        s.as_video = true;
        s.look_again();
    }
    let film = s.probe.as_ref().and_then(|p| p.video.clone());
    let partner = partner(app, s);
    if let Some(p) = partner.as_deref().filter(|_| film.is_none()) {
        let auto = p == AUTO_ACCOUNT;
        let name = if auto { t("autoAccount").to_owned() } else { app.account_name(p) };
        let mut g = goal(app, s, Some(p));
        let mut options = vec![(Goal::Here, t("thisPc").to_owned()), (Goal::Through, tf("viaCloud", &[&name]))];
        let plan = app.provider(p);
        if plan.is_some_and(|x| x.library && (s.kind().is_p2p() || !s.sources.is_empty() || x.web)) {
            options.push((Goal::Cloud, tf("onlyCloud", &[&name])));
        }
        if auto && g == Goal::Cloud {
            g = Goal::Through;
        }
        widgets::field(ui, th, t("loadTo"), |ui| {
            if widgets::segments(ui, th, &mut g, &options) {
                s.goal = Some(g);
            }
        });
        if g != Goal::Here {
            widgets::hint(ui, th, &if g == Goal::Cloud { t("keepCloudHint").into() } else { tf("viaCloudHint", &[&name]) });
            let mut others: Vec<(String, String)> =
                app.settings.accounts.iter().map(|a| (a.id.clone(), app.account_name(&a.id))).collect();
            if others.len() > 1 {
                others.push((AUTO_ACCOUNT.into(), t("autoAccount").into()));
            }
            if others.len() > 1 {
                let mut a = p.to_owned();
                widgets::field(ui, th, t("cloudAccount"), |ui| {
                    if widgets::select(ui, "account", &mut a, &others) {
                        s.account = a;
                    }
                });
            }
            if g == Goal::Cloud && plan.is_some_and(|x| x.airlock) {
                widgets::toggle(ui, th, &mut s.airlock, t("airlock"), t("airlockHint"));
            }
            widgets::toggle(ui, th, &mut s.cached_only, t("cachedOnly"), t("cachedOnlyHint"));
            cache(app, ui, s, act);
        }
    } else if s.kind().is_p2p() {
        widgets::hint(ui, th, t("cloudTip"));
        if link(ui, th, t("addAccount")).clicked() {
            *act = Act::Settings("clouds");
        }
    }
    if s.probe.as_ref().is_some_and(|p| p.live) {
        widgets::toggle(ui, th, &mut s.record, t("recordLive"), t("recordLiveHint"));
    }
    if let Some(f) = &film {
        settings::video_choice(ui, th, &mut s.video, &f.heights);
    }
    files(app, ui, s, film.as_ref());

    let single = s.count() == 1 && film.as_ref().is_none_or(|f| f.entries.is_empty());
    if single {
        let hint = s
            .probe
            .as_ref()
            .map(|p| p.file_name.clone())
            .or(s.given.first().and_then(|d| d.file_name.clone()))
            .unwrap_or_default();
        widgets::field(ui, th, t("fileName"), |ui| widgets::input(ui, &mut s.name, &hint));
    }
    widgets::halves(
        ui,
        |ui| {
            let default =
                s.probe.as_ref().map_or(app.settings.download_dir.clone(), |p| p.dir.clone()).to_string_lossy().into_owned();
            widgets::field(ui, th, t("folder"), |ui| settings::folder(ui, th, &mut s.dir, &default));
        },
        |ui| {
            widgets::field(ui, th, t("queue"), |ui| {
                let list: Vec<_> = app.queues.iter().map(|q| (q.id.clone(), app.queue_name(&q.id))).collect();
                widgets::select(ui, "queue", &mut s.queue, &list);
            });
        },
    );
    let route = s.route.unwrap_or(if s.kind().is_p2p() { app.settings.p2p_route } else { app.settings.route });
    if s.kind().is_p2p() && route == Route::Tor {
        widgets::hint(ui, th, t("torP2p"));
    }
    if link(ui, th, &format!("{} {}", if s.more { "–" } else { "+" }, t("more"))).clicked() {
        s.more = !s.more;
    }
    if s.more {
        more(app, ui, s);
    }
}

/// Which services could hand it over at once.
fn cache(app: &App, ui: &mut Ui, s: &State, act: &mut Act) {
    let th = &app.th;
    if s.count() != 1 || s.checking {
        return;
    }
    if s.cached.is_empty() {
        if link(ui, th, t("checkCache")).clicked() {
            *act = Act::Availability;
        }
        return;
    }
    for a in &s.cached {
        let (key, color) = match a.state {
            CacheState::Cached => ("cache_cached", th.good),
            CacheState::Missing => ("cache_missing", th.dim),
            CacheState::Unknown => ("cache_unknown", th.dim),
        };
        let name = app.account_name(&a.account);
        match &a.problem {
            Some(e) => widgets::colored(ui, &format!("{name}: {}", failure(&e.code, &e.message)), th.bad),
            None => widgets::colored(ui, &format!("{name}: {}", t(key)), color),
        }
    }
    // Said before the start, not only when it has failed.
    if s.cached_only && s.cached.iter().all(|a| a.state != CacheState::Cached) {
        widgets::colored(ui, t("cachedOnlyNone"), th.bad);
    }
}

fn status(app: &App, ui: &mut Ui, s: &mut State, act: &mut Act) {
    let th = &app.th;
    let strong = |ui: &mut Ui, text: &str| {
        ui.label(egui::RichText::new(text).font(bold(14.5)));
    };
    ui.horizontal_wrapped(|ui| {
        if s.checking {
            return widgets::wait(ui, th, t(if s.kind() == Kind::Torrent { "checkingMagnet" } else { "checking" }));
        }
        if let Some(e) = &s.problem {
            if e.code == "consent" {
                widgets::hint(ui, th, t("consentNeeded"));
                if link(ui, th, t("review")).clicked() {
                    *act = Act::Consent;
                }
            } else {
                ui.add(egui::Label::new(egui::RichText::new(failure(&e.code, &e.message)).color(th.bad)).wrap());
            }
            return;
        }
        if s.count() > 1 {
            return strong(ui, &tf("nLinks", &[&s.count().to_string()]));
        }
        let Some(p) = &s.probe else { return widgets::hint(ui, th, t("addressHint")) };
        if let Some(v) = &p.video {
            strong(
                ui,
                &if v.entries.is_empty() { t("videoFound").into() } else { tf("nVideos", &[&v.entries.len().to_string()]) },
            );
            if !v.author.is_empty() {
                widgets::hint(ui, th, &v.author);
            }
            if let Some(d) = v.duration {
                widgets::hint(ui, th, &crate::text::duration(d as f64));
            }
            if let Some(n) = p.total.filter(|_| s.video.quality == app.settings.video.quality) {
                widgets::hint(ui, th, &tf("aboutSize", &[&size(n)]));
            }
        } else if p.page {
            strong(ui, t("isPage"));
        } else {
            let chosen: u64 = p.files.iter().zip(&s.wanted).filter(|f| *f.1).map(|f| f.0.size).sum();
            let total = if p.files.is_empty() { p.total } else { Some(chosen) };
            strong(ui, &if p.kind == Kind::Hls { t("stream").into() } else { total.map_or(t("unknownSize").into(), size) });
            if let Some(a) = s.cached.iter().find(|a| a.state == CacheState::Cached) {
                widgets::colored(ui, &tf("cachedAt", &[&app.account_name(&a.account)]), th.good);
            }
            if p.kind.is_p2p() {
                widgets::hint(ui, th, crate::shell::kind(p.kind));
            }
            if p.kind == Kind::Torrent && p.trackers > 0 {
                widgets::hint(ui, th, &tf("trackersCount", &[&p.trackers.to_string()]));
            }
            if p.private {
                widgets::hint(ui, th, t("privateTorrent"));
            }
            if !p.resumable {
                widgets::hint(ui, th, t("noResume"));
            }
        }
        if let Some(d) = &p.duplicate {
            let key = match d.reason {
                Reason::SameAddress => "dup_same-address",
                Reason::SameTorrent => "dup_same-torrent",
                Reason::SameChecksum => "dup_same-checksum",
                Reason::SimilarAddress => "dup_similar-address",
                Reason::FileExists => "dup_file-exists",
                Reason::History => "dup_history",
            };
            widgets::colored(ui, t(key), if d.certain() { th.bad } else { th.dim });
            if let Some(id) = d.id {
                if link(ui, th, t("showExisting")).clicked() {
                    *act = Act::Show(id);
                }
            }
        }
    });
}

/// Files of a torrent or videos of a list, with a box in front of each.
fn files(app: &App, ui: &mut Ui, s: &mut State, film: Option<&Found>) {
    let rows: Vec<(String, String)> = match (film, &s.probe) {
        (Some(f), _) => f.entries.iter().map(|e| (e.title.clone(), String::new())).collect(),
        (None, Some(p)) if p.files.len() > 1 => p.files.iter().map(|f| (f.path.clone(), size(f.size))).collect(),
        _ => return,
    };
    if rows.is_empty() || rows.len() != s.wanted.len() {
        return;
    }
    if rows.len() > 7 {
        widgets::input(ui, &mut s.filter, t("filter"));
    }
    let query = s.filter.to_lowercase();
    let shown: Vec<usize> = (0..rows.len()).filter(|&n| rows[n].0.to_lowercase().contains(&query)).collect();
    egui::Frame::new().stroke(ui.visuals().window_stroke).corner_radius(10).inner_margin(4).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // The box at the top is for what the filter leaves.
        let all = !shown.is_empty() && shown.iter().all(|&n| s.wanted[n]);
        let label =
            if film.is_some() { tf("nVideos", &[&shown.len().to_string()]) } else { tf("nFiles", &[&shown.len().to_string()]) };
        if tick(ui, app, all, &label, "", true) {
            shown.iter().for_each(|&n| s.wanted[n] = !all);
        }
        let height = 28.0 * shown.len().min(7) as f32;
        egui::ScrollArea::vertical().id_salt("files").max_height(height).show_rows(ui, 28.0, shown.len(), |ui, range| {
            for &n in &shown[range] {
                if tick(ui, app, s.wanted[n], &rows[n].0, &rows[n].1, false) {
                    s.wanted[n] = !s.wanted[n];
                }
            }
        });
    });
}

fn tick(ui: &mut Ui, app: &App, on: bool, label: &str, right: &str, strong: bool) -> bool {
    let th = &app.th;
    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    b.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    widgets::focus(ui, &app.th, &b, 6.0);
    if b.hovered() {
        ui.painter().rect_filled(r, 6.0, th.hover);
    }
    let square = egui::Rect::from_center_size(egui::pos2(r.left() + 16.0, r.center().y), vec2(16.0, 16.0));
    ui.painter().rect_filled(square, 4.0, if on { th.accent } else { th.track });
    if on {
        crate::art::put(ui, "check", square.center(), 13.0, th.on_accent);
    }
    let used = widgets::paint_line(ui, r.with_max_x(r.right() - 8.0), egui::Align::Max, right, regular(13.0), th.dim);
    let place = egui::Rect::from_min_max(egui::pos2(r.left() + 34.0, r.top()), egui::pos2(r.right() - used - 20.0, r.bottom()));
    widgets::paint_line(ui, place, egui::Align::Min, label, if strong { bold(14.0) } else { regular(14.0) }, th.text);
    b.clicked()
}

fn more(app: &App, ui: &mut Ui, s: &mut State) {
    let th = &app.th;
    let p2p = s.kind().is_p2p();
    if s.kind() == Kind::Torrent {
        let mut rule = s.seed.clone().unwrap_or_else(|| app.settings.torrent.seed.clone());
        if settings::seed_rule(ui, th, "add", t("seedAfter"), &mut rule) {
            s.seed = Some(rule);
        }
        if s.count() == 1 {
            widgets::field(ui, th, t("trackersOwn"), |ui| {
                widgets::lines(ui, &mut s.trackers, 2, "udp://tracker.example.org:1337/announce")
            });
            if s.probe.as_ref().is_some_and(|p| p.private) {
                widgets::hint(ui, th, t("trackersOwnHint"));
            }
        }
    }
    let before = (s.user.clone(), s.password.clone(), s.referer.clone(), s.route);
    widgets::halves(
        ui,
        |ui| {
            widgets::field(ui, th, t("route"), |ui| {
                let mut list = vec![(None, t("defaultValue").to_owned())];
                list.extend(
                    [Route::Direct, Route::Vpn, Route::Proxy, Route::Tor].map(|r| (Some(r), crate::shell::route(r).to_owned())),
                );
                widgets::select(ui, "route", &mut s.route, &list);
            });
            widgets::field(ui, th, t("username"), |ui| widgets::input(ui, &mut s.user, ""));
            widgets::field(ui, th, t("speedLimitItem"), |ui| widgets::input(ui, &mut s.limit, "0"));
        },
        |ui| {
            widgets::field(ui, th, t("copyToLabel"), |ui| {
                let mut list = vec![(String::new(), t("nowhere").to_owned())];
                list.extend(app.settings.destinations.iter().map(|d| (d.id.clone(), d.name.clone())));
                widgets::select(ui, "upload", &mut s.upload, &list);
            });
            widgets::field(ui, th, t("password"), |ui| widgets::password(ui, &mut s.password, ""));
            widgets::field(ui, th, t("connections"), |ui| {
                widgets::input(ui, &mut s.connections, &app.settings.connections.to_string())
            });
        },
    );
    if !p2p {
        widgets::field(ui, th, t("referer"), |ui| widgets::input(ui, &mut s.referer, ""));
        if s.count() == 1 {
            widgets::field(ui, th, t("checksum"), |ui| widgets::input(ui, &mut s.checksum, ""));
        }
    }
    widgets::halves(
        ui,
        |ui| {
            widgets::field(ui, th, t("tags"), |ui| widgets::input(ui, &mut s.tags, t("tagsHint")));
        },
        |ui| {
            widgets::field(ui, th, t("priority"), |ui| {
                let list =
                    [(Priority::Low, "priority_low"), (Priority::Normal, "priority_normal"), (Priority::High, "priority_high")];
                widgets::select(ui, "priority", &mut s.priority, &list.map(|(p, k)| (p, t(k).to_owned())));
            });
        },
    );
    widgets::toggle(ui, th, &mut s.private, t("incognito"), t("incognitoHint"));
    if before != (s.user.clone(), s.password.clone(), s.referer.clone(), s.route) {
        s.later();
    }
}
