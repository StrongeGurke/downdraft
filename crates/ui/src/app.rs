//! State of the window and what happens when something arrives.

use crate::{
    add, art, cloud, dialogs, history, island,
    protocol::{Ask, Line, Loaded, Request, Tool, UpdateState},
    search, settings, stats,
    text::{self, failure, t, tf},
    theme::Theme,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use downdraft_engine::*;
use eframe::egui;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Seconds the graph shows.
pub const HISTORY: usize = 60;

#[derive(Clone, PartialEq)]
pub enum View {
    Status(&'static str),
    Category(String),
    Queue(String),
    Cloud(String),
    Search,
}

pub enum Dialog {
    Add(Box<add::State>),
    Settings(settings::State),
    Setup(settings::State),
    Stats(Box<stats::State>),
    History(Box<history::State>),
    Tags { ids: Vec<Id>, text: String },
    ClearHistory,
    Import { text: String, preview: BackupPreview, password: String },
    Remove { ids: Vec<Id>, files: bool },
    Address { id: Id, text: String },
    Password { id: Id, user: String, password: String },
    Risk { id: Id, risk: Risk },
    Tool { id: String, resume: Id },
    Queue { queue: Box<Queue>, new: bool },
    Countdown { queue: String, action: FinishAction, end: Instant },
    CloudDelete { account: String, id: String, name: String },
    Rename { account: String, id: String, name: String, tags: String },
    Feeds(Box<cloud::Feeds>),
    Trackers { id: Id, text: String, problem: String },
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Info,
    Good,
    Bad,
}

/// Something the user can do about a message.
#[derive(Clone)]
pub enum Remedy {
    Open(Id),
    Install(String, Id),
    Consent(Id),
    Settings(&'static str),
    Password(Id),
    Address(Id),
    Url(String),
    Links(Vec<String>),
    Update,
}

pub struct Notice {
    pub text: String,
    pub tone: Tone,
    pub remedy: Option<Remedy>,
    pub until: Option<Instant>,
    pub life: Duration,
}

/// What is waiting for the user's agreement.
pub enum Then {
    Nothing,
    Resume(Id),
    Probe,
    Submit(bool),
    Search,
}

/// Something to do with the app as soon as it is free.
pub type Later = Box<dyn FnOnce(&mut App)>;
type Reply = Box<dyn FnOnce(&mut App, Result<Value, Failure>)>;

/// What has arrived and waits for the next frame. A window that is covered draws
/// none for hours, so newer progress replaces what nobody has seen.
#[derive(Clone, Default)]
pub struct Inbox(Arc<Mutex<VecDeque<Line>>>);

impl Inbox {
    pub fn push(&self, line: Line) {
        let mut lines = self.0.lock().unwrap();
        let kind = |l: &Line| match l {
            Line::Engine(e) => match **e {
                Event::Progress(_) => 1,
                Event::Seeds(_) => 2,
                _ => 0,
            },
            _ => 0,
        };
        if kind(&line) > 0 {
            // Only as far back as nothing else has happened.
            let old = lines.iter().rposition(|l| kind(l) == 0).map_or(0, |n| n + 1);
            if let Some(same) = lines.range_mut(old..).find(|l| kind(l) == kind(&line)) {
                *same = line;
                return;
            }
        }
        lines.push_back(line);
    }

    fn pop(&self) -> Option<Line> {
        self.0.lock().unwrap().pop_front()
    }
}

pub struct Link {
    pub send: Box<dyn FnMut(&Request)>,
    pub lines: Inbox,
    waiting: HashMap<u64, Reply>,
    next: u64,
}

impl Link {
    pub fn new(send: Box<dyn FnMut(&Request)>, lines: Inbox) -> Self {
        Self { send, lines, waiting: HashMap::new(), next: 0 }
    }
}

/// Values that only exist while something is running.
#[derive(Clone, Default)]
pub struct Live {
    pub speed: u64,
    pub up: u64,
    pub connections: u32,
    pub percent: Option<u8>,
    pub history: Vec<f32>,
}

/// As shown: they change once per second and rest in between.
#[derive(Clone, Default)]
pub struct Now {
    pub speed: u64,
    pub disk: u64,
    pub up: u64,
    pub peak: u64,
    pub left: Option<f64>,
    pub history: Vec<f32>,
    pub disk_history: Vec<f32>,
}

pub struct App {
    pub link: Link,
    pub ctx: egui::Context,
    pub ready: bool,
    pub th: Theme,
    pub items: BTreeMap<Id, Item>,
    pub live: HashMap<Id, Live>,
    pub seeds: HashMap<Id, SeedProgress>,
    pub queues: Vec<Queue>,
    pub settings: Settings,
    pub secrets: Vec<String>,
    pub version: String,
    pub has_scanner: bool,
    pub tools: Vec<Tool>,
    pub update: UpdateState,
    /// Focus mode is on.
    pub focused: bool,
    /// When the running boost ends.
    pub boost: Option<std::time::Instant>,
    /// Received bytes of programs that are being installed.
    pub installing: BTreeMap<String, u64>,
    pub view: View,
    pub query: String,
    pub selection: Vec<Id>,
    pub anchor: usize,
    pub details: bool,
    pub dialog: Option<Dialog>,
    pub motion: dialogs::Motion,
    pub asking: Option<(Then, bool)>,
    pub notices: Vec<Notice>,
    pub island: island::State,
    pub now: Now,
    written: u64,
    sampled: Instant,
    pub sign_in_page: String,
    pub art: art::Fetched,
    pub search: search::State,
    pub cloud: cloud::State,
    /// Results of tests in the settings, by what was tested.
    pub results: HashMap<String, Option<Result<String, String>>>,
    pub focus_search: bool,
    /// Keeps the rows that fit a view, so they are not sorted for every frame.
    shown: (u64, Vec<Id>),
    pub changes: u64,
    /// Runs after the frame, when everything is back in its place.
    pub later: Vec<Later>,
    pub demo: bool,
    /// The fonts that are loaded are the serif ones.
    serif: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, link: Link) -> Self {
        let th = Theme::new(true, "leaf");
        crate::theme::fonts(ctx, false);
        th.apply(ctx);
        egui_extras::install_image_loaders(ctx);
        let mut app = Self {
            link,
            ctx: ctx.clone(),
            ready: false,
            th,
            items: BTreeMap::new(),
            live: HashMap::new(),
            seeds: HashMap::new(),
            queues: Vec::new(),
            settings: Settings::default(),
            secrets: Vec::new(),
            version: String::new(),
            has_scanner: true,
            tools: Vec::new(),
            update: UpdateState::default(),
            focused: false,
            boost: None,
            installing: BTreeMap::new(),
            view: View::Status("all"),
            query: String::new(),
            selection: Vec::new(),
            anchor: 0,
            details: false,
            dialog: None,
            motion: dialogs::Motion::default(),
            asking: None,
            notices: Vec::new(),
            island: island::State::default(),
            now: Now { history: vec![0.0; HISTORY], disk_history: vec![0.0; HISTORY], ..Now::default() },
            written: 0,
            sampled: Instant::now(),
            sign_in_page: String::new(),
            art: art::Fetched::default(),
            search: search::State::default(),
            cloud: cloud::State::default(),
            results: HashMap::new(),
            focus_search: false,
            shown: (u64::MAX, Vec::new()),
            changes: 0,
            later: Vec::new(),
            demo: false,
            serif: false,
        };
        app.reload();
        app
    }

    // ---- talking to the engine ----------------------------------------------

    /// Asks for something and hands over the answer, good or bad.
    pub fn ask_or<T: DeserializeOwned + 'static>(&mut self, ask: Ask, then: impl FnOnce(&mut App, Result<T, Failure>) + 'static) {
        self.link.next += 1;
        let id = self.link.next;
        let reply = move |app: &mut App, r: Result<Value, Failure>| {
            let r = r.and_then(|v| {
                serde_json::from_value(v)
                    .map_err(|e| Failure { code: "invalid".into(), message: format!("unexpected answer: {e}") })
            });
            then(app, r);
        };
        self.link.waiting.insert(id, Box::new(reply));
        (self.link.send)(&Request { id, ask });
    }

    /// The same, but problems become a message.
    pub fn ask<T: DeserializeOwned + 'static>(&mut self, ask: Ask, then: impl FnOnce(&mut App, T) + 'static) {
        self.ask_or(ask, |app, r| match r {
            Ok(v) => then(app, v),
            Err(e) => app.problem(&e),
        });
    }

    pub fn run(&mut self, ask: Ask) {
        self.ask(ask, |_, _: Value| {});
    }

    /// Changes the settings here at once and tells the engine.
    pub fn change(&mut self, edit: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        edit(&mut self.settings);
        self.look();
        self.changes += 1;
        self.ask_or(Ask::SetSettings { settings: Box::new(self.settings.clone()) }, |app, r: Result<Value, Failure>| {
            if let Err(e) = r {
                app.problem(&e);
                app.settings = before;
                app.look();
            }
        });
    }

    pub fn set_secret(&mut self, key: String, value: String, then: impl FnOnce(&mut App) + 'static) {
        self.ask(Ask::SetSecret { key, value }, |app, names| {
            app.secrets = names;
            then(app);
        });
    }

    pub fn has_secret(&self, key: &str) -> bool {
        self.secrets.iter().any(|s| s == key)
    }

    fn look(&mut self) {
        text::set_language(&self.settings.language);
        let dark = match self.settings.theme.as_str() {
            "light" => false,
            "system" => self.ctx.system_theme() != Some(egui::Theme::Light),
            _ => true,
        };
        self.th = Theme::new(dark, &self.settings.accent);
        self.th.apply(&self.ctx);
        if self.serif != self.settings.serif_text {
            self.serif = self.settings.serif_text;
            crate::theme::fonts(&self.ctx, self.serif);
        }
    }

    pub fn reload(&mut self) {
        self.ask(Ask::Load, |app, l: Loaded| {
            app.items = l.items.into_iter().map(|i| (i.id, i)).collect();
            (app.queues, app.settings, app.secrets, app.version) = (l.queues, l.settings, l.secrets, l.version);
            (app.has_scanner, app.tools, app.update) = (l.has_scanner, l.tools, l.update);
            app.focused = l.focused;
            app.boost = (l.boost > 0).then(|| std::time::Instant::now() + std::time::Duration::from_secs(l.boost));
            app.look();
            app.changes += 1;
            if !app.ready {
                app.ready = true;
                if !app.settings.welcomed {
                    app.open(Dialog::Setup(settings::State::default()));
                }
            }
        });
    }

    /// Everything that has arrived since the last frame.
    pub fn receive(&mut self) {
        while let Some(line) = self.link.lines.pop() {
            match line {
                Line::Answer(id, r) => {
                    if let Some(reply) = self.link.waiting.remove(&id) {
                        reply(self, r);
                    }
                }
                Line::Engine(e) => self.event(*e),
                Line::Resync => self.reload(),
                Line::Offer(list) => match &mut self.dialog {
                    Some(Dialog::Add(open)) => open.extend(list),
                    _ => self.open(Dialog::Add(Box::new(add::State::new(self, list)))),
                },
                Line::Clipboard(urls) if self.dialog.is_none() => {
                    let text = match urls.as_slice() {
                        [one] => tf("tClipboard", &[text::last(one)]),
                        many => tf("tClipboardMany", &[&many.len().to_string()]),
                    };
                    self.notify(text, Tone::Info, Some(Remedy::Links(urls)));
                }
                Line::Clipboard(_) => {}
                Line::Added(text) => self.notify(text, Tone::Good, None),
                Line::Update(u) => {
                    if u.ready && !self.update.ready {
                        let text = tf("updateReady", &[u.version.as_deref().unwrap_or("")]);
                        self.notify(text, Tone::Info, Some(Remedy::Update));
                    }
                    self.update = u;
                }
                Line::Show => {
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                Line::Close => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::Focus(on) => self.focused = on,
            Event::Item(i) => {
                if i.status != Status::Active {
                    self.live.remove(&i.id);
                }
                self.changes += 1;
                self.items.insert(i.id, *i);
            }
            Event::Removed(id) => {
                self.items.remove(&id);
                self.live.remove(&id);
                self.selection.retain(|x| *x != id);
                self.changes += 1;
            }
            Event::Progress(list) => {
                for p in list {
                    let Some(i) = self.items.get_mut(&p.id).filter(|i| i.status == Status::Active) else { continue };
                    // Checked data jumps ahead without having been written.
                    if p.stage == Stage::Transfer {
                        self.written += p.downloaded.saturating_sub(i.downloaded).min(p.speed);
                    }
                    (i.downloaded, i.total, i.segments, i.stage, i.uploaded) =
                        (p.downloaded, p.total, p.segments, p.stage, p.uploaded);
                    if p.files.len() == i.files.len() {
                        i.files.iter_mut().zip(p.files).for_each(|(f, done)| f.done = done);
                    }
                    let l = self.live.entry(p.id).or_default();
                    (l.speed, l.up, l.connections, l.percent) = (p.speed, p.upload_speed, p.connections, p.percent);
                }
            }
            Event::Seeds(list) => {
                for s in &list {
                    if let Some(i) = self.items.get_mut(&s.id) {
                        i.uploaded = s.uploaded;
                    }
                }
                self.seeds = list.into_iter().map(|s| (s.id, s)).collect();
            }
            Event::SignInPage(url) => {
                self.sign_in_page.clone_from(&url);
                self.notify(t("tSignIn").into(), Tone::Info, Some(Remedy::Url(url)));
            }
            Event::Queues(q) => {
                self.queues = q;
                if matches!(&self.view, View::Queue(id) if !self.queues.iter().any(|q| q.id == *id)) {
                    self.view = View::Status("all");
                }
                self.changes += 1;
            }
            Event::Settings(s) => {
                // Answers to older changes must not undo newer ones.
                let editing = std::mem::replace(&mut self.settings, *s);
                if serde_json::to_string(&editing).ok() != serde_json::to_string(&self.settings).ok() {
                    self.look();
                    self.changes += 1;
                }
            }
            Event::Finished { id, ok } => {
                let Some(i) = self.items.get(&id) else { return };
                let name = i.file_name.clone();
                if ok {
                    let here = !i.moved && i.kind != Kind::Remote;
                    self.notify(tf("tDone", &[&name]), Tone::Good, here.then_some(Remedy::Open(id)));
                } else {
                    let remedy = self.remedy(id);
                    self.notify(tf("tFailed", &[&name]), Tone::Bad, remedy);
                }
            }
            Event::Component { id, received, done, .. } => {
                if done {
                    self.installing.remove(&id);
                } else {
                    self.installing.insert(id, received);
                }
            }
            Event::QueueDone { queue, action } => {
                self.open(Dialog::Countdown { queue, action, end: Instant::now() + Duration::from_secs(30) });
            }
        }
    }

    /// Once per second, but only while there is something to show.
    pub fn sample(&mut self) {
        let busy = self.now.history.iter().any(|&v| v > 0.0) || !self.live.is_empty() || !self.seeds.is_empty();
        if self.sampled.elapsed() < Duration::from_secs(1) {
            if busy {
                self.ctx.request_repaint_after(Duration::from_secs(1) - self.sampled.elapsed());
            }
            return;
        }
        self.sampled = Instant::now();
        let active: Vec<Id> = self.active().map(|i| i.id).collect();
        let speed: u64 = active.iter().filter_map(|id| self.live.get(id)).map(|l| l.speed).sum();
        let up = active.iter().filter_map(|id| self.live.get(id)).map(|l| l.up).sum::<u64>()
            + self.seeds.values().map(|s| s.speed).sum::<u64>();
        let left: Option<u64> = self.active().map(|i| i.total.map(|t| t.saturating_sub(i.downloaded))).sum();
        let n = &mut self.now;
        if active.is_empty() {
            n.peak = 0;
        }
        (n.speed, n.up, n.disk) = (speed, up, std::mem::take(&mut self.written));
        n.peak = n.peak.max(speed);
        n.left = left.filter(|_| speed > 0 && !active.is_empty()).map(|l| l as f64 / speed as f64);
        push(&mut n.history, speed as f32);
        push(&mut n.disk_history, n.disk as f32);
        for id in active {
            if let Some(l) = self.live.get_mut(&id) {
                push(&mut l.history, l.speed as f32);
            }
        }
        if busy {
            self.ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    // ---- what is there --------------------------------------------------------

    pub fn active(&self) -> impl Iterator<Item = &Item> {
        self.items.values().filter(|i| i.status == Status::Active)
    }

    pub fn ids(&self, of: &[Status]) -> Vec<Id> {
        self.items.values().filter(|i| of.contains(&i.status)).map(|i| i.id).collect()
    }

    pub fn fits(&self, i: &Item, v: &View) -> bool {
        match v {
            View::Cloud(_) | View::Search => false,
            View::Category(id) => i.category == *id,
            View::Queue(id) => i.queue == *id && i.status != Status::Completed,
            View::Status(s) => match *s {
                "all" => true,
                "unfinished" => i.status != Status::Completed,
                "active" => i.status == Status::Active,
                "completed" => i.status == Status::Completed,
                _ => i.status == Status::Failed,
            },
        }
    }

    /// Rows of the current view, running ones first, then the newest.
    pub fn visible(&mut self) -> Vec<Id> {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (self.changes, &self.query, format!("{:?}", self.view_name())).hash(&mut h);
        let key = h.finish();
        if self.shown.0 != key {
            let query = self.query.to_lowercase();
            let words: Vec<&str> = query.split_whitespace().collect();
            let mut list: Vec<&Item> = self
                .items
                .values()
                .filter(|i| self.fits(i, &self.view))
                .filter(|i| {
                    words.is_empty()
                        || words.iter().all(|w| {
                            i.file_name.to_lowercase().contains(w)
                                || i.url.to_lowercase().contains(w)
                                || i.tags.iter().any(|t| t.to_lowercase().contains(w))
                        })
                })
                .collect();
            list.sort_by_key(|i| (i.status != Status::Active, std::cmp::Reverse((i.added_at, i.id))));
            self.shown = (key, list.iter().map(|i| i.id).collect());
        }
        self.shown.1.clone()
    }

    fn view_name(&self) -> (u8, &str) {
        match &self.view {
            View::Status(s) => (0, s),
            View::Category(s) => (1, s),
            View::Queue(s) => (2, s),
            View::Cloud(s) => (3, s),
            View::Search => (4, ""),
        }
    }

    pub fn provider(&self, account: &str) -> Option<&'static Provider> {
        let a = self.settings.accounts.iter().find(|a| a.id == account)?;
        PROVIDERS.iter().find(|p| p.id == a.provider)
    }

    pub fn account_name(&self, account: &str) -> String {
        let a = self.settings.accounts.iter().find(|a| a.id == account);
        a.filter(|a| !a.name.is_empty())
            .map(|a| a.name.clone())
            .or(self.provider(account).map(|p| p.name.into()))
            .unwrap_or_default()
    }

    pub fn queue_name(&self, id: &str) -> String {
        if id == MAIN_QUEUE {
            return t("mainQueue").into();
        }
        self.queues.iter().find(|q| q.id == id).map_or(String::new(), |q| q.name.clone())
    }

    pub fn type_name(&self, id: &str) -> String {
        match self.settings.category(id).filter(|c| !c.name.is_empty()) {
            Some(c) => c.name.clone(),
            None if text::has(id) => t(id).into(),
            None => id.into(),
        }
    }

    pub fn installed(&self, tool: &str) -> bool {
        self.tools.iter().any(|x| x.id == tool && x.installed)
    }

    pub fn consented(&self) -> bool {
        self.settings.consented()
    }

    // ---- doing something --------------------------------------------------------

    pub fn open(&mut self, d: Dialog) {
        self.island.open = false;
        self.motion.start();
        self.dialog = Some(d);
    }

    pub fn close(&mut self) {
        self.motion.leave();
    }

    pub fn open_add(&mut self, urls: Vec<String>) {
        let list = urls.into_iter().map(|url| NewDownload { url, ..NewDownload::default() }).collect();
        let state = add::State::new(self, list);
        self.open(Dialog::Add(Box::new(state)));
    }

    pub fn open_settings(&mut self, page: &str) {
        self.open(Dialog::Settings(settings::State::at(page)));
    }

    pub fn notify(&mut self, text: String, tone: Tone, remedy: Option<Remedy>) {
        let life = Duration::from_millis(if remedy.is_some() { 7000 } else { 3400 });
        self.notices.push(Notice { text, tone, remedy, until: None, life });
        if self.notices.len() > 5 {
            self.notices.remove(1);
        }
        self.ctx.request_repaint();
    }

    pub fn problem(&mut self, e: &Failure) {
        self.notify(failure(&e.code, &e.message), Tone::Bad, None);
    }

    /// What can be done about a failed download, if anything.
    pub fn remedy(&self, id: Id) -> Option<Remedy> {
        let i = self.items.get(&id)?;
        let e = i.error.as_ref()?;
        match e.code.as_str() {
            "missing" => {
                let tool = self.tools.iter().find(|x| e.message.ends_with(&format!(" {}", x.id)))?;
                Some(Remedy::Install(tool.id.clone(), id))
            }
            "consent" => Some(Remedy::Consent(id)),
            "unprotected" => Some(Remedy::Settings("network")),
            "auth" => Some(Remedy::Password(id)),
            "invalid" if e.message.contains("password") => Some(Remedy::Password(id)),
            "expired" if i.kind != Kind::Remote => Some(Remedy::Address(id)),
            _ => None,
        }
    }

    pub fn remedy_label(r: &Remedy) -> &'static str {
        match r {
            Remedy::Open(_) => t("open"),
            Remedy::Install(..) => t("install"),
            Remedy::Consent(_) => t("review"),
            Remedy::Settings(_) => t("settings"),
            Remedy::Password(_) => t("password"),
            Remedy::Address(_) => t("changeUrl"),
            Remedy::Url(_) => t("openPage"),
            Remedy::Links(_) => t("start"),
            Remedy::Update => t("updateRestart"),
        }
    }

    pub fn fix(&mut self, r: Remedy) {
        match r {
            Remedy::Open(id) => self.open_file(id),
            Remedy::Install(id, resume) => self.open(Dialog::Tool { id, resume }),
            Remedy::Consent(id) => self.with_consent(Then::Resume(id)),
            Remedy::Settings(page) => self.open_settings(page),
            Remedy::Password(id) => self.open(Dialog::Password { id, user: String::new(), password: String::new() }),
            Remedy::Address(id) => {
                let text = self.items.get(&id).map_or(String::new(), |i| i.url.clone());
                self.open(Dialog::Address { id, text });
            }
            Remedy::Url(url) => self.run(Ask::OpenUrl { url }),
            Remedy::Links(urls) => self.open_add(urls),
            Remedy::Update => self.run(Ask::InstallUpdate),
        }
    }

    /// Goes on once the terms for torrents and Usenet have been accepted.
    pub fn with_consent(&mut self, then: Then) {
        if self.consented() {
            self.agreed(then);
        } else {
            self.asking = Some((then, false));
        }
    }

    pub fn agreed(&mut self, then: Then) {
        match then {
            Then::Nothing => {}
            Then::Resume(id) => self.run(Ask::Resume { ids: vec![id] }),
            Then::Probe => {
                if let Some(Dialog::Add(s)) = &mut self.dialog {
                    s.look_again();
                }
            }
            Then::Submit(start) => add::submit(self, start),
            Then::Search => search::start(self),
        }
    }

    pub fn open_file(&mut self, id: Id) {
        self.ask(Ask::OpenFile { id, confirmed: false }, move |app, risk: Option<Risk>| {
            if let Some(risk) = risk {
                app.open(Dialog::Risk { id, risk });
            }
        });
    }

    pub fn toggle(&mut self, ids: &[Id]) {
        let running = |i: &&Item| matches!(i.status, Status::Active | Status::Queued);
        let on: Vec<Id> = ids.iter().filter_map(|id| self.items.get(id)).filter(running).map(|i| i.id).collect();
        if on.is_empty() {
            self.run(Ask::Resume { ids: ids.to_vec() });
        } else {
            self.run(Ask::Pause { ids: on });
        }
    }

    pub fn copy(&mut self, text: String) {
        self.ctx.copy_text(text);
        self.notify(t("copied").into(), Tone::Good, None);
    }

    /// Remembers the result of a test under a name.
    pub fn test(&mut self, name: String, ask: Ask, good: impl FnOnce(&App, Value) -> String + 'static) {
        self.results.insert(name.clone(), None);
        self.ask_or(ask, move |app, r: Result<Value, Failure>| {
            let r = match r {
                Ok(v) => Ok(good(app, v)),
                Err(e) => Err(failure(&e.code, &e.message)),
            };
            app.results.insert(name, Some(r));
        });
    }

    /// Asks for logos of rows on the screen that are not known yet.
    pub fn want_logo(&mut self, id: Id) {
        let Some(item) = self.items.get(&id) else { return };
        if !self.art.wanted(item) {
            return;
        }
        let site = item.info.site.clone();
        self.ask_or(Ask::Logo { id }, move |app, r: Result<Option<String>, Failure>| {
            let png = r.ok().flatten().and_then(|b| STANDARD.decode(b).ok());
            let ctx = app.ctx.clone();
            app.art.arrived(&ctx, site, png.as_deref());
        });
    }

    /// Torrent and NZB files dropped into the window or chosen by the user.
    pub fn read_files(paths: &[std::path::PathBuf]) -> Vec<NewDownload> {
        let read = |p: &std::path::PathBuf| {
            let small = p.metadata().ok()?.len() < 64 << 20;
            let source = small.then(|| std::fs::read(p).ok()).flatten()?;
            Some(NewDownload {
                source: Some(STANDARD.encode(source)),
                file_name: p.file_name().map(|n| n.to_string_lossy().into_owned()),
                ..NewDownload::default()
            })
        };
        paths.iter().filter_map(read).collect()
    }
}

pub fn push(list: &mut Vec<f32>, value: f32) {
    if list.len() < HISTORY {
        list.resize(HISTORY, 0.0);
    }
    list.remove(0);
    list.push(value);
}

impl App {
    /// Progress of everything that is running, in parts of a thousand.
    pub fn progress(&self) -> Option<u64> {
        let known = self.active().filter_map(|i| Some((i.downloaded, i.total?)));
        let (done, total) = known.fold((0, 0), |a, k| (a.0 + k.0, a.1 + k.1));
        (done * 1000).checked_div(total)
    }

    pub fn background(&self) -> [f32; 4] {
        self.th.bg.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_covered_window_does_not_collect_progress() {
        let inbox = Inbox::default();
        let progress = || Line::Engine(Box::new(Event::Progress(Vec::new())));
        let seeds = || Line::Engine(Box::new(Event::Seeds(Vec::new())));
        for _ in 0..1000 {
            inbox.push(progress());
            inbox.push(seeds());
        }
        assert_eq!(inbox.0.lock().unwrap().len(), 2);
        // The order of everything else stays as it is.
        inbox.push(Line::Added(String::new()));
        inbox.push(progress());
        assert_eq!(inbox.0.lock().unwrap().len(), 4);
        assert!(matches!(inbox.0.lock().unwrap()[2], Line::Added(_)));
    }
}
