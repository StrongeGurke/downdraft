use crate::{
    archive, bundle,
    duplicates::{self, Duplicate, Wanted},
    file, geo,
    history::{self, History, Record, Summary},
    hls,
    hosts::{HostProfile, Hosts as Learned, Observation},
    http::{self, Meta, Spec},
    job::{self, Ctx, Live, Outcome},
    limiter::{fair_shares, Limiter},
    logos,
    model::*,
    net::{tor::Tor, RouteConfig, Router},
    power,
    providers::{self, Remote},
    schedule,
    secret::Vault,
    store::{State, Store},
    stream::{self, Upstream},
    torrent::{self, seed},
    trackers, usenet, video, Error, Remains, Result,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex, MutexGuard, Weak,
    },
    time::{Duration, Instant},
};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

const TICK: Duration = Duration::from_millis(250);
/// Pace while nothing is being downloaded.
const IDLE_TICK: Duration = Duration::from_secs(2);
/// Torrent and NZB files are far smaller than this.
const MAX_SOURCE: usize = 64 << 20;
/// Longer lists do not get progress per file.
const MAX_FILE_PROGRESS: usize = 300;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NewDownload {
    pub url: String,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
    pub file_name: Option<String>,
    pub dir: Option<PathBuf>,
    pub queue: Option<String>,
    pub connections: Option<u32>,
    pub speed_limit: u64,
    pub checksum: Option<String>,
    /// Contents of a torrent or NZB file in Base64, instead of an address.
    pub source: Option<String>,
    /// Indexes of the wanted files of a torrent or NZB.
    pub select: Option<Vec<usize>>,
    pub route: Option<Route>,
    /// Account at a cloud provider that shall take care of it.
    pub account: Option<String>,
    pub keep: bool,
    pub airlock: bool,
    pub upload: Option<String>,
    pub incognito: bool,
    /// Load the video of this page.
    pub video: Option<VideoOptions>,
    pub seed: Option<SeedRule>,
    /// Page this was found on, for its logo.
    pub site: String,
    pub tags: Vec<String>,
    pub priority: Priority,
    pub cached_only: Option<bool>,
    /// Record a live stream.
    pub record: bool,
    #[serde(flatten)]
    pub secrets: Secrets,
}

impl NewDownload {
    /// Whether the address or the attached file is something we could load.
    pub fn is_supported(&self) -> bool {
        self.source.as_ref().is_some_and(|s| !s.is_empty())
            || self.url.trim().get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
            || http::parse_url(&self.url).is_ok()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Probe {
    pub file_name: String,
    pub total: Option<u64>,
    pub resumable: bool,
    pub kind: Kind,
    pub category: String,
    pub dir: PathBuf,
    /// A stream that is still running and can be recorded.
    pub live: bool,
    /// Signs that this has been loaded before.
    pub duplicate: Option<Duplicate>,
    /// Contents of a torrent or NZB, and the file itself for adding it.
    pub files: Vec<FileEntry>,
    pub source: Option<String>,
    /// A web page. There could be a video on it.
    pub page: bool,
    pub video: Option<video::Found>,
    pub trackers: u32,
    pub private: bool,
}

type Source = (SourceKind, Vec<u8>);
/// When the list was requested and what is on it.
type Hosts = (Instant, Arc<Vec<String>>);

struct Running {
    live: Arc<Live>,
    cancel: CancellationToken,
    /// Status to fall back to when the job is cancelled.
    on_cancel: Status,
    /// Time, bytes received and bytes sent at the last measurement.
    last: (Instant, u64, u64),
    /// Received at the last full second.
    second: (Instant, u64),
    speed: f64,
    upload_speed: f64,
}

struct Seed {
    live: Arc<seed::Live>,
    cancel: CancellationToken,
}

pub(crate) struct Inner {
    items: Vec<Item>,
    queues: Vec<Queue>,
    pub settings: Settings,
    running: HashMap<Id, Running>,
    in_window: HashMap<String, bool>,
    pub client: reqwest::Client,
    pub vault: Vault,
    pub dirty: bool,
}

impl Inner {
    fn item(&mut self, id: Id) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Names of running downloads whose partial file may not exist yet.
    fn taken(&self, except: Id) -> Vec<PathBuf> {
        // After a detection the partial file is gone, but its entry can still be
        // removed or retried, so the name stays its own.
        let holds = |x: &Item| x.status == Status::Active || x.scan == Some(ScanState::Threat) && x.completed_at.is_none();
        self.items.iter().filter(|x| x.id != except && !x.auto_name && holds(x)).map(Item::path).collect()
    }

    /// Drops finished downloads from the list, never their files.
    fn forget(&mut self, which: impl Fn(&Item) -> bool) -> Vec<Id> {
        let gone: Vec<Id> = self.items.iter().filter(|x| x.status == Status::Completed && which(x)).map(|x| x.id).collect();
        self.items.retain(|x| !gone.contains(&x.id));
        self.dirty |= !gone.is_empty();
        gone
    }
}

pub struct Engine {
    history: History,
    learned: Learned,
    /// Limits that several downloads share, per queue and per site.
    shared_limits: Mutex<HashMap<String, Arc<Limiter>>>,
    /// The focus mode has turned itself on.
    focus_auto: AtomicBool,
    /// Until when limits and focus mode are set aside.
    boost: Mutex<Option<Instant>>,
    me: Weak<Engine>,
    /// Lets callers outside the runtime start downloads.
    runtime: tokio::runtime::Handle,
    inner: Mutex<Inner>,
    events: broadcast::Sender<Event>,
    limiter: Arc<Limiter>,
    store: Store,
    pub(crate) net: Arc<Router>,
    /// Folder for everything besides the state file.
    pub(crate) data: PathBuf,
    /// Supported file hosts per account and when they were asked for.
    pub(crate) hosts: Mutex<HashMap<String, Hosts>>,
    seeds: Mutex<HashMap<Id, Seed>>,
    /// Links of the last search. They can contain keys and stay in here.
    pub(crate) found: Mutex<Vec<(u64, String)>>,
    pub(crate) streams: tokio::sync::OnceCell<Arc<crate::stream::Streams>>,
    /// Stands in for all providers in tests.
    #[cfg(test)]
    pub(crate) provider_base: Mutex<Option<String>>,
    saving: tokio::sync::Mutex<()>,
    /// Signalled whenever a job has ended and its files are closed.
    idle: tokio::sync::Notify,
    /// Signalled when there is something to do after a quiet time.
    wake: tokio::sync::Notify,
}

impl Engine {
    /// Loads the saved state and starts working. Must be called inside a
    /// Tokio runtime.
    pub fn start(state_file: PathBuf, default_dir: PathBuf) -> Result<Arc<Self>> {
        let data = state_file.parent().map(PathBuf::from).unwrap_or_default();
        let store = Store::new(state_file);
        let State { mut settings, mut queues, mut items, vault } = store.load();
        if settings.download_dir.as_os_str().is_empty() {
            settings.download_dir = default_dir;
        }
        if !queues.iter().any(|q| q.id == MAIN_QUEUE) {
            queues.insert(0, Queue::default());
        }
        items.iter_mut().for_each(|i| i.stage = Stage::Transfer);
        for i in items.iter_mut().filter(|i| i.status == Status::Active) {
            i.status = Status::Queued;
            recover(i, &settings);
        }
        // A broken proxy setting must not keep the app from starting.
        let client = http::build_client(&settings, None)?;
        let net = Router::new(RouteConfig::from(&settings), Tor::new(data.join("components").join("tor")));
        let engine = Arc::new_cyclic(|me| Self {
            history: History::load(data.join("history.json")),
            learned: Learned::load(data.join("hosts.json")),
            shared_limits: Mutex::default(),
            focus_auto: AtomicBool::new(false),
            boost: Mutex::default(),
            me: me.clone(),
            runtime: tokio::runtime::Handle::current(),
            limiter: Arc::new(Limiter::new(settings.effective_limit())),
            inner: Mutex::new(Inner {
                items,
                queues,
                settings,
                running: HashMap::new(),
                in_window: HashMap::new(),
                client,
                vault,
                dirty: true,
            }),
            events: broadcast::channel(4096).0,
            store,
            net,
            data,
            hosts: Mutex::default(),
            seeds: Mutex::default(),
            found: Mutex::default(),
            streams: tokio::sync::OnceCell::new(),
            #[cfg(test)]
            provider_base: Mutex::default(),
            saving: tokio::sync::Mutex::new(()),
            idle: tokio::sync::Notify::new(),
            wake: tokio::sync::Notify::new(),
        });
        engine.check_schedules();
        engine.check_focus();
        engine.apply_limits(&engine.lock());
        engine.pump();
        engine.forget_sources();
        engine.pump_seeds();
        tokio::spawn(Self::tick_loop(Arc::downgrade(&engine)));
        Ok(engine)
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    fn emit_item(&self, i: &Item) {
        self.emit(Event::Item(Box::new(i.clone())));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn items(&self) -> Vec<Item> {
        self.lock().items.clone()
    }

    pub fn item(&self, id: Id) -> Result<Item> {
        self.lock().item(id).cloned().ok_or(Error::NotFound)
    }

    pub fn queues(&self) -> Vec<Queue> {
        self.lock().queues.clone()
    }

    pub fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    // ---- adding -----------------------------------------------------------

    /// Finds out what is behind an address or in a torrent or NZB file without
    /// downloading it.
    pub async fn probe(&self, new: &NewDownload) -> Result<Probe> {
        let settings = self.settings();
        let (item, source) = make_item(new.clone(), 0, &settings)?;
        if let Some((_, bytes)) = source {
            return Ok(self.probe_files(&item, Some(bytes)));
        }
        let route = settings.route_for(&item);
        if item.url.starts_with("magnet:") {
            if item.kind == Kind::Remote {
                // Nobody but the provider needs to look for it.
                return Ok(self.probe_files(&item, None));
            }
            let find = torrent::resolve_magnet(self.net.clone(), route, &settings.torrent, &item.url);
            let found = tokio::time::timeout(Duration::from_secs(90), find).await;
            let bytes = found.map_err(|_| Error::Network("nobody who has this torrent could be reached".into()))??;
            let new = NewDownload { source: Some(STANDARD.encode(&bytes)), url: String::new(), ..new.clone() };
            return Ok(self.probe_files(&make_item(new, 0, &settings)?.0, Some(bytes)));
        }
        let (tools, duplicate) = (self.components_dir(), self.find_duplicate(&item, None));
        let watch = |found: video::Found| {
            let options = new.video.as_ref().unwrap_or(&settings.video);
            let category = if options.quality == "audio" { "audio" } else { "video" };
            Probe {
                file_name: found.title.clone(),
                total: found.size,
                resumable: true,
                kind: Kind::Video,
                dir: settings.dir_for(category),
                category: category.into(),
                duplicate: duplicate.clone(),
                page: true,
                video: Some(found),
                ..Probe::default()
            }
        };
        let look = || async { video::probe(&tools, &self.net, route, &settings, &http::parse_url(&item.url)?).await };
        if item.kind == Kind::Video {
            return look().await.map(watch);
        }
        let client = self.client_for(route, "probe").await?;
        let spec = Spec::new(&item, &settings)?;
        let answer = http::open_start(&client, &spec).await;
        // Many video pages turn away everything that is no browser.
        if matches!(answer, Err(Error::Status(_))) && video::installed(&tools) {
            if let Ok(found) = look().await {
                return Ok(watch(found));
            }
        }
        let mut resp = answer?;
        let meta = Meta::read(&resp, &spec.url);
        if meta.page && video::installed(&tools) {
            if let Ok(found) = look().await {
                return Ok(watch(found));
            }
        }
        let page = meta.page;
        let name = if meta.hls { hls::output_name(&meta.name) } else { meta.name };
        // A link to a torrent or NZB stands for its contents.
        let lower = name.to_ascii_lowercase();
        if (lower.ends_with(".torrent") || lower.ends_with(".nzb")) && settings.consented() {
            let mut bytes = Vec::new();
            while let Some(chunk) = resp.chunk().await? {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > MAX_SOURCE {
                    return Err(Error::Invalid("this is not a valid torrent or NZB file"));
                }
            }
            let new = NewDownload { source: Some(STANDARD.encode(&bytes)), url: String::new(), ..new.clone() };
            if let Ok((item, _)) = make_item(new, 0, &settings) {
                return Ok(self.probe_files(&item, Some(bytes)));
            }
        }
        drop(resp);
        let live = meta.hls && hls::is_live(&client, &spec).await;
        let category = settings.category_of(&name).to_owned();
        let dir = if item.auto_dir { settings.dir_for(&category) } else { item.dir.clone() };
        let target = meta.total.filter(|_| !meta.hls).map(|size| (dir.join(&name), size));
        Ok(Probe {
            total: meta.total.filter(|_| !meta.hls),
            resumable: meta.resumable || meta.hls,
            kind: if meta.hls { Kind::Hls } else { Kind::Http },
            duplicate: self.find_duplicate(&item, target),
            dir,
            category,
            file_name: name,
            page,
            live,
            ..Probe::default()
        })
    }

    fn probe_files(&self, item: &Item, source: Option<Vec<u8>>) -> Probe {
        let settings = self.settings();
        let category = bundle_category(&settings, &item.files, &item.file_name);
        Probe {
            file_name: item.file_name.clone(),
            total: Some(item.files.iter().map(|f| f.size).sum()).filter(|&t| t > 0),
            resumable: true,
            kind: item.kind,
            dir: settings.dir_for(&category),
            category,
            duplicate: self.find_duplicate(item, None),
            files: item.files.clone(),
            source: source.map(|s| STANDARD.encode(s)),
            page: false,
            video: None,
            trackers: item.info.trackers,
            private: item.info.private,
            live: false,
        }
    }

    fn find_duplicate(&self, item: &Item, target: Option<(PathBuf, u64)>) -> Option<Duplicate> {
        let wanted = Wanted { url: &item.url, checksum: item.checksum.as_deref(), target };
        let items = self.lock().items.clone();
        duplicates::find(&wanted, &items, |which| self.history.find(which))
    }

    /// Adds downloads in one go; invalid entries are rejected as a whole.
    pub fn add(&self, new: Vec<NewDownload>, start: bool) -> Result<Vec<Id>> {
        let i = self.lock();
        let first = i.items.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        let mut made = Vec::with_capacity(new.len());
        for (id, n) in (first..).zip(new) {
            let queue = n.queue.clone();
            let (mut item, source) = make_item(n, id, &i.settings)?;
            item.category = bundle_category(&i.settings, &item.files, &item.file_name);
            if let Some(v) = &item.video {
                item.category = if v.quality == "audio" { "audio" } else { "video" }.into();
            }
            let rule = i.settings.category(&item.category);
            item.queue = queue.or(rule.and_then(|c| c.queue.clone())).unwrap_or_else(|| MAIN_QUEUE.into());
            if !i.queues.iter().any(|q| q.id == item.queue) {
                item.queue = MAIN_QUEUE.into();
            }
            if item.auto_dir {
                item.dir = i.settings.dir_for(&item.category);
            }
            item.status = if start { Status::Queued } else { Status::Paused };
            if let Some((kind, bytes)) = source {
                std::fs::create_dir_all(self.sources())?;
                std::fs::write(
                    self.sources().join(format!("{id}.{}", if kind == SourceKind::Torrent { "torrent" } else { "nzb" })),
                    bytes,
                )?;
            }
            made.push(item);
        }
        Ok(self.insert(i, made))
    }

    fn insert(&self, mut i: MutexGuard<'_, Inner>, made: Vec<Item>) -> Vec<Id> {
        let ids = made.iter().map(|x| x.id).collect();
        made.iter().for_each(|x| self.emit_item(x));
        i.items.extend(made);
        i.dirty = true;
        drop(i);
        self.pump();
        ids
    }

    /// Adds the files of a finished cloud download as ordinary downloads that
    /// inherit the choices made for `like`.
    pub(crate) fn fetch_remote(&self, like: &Item, account: &str, remote: &Remote) -> Result<Vec<Id>> {
        let entries = remote.entries();
        if entries.is_empty() {
            return Err(Error::Invalid("the download contains no files"));
        }
        let i = self.lock();
        let provider = i.settings.accounts.iter().find(|a| a.id == account).map(|a| a.provider.clone()).ok_or(Error::NotFound)?;
        let first = i.items.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        // Several files stay together in one folder.
        let top = |p: &str| p.split_once('/').map(|(t, _)| t.to_owned());
        let common = top(&entries[0].path).filter(|t| entries.iter().all(|e| top(&e.path).as_ref() == Some(t)));
        let folder = match common {
            _ if entries.len() == 1 => None,
            Some(_) => Some(String::new()),
            None => Some(file::sanitize(if remote.name.is_empty() { &like.file_name } else { &remote.name })),
        };
        let mut made = Vec::with_capacity(entries.len());
        for ((id, entry), file) in (first..).zip(entries).zip(&remote.files) {
            let (path, name) = entry.path.rsplit_once('/').map_or(("", entry.path.as_str()), |(d, n)| (d, n));
            let named = !file.path.is_empty();
            let name = if named { name.to_owned() } else { file::sanitize(&remote.name) };
            let category = i.settings.category_of(&name).to_owned();
            let base = if like.auto_dir { i.settings.dir_for(&category) } else { like.dir.clone() };
            let dir = match &folder {
                Some(f) => base.join(f).join(path),
                None => base,
            };
            made.push(Item {
                id,
                url: format!(
                    "cloud://{provider}/{}",
                    percent_encoding::utf8_percent_encode(&name, percent_encoding::NON_ALPHANUMERIC)
                ),
                origin: Some(Origin { account: account.into(), reference: file.reference.clone() }),
                file_name: name,
                auto_name: !named,
                dir,
                auto_dir: false,
                category,
                total: Some(entry.size).filter(|&s| s > 0),
                queue: like.queue.clone(),
                tags: like.tags.clone(),
                priority: like.priority,
                connections: like.connections,
                speed_limit: like.speed_limit,
                route: like.route,
                upload: like.upload.clone(),
                incognito: like.incognito,
                added_at: now_ms(),
                ..Item::default()
            });
        }
        Ok(self.insert(i, made))
    }

    /// Copies finished downloads to a cloud storage.
    pub fn send_to(&self, ids: &[Id], destination: &str) -> Result<()> {
        let mut i = self.lock();
        if !i.settings.destinations.iter().any(|d| d.id == destination) {
            return Err(Error::NotFound);
        }
        for item in i.items.iter_mut().filter(|x| ids.contains(&x.id)) {
            if item.status == Status::Completed && !item.moved && item.path().exists() {
                item.upload = Some(destination.into());
                item.unpack = false;
                item.status = Status::Queued;
                item.forced = true;
                self.emit_item(item);
            }
        }
        i.dirty = true;
        drop(i);
        self.pump();
        Ok(())
    }

    /// Ends recordings and keeps what they have.
    pub fn finish_recording(&self, ids: &[Id]) {
        let i = self.lock();
        for r in ids.iter().filter_map(|id| i.running.get(id)) {
            r.live.finish.store(true, Relaxed);
        }
    }

    /// Unpacks a finished archive again, for example with a password that was
    /// missing before. The download itself is not repeated.
    pub fn unpack(&self, ids: &[Id]) -> Result<()> {
        let mut i = self.lock();
        for item in i.items.iter_mut().filter(|x| ids.contains(&x.id)) {
            if item.status == Status::Completed && !item.moved && archive::is_first_volume(&item.path()) {
                item.unpack = true;
                item.error = None;
                item.status = Status::Queued;
                item.forced = true;
                self.emit_item(item);
            }
        }
        i.dirty = true;
        drop(i);
        self.pump();
        Ok(())
    }

    /// Replaces the tags of downloads.
    pub fn set_tags(&self, ids: &[Id], tags: &[String]) {
        let tags = clean_tags(tags);
        for &id in ids {
            self.update_item(id, |x| x.tags = tags.clone());
        }
    }

    pub fn set_priority(&self, ids: &[Id], priority: Priority) {
        for &id in ids {
            self.update_item(id, |x| x.priority = priority);
        }
        self.pump();
    }

    // ---- history ------------------------------------------------------------

    /// Oldest first.
    pub fn history(&self) -> Vec<Record> {
        self.history.all()
    }

    pub fn summary(&self, since: i64) -> Summary {
        history::summarize(&self.history.all(), since)
    }

    pub fn export_history(&self, csv: bool) -> String {
        history::export(&self.history.all(), csv)
    }

    /// Removes entries from the history, never files.
    pub fn forget_history(&self, numbers: &[u64]) {
        self.history.retain(|r| !numbers.contains(&r.number));
    }

    pub fn clear_history(&self) {
        self.history.clear();
    }

    /// What has been learned about servers.
    pub fn host_profiles(&self) -> Vec<(String, HostProfile)> {
        self.learned.all()
    }

    pub fn clear_host_profiles(&self) {
        self.learned.clear();
    }

    // ---- focus --------------------------------------------------------------

    pub fn focused(&self) -> bool {
        self.focus_of(&self.lock().settings)
    }

    /// Whether the focus mode holds downloads back right now.
    fn focus_of(&self, settings: &Settings) -> bool {
        (settings.focus.active || self.focus_auto.load(Relaxed)) && self.boost_left() == 0
    }

    /// Full speed for a while, whatever the general limit and the focus mode
    /// say; 0 ends it. Limits of queues and websites stay.
    pub fn boost(&self, minutes: u32) {
        let end = (minutes > 0).then(|| Instant::now() + Duration::from_secs(u64::from(minutes.min(24 * 60)) * 60));
        *self.boost.lock().unwrap() = end;
        self.focus_changed(self.focused());
        self.pump();
    }

    /// Seconds the boost still lasts.
    pub fn boost_left(&self) -> u64 {
        let end = *self.boost.lock().unwrap();
        end.and_then(|e| e.checked_duration_since(Instant::now())).map_or(0, |d| d.as_secs() + 1)
    }

    /// Ends a boost whose time is up.
    fn check_boost(&self) {
        let over = self.boost.lock().unwrap().is_some_and(|e| e <= Instant::now());
        if over {
            self.boost(0);
        }
    }

    /// Turns the focus mode on or off by hand.
    pub fn set_focus(&self, on: bool) {
        let mut s = self.settings();
        s.focus.active = on;
        // The same folder and proxy as before, so nothing can be refused.
        let _ = self.set_settings(s);
    }

    /// The settings as they apply right now.
    fn current(&self, i: &Inner) -> Settings {
        if self.boost_left() > 0 {
            Settings { limit_enabled: false, ..i.settings.clone() }
        } else if self.focus_of(&i.settings) {
            i.settings.focused()
        } else {
            i.settings.clone()
        }
    }

    fn check_focus(&self) {
        let focus = self.lock().settings.focus.clone();
        let on = focus.fullscreen && power::fullscreen()
            || focus.battery && power::on_battery()
            || focus.metered && power::metered()
            || !focus.programs.is_empty() && power::foreground_program().is_some_and(|p| focus.is_listed(&p));
        if self.focus_auto.swap(on, Relaxed) == on || focus.active || self.boost_left() > 0 {
            return;
        }
        self.focus_changed(on);
    }

    fn focus_changed(&self, on: bool) {
        let mut i = self.lock();
        self.apply_limits(&i);
        // Running ones that have to wait now go back into the queue.
        let (current, hold) = (self.current(&i), on && i.settings.focus.hold_low);
        let mut active: Vec<&Item> =
            i.items.iter().filter(|x| !x.forced && x.kind != Kind::Remote && i.running.contains_key(&x.id)).collect();
        active.sort_by_key(|x| std::cmp::Reverse(x.priority.weight()));
        let mut kept = 0;
        let mut out = Vec::new();
        for x in active {
            if hold && x.priority == Priority::Low || kept >= current.max_active {
                out.push(x.id);
            } else {
                kept += 1;
            }
        }
        for r in i.running.values() {
            r.live.cap.store(if on { current.max_connections.max(1) } else { 0 }, Relaxed);
        }
        i.dirty = true;
        drop(i);
        self.emit(Event::Focus(on));
        self.halt(&out, Status::Queued);
    }

    /// Sets the limits that all downloads share.
    fn apply_limits(&self, i: &Inner) {
        self.limiter.set_rate(self.current(i).effective_limit());
        // A running download may have changed its queue, or a limit may be new.
        for (id, running) in &i.running {
            if let Some(item) = i.items.iter().find(|x| x.id == *id) {
                *running.live.extra.lock().unwrap() = self.shared_limits_of(i, item);
            }
        }
        for (key, limiter) in self.shared_limits.lock().unwrap().iter() {
            let rate = match key.split_at(2) {
                ("q:", id) => i.queues.iter().find(|q| q.id == id).map(|q| q.speed_limit),
                (_, host) => i.settings.host_rules.iter().find(|r| r.host == host).map(|r| r.speed_limit),
            };
            limiter.set_rate(rate.unwrap_or(0));
        }
    }

    /// The limits this download shares with others of its queue and website.
    fn shared_limits_of(&self, i: &Inner, item: &Item) -> Vec<Arc<Limiter>> {
        let queue = i.queues.iter().find(|q| q.id == item.queue && q.speed_limit > 0);
        let host = url::Url::parse(&item.url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
        let site = i.settings.host_rules.iter().find(|r| r.covers(&host)).filter(|r| r.speed_limit > 0);
        let queue = queue.map(|q| self.shared_limit(format!("q:{}", q.id), q.speed_limit));
        let site = site.map(|r| self.shared_limit(format!("h:{}", r.host), r.speed_limit));
        queue.into_iter().chain(site).collect()
    }

    fn shared_limit(&self, key: String, rate: u64) -> Arc<Limiter> {
        let mut limits = self.shared_limits.lock().unwrap();
        let limiter = limits.entry(key).or_insert_with(|| Arc::new(Limiter::new(rate))).clone();
        limiter.set_rate(rate);
        limiter
    }

    pub(crate) fn sources(&self) -> PathBuf {
        self.data.join("sources")
    }

    pub(crate) fn update_item(&self, id: Id, change: impl FnOnce(&mut Item)) {
        let mut i = self.lock();
        if let Some(item) = i.item(id) {
            change(item);
            self.emit_item(item);
            i.dirty = true;
        }
    }

    // ---- control ----------------------------------------------------------

    pub fn pause(&self, ids: &[Id]) {
        self.halt(ids, Status::Paused);
    }

    /// Stops downloads; those that were only waiting change state directly.
    fn halt(&self, ids: &[Id], to: Status) {
        let mut i = self.lock();
        for &id in ids {
            if let Some(r) = i.running.get_mut(&id) {
                r.on_cancel = to;
                r.cancel.cancel();
            } else if let Some(item) = i.item(id).filter(|x| x.status == Status::Queued) {
                item.status = to;
                item.forced = false;
                self.emit_item(item);
            }
        }
        i.dirty = true;
        drop(i);
        self.pump();
    }

    pub fn resume(&self, ids: &[Id]) {
        let mut i = self.lock();
        for &id in ids {
            if let Some(r) = i.running.get_mut(&id) {
                // Pause and resume in quick succession.
                if r.cancel.is_cancelled() {
                    r.on_cancel = Status::Queued;
                }
            }
            if let Some(item) = i.item(id).filter(|x| x.status != Status::Completed) {
                item.forced = true;
                if item.status != Status::Active {
                    item.status = Status::Queued;
                    item.error = None;
                    self.emit_item(item);
                }
            }
        }
        i.dirty = true;
        drop(i);
        self.pump();
    }

    /// Starts over, discarding everything downloaded so far.
    pub async fn restart(&self, ids: &[Id]) {
        self.stop_and_wait(ids).await;
        let mut i = self.lock();
        for &id in ids {
            if let Some(item) = i.item(id) {
                discard(&item.part_path());
                let _ = std::fs::remove_file(self.sources().join(format!("{id}.done")));
                item.reset();
                item.status = Status::Paused;
            }
        }
        drop(i);
        self.resume(ids);
    }

    // ---- trackers -----------------------------------------------------------

    /// Trackers for all torrents, except private ones.
    pub fn trackers(&self) -> Vec<String> {
        self.secret("trackers").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Replaces the user's trackers for one torrent, or for all of them.
    pub fn set_trackers(&self, id: Option<Id>, list: &[String]) -> Result<Vec<String>> {
        let list = trackers::check_all(list)?;
        let Some(id) = id else {
            let mut i = self.lock();
            i.vault.insert("trackers".into(), serde_json::to_string(&list).map_err(std::io::Error::other)?);
            i.dirty = true;
            return Ok(list);
        };
        let running = {
            let mut i = self.lock();
            let running = i.running.contains_key(&id);
            let item = i.item(id).filter(|x| x.kind == Kind::Torrent).ok_or(Error::NotFound)?;
            item.secrets.trackers = list.clone();
            i.dirty = true;
            running
        };
        if running {
            // Announces go out at the start, and nothing loaded is lost.
            self.pause(&[id]);
            self.resume(&[id]);
        }
        Ok(list)
    }

    pub fn trackers_of(&self, id: Id) -> Result<Vec<String>> {
        Ok(self.item(id)?.secrets.trackers)
    }

    /// Keeps what a torrent file tells about itself.
    pub(crate) fn learn(&self, id: Id, t: &torrent::Torrent) {
        self.update_item(id, |i| describe(&mut i.info, t));
    }

    // ---- details ------------------------------------------------------------

    /// Current numbers of a running torrent or download.
    pub fn detail(&self, id: Id) -> Result<Detail> {
        let (live, flags) = {
            let i = self.lock();
            (i.running.get(&id).map(|r| r.live.clone()), i.settings.torrent.flags)
        };
        let seed = self.seeds.lock().unwrap().get(&id).map(|s| s.live.clone());
        let torrent = match (&live, &seed) {
            (Some(l), _) => l.torrent.lock().unwrap().clone(),
            (None, Some(s)) => s.torrent.lock().unwrap().clone(),
            _ => None,
        };
        let mut d = Detail::default();
        if let Some(o) = live.as_ref().and_then(|l| l.origin.lock().unwrap().clone()) {
            d.server = o.url.host_str().unwrap_or("").into();
        }
        if let Ok(bytes) = std::fs::read(self.sources().join(format!("{id}.torrent"))) {
            if let Ok(t) = torrent::Torrent::parse(&bytes) {
                let all = trackers::join(&t.trackers, t.private, &self.trackers_of(id)?, &self.trackers());
                d.trackers = all.iter().map(|t| trackers::shown(t)).collect();
                d.trackers.dedup();
            }
        }
        let Some(torrent) = torrent else { return Ok(d) };
        if let Some(l) = torrent.stats().live {
            let p = &l.snapshot.peer_stats;
            (d.known_peers, d.connecting, d.dead) = (p.seen, p.connecting, p.dead);
            d.pieces_done = l.snapshot.downloaded_and_checked_pieces;
            d.piece_ms = l.average_piece_download_time.map(|t| t.as_millis() as u64);
        }
        if let Some(l) = torrent.live() {
            let peers = l.per_peer_stats_snapshot(Default::default()).peers;
            let clean = |t: String| -> String { t.chars().filter(|c| !c.is_control()).take(40).collect() };
            for (address, p) in peers {
                let ip = address.parse::<std::net::SocketAddr>().ok().map(|a| a.ip());
                d.peers.push(Peer {
                    country: ip.filter(|_| flags).and_then(geo::country).unwrap_or("").into(),
                    client: clean(p.client_name.unwrap_or_default()),
                    connection: p.conn_kind.map(|k| k.to_string()).unwrap_or_default(),
                    down: p.counters.fetched_bytes,
                    up: p.counters.uploaded_bytes,
                    pieces: p.counters.downloaded_and_checked_pieces,
                    errors: p.counters.errors,
                    address,
                });
            }
            d.peers.sort_by_key(|p| std::cmp::Reverse((p.down + p.up, p.address.clone())));
            d.peers.truncate(300);
        }
        Ok(d)
    }

    /// Opens a download for a player, also while it is still running.
    pub async fn play(&self, id: Id, file: Option<usize>) -> Result<String> {
        let item = self.item(id)?;
        let streams = self.streams.get_or_try_init(stream::Streams::start).await?;
        if item.status == Status::Completed {
            if item.moved || item.kind == Kind::Remote {
                return Err(Error::Invalid("the file is not on this PC any more"));
            }
            let path = item.path();
            let path = if path.is_dir() {
                let wanted = file
                    .and_then(|n| item.files.get(n))
                    .or_else(|| item.files.iter().filter(|f| f.selected).max_by_key(|f| f.size));
                bundle::inside(&path, &wanted.ok_or(Error::NotFound)?.path)?
            } else {
                path
            };
            return if path.is_file() { Ok(streams.open(stream::Kind::File(path))) } else { Err(Error::NotFound) };
        }
        let live = self
            .lock()
            .running
            .get(&id)
            .map(|r| r.live.clone())
            .ok_or(Error::Invalid("start the download first, then it can be played"))?;
        let name = item.file_name.clone();
        match item.kind {
            Kind::Torrent => {
                let torrent =
                    live.torrent.lock().unwrap().clone().ok_or(Error::Invalid("the torrent is still being prepared"))?;
                let biggest =
                    || item.files.iter().enumerate().filter(|(_, f)| f.selected).max_by_key(|(_, f)| f.size).map(|(n, _)| n);
                let n = file.or_else(biggest).ok_or(Error::NotFound)?;
                let f = item.files.get(n).filter(|f| f.selected).ok_or(Error::Invalid("this file is not selected"))?;
                Ok(streams.open(stream::Kind::Torrent { torrent, file: n, size: f.size, name: f.path.clone() }))
            }
            Kind::Http => {
                let origin: Option<Arc<Upstream>> = live.origin.lock().unwrap().clone();
                let (Some(origin), Some(size)) = (origin, item.total) else {
                    return Err(Error::Invalid(
                        "the server does not allow jumping within the file, so it can only be played when it is finished",
                    ));
                };
                Ok(streams.open(stream::Kind::Partial { live, origin, path: item.part_path(), size, name }))
            }
            // Without its sound a video is of little use.
            Kind::Hls if !live.split.load(Relaxed) => {
                Ok(streams.open(stream::Kind::Growing { live, path: item.part_path(), name }))
            }
            // Archives and separate tracks only make sense as a whole.
            _ => Err(Error::Invalid("this kind of download can only be played when it is finished")),
        }
    }

    // ---- logos --------------------------------------------------------------

    fn logo_cache(&self) -> PathBuf {
        self.data.join("logos")
    }

    /// Logo of the site of a download as PNG, from the cache or, if the user
    /// wants that, from the site.
    pub async fn logo(&self, id: Id) -> Result<Option<Vec<u8>>> {
        let (item, settings) = (self.item(id)?, self.settings());
        let host = item.info.site.clone();
        if host.is_empty() || item.incognito {
            return Ok(None);
        }
        if let Some(known) = logos::stored(&self.logo_cache(), &host) {
            return Ok(known);
        }
        let contacted = !item.kind.is_p2p() && item.kind != Kind::Remote && item.origin.is_none();
        if !logos::allowed(settings.logos, contacted, item.incognito) {
            return Ok(None);
        }
        let client = self.client_for(settings.route_for(&item), "logo").await?;
        logos::fetch(&client, &settings.user_agent, &self.logo_cache(), &host).await
    }

    pub fn clear_logos(&self) {
        logos::clear(&self.logo_cache());
    }

    // ---- sharing ----------------------------------------------------------

    /// Starts sharing finished torrents as long as there are free places.
    pub(crate) fn pump_seeds(&self) {
        let general = self.trackers();
        let i = self.lock();
        let mut seeds = self.seeds.lock().unwrap();
        for item in i.items.iter().filter(|x| x.seeding && x.status == Status::Completed) {
            if seeds.len() >= i.settings.torrent.max_seeding.clamp(1, 50) || seeds.contains_key(&item.id) {
                continue;
            }
            let (live, cancel) = (Arc::new(seed::Live::default()), CancellationToken::new());
            live.uploaded.store(item.uploaded, Relaxed);
            live.millis.store(item.seeded_ms, Relaxed);
            seeds.insert(item.id, Seed { live: live.clone(), cancel: cancel.clone() });
            let job = seed::Job {
                item: item.clone(),
                source: self.sources().join(format!("{}.torrent", item.id)),
                settings: Arc::new(i.settings.clone()),
                net: self.net.clone(),
                route: i.settings.route_for(item),
                live,
                cancel,
                trackers: general.clone(),
            };
            let engine = self.me.clone();
            self.runtime.spawn(async move {
                let result = seed::run(&job).await;
                let Some(engine) = engine.upgrade() else { return };
                let again = matches!(result, Err(Error::Unprotected | Error::Network(_)));
                engine.store_seed(job.item.id, &job.live, result.is_ok() || !again && !matches!(result, Err(Error::Cancelled)));
                if again {
                    tokio::select! {
                        () = job.cancel.cancelled() => {}
                        () = tokio::time::sleep(Duration::from_secs(60)) => {}
                    }
                }
                engine.seeds.lock().unwrap().remove(&job.item.id);
                engine.idle.notify_waiters();
                engine.pump_seeds();
            });
        }
    }

    fn store_seed(&self, id: Id, live: &seed::Live, over: bool) {
        self.update_item(id, |x| {
            x.uploaded = live.uploaded.load(Relaxed);
            x.seeded_ms = live.millis.load(Relaxed);
            x.seeding &= !over;
        });
    }

    /// Shares a finished torrent now or stops doing so.
    pub async fn set_seeding(&self, ids: &[Id], on: bool) -> Result<()> {
        for &id in ids {
            let item = self.item(id)?;
            if on {
                let whole = item.kind == Kind::Torrent && item.files.iter().all(|f| f.selected);
                if !whole || !item.path().exists() || !self.sources().join(format!("{id}.torrent")).is_file() {
                    return Err(Error::Invalid("only complete torrents that are still in their folder can be shared"));
                }
                self.update_item(id, |x| {
                    x.seeding = true;
                    // Asked for explicitly, so it goes on until it is stopped.
                    x.seed_rule = Some(SeedRule { mode: SeedMode::Always, ..SeedRule::default() });
                });
            } else {
                self.update_item(id, |x| x.seeding = false);
            }
        }
        if !on {
            self.stop_seeds(ids).await;
        }
        self.pump_seeds();
        Ok(())
    }

    async fn stop_seeds(&self, ids: &[Id]) {
        for (id, s) in self.seeds.lock().unwrap().iter() {
            if ids.contains(id) {
                s.cancel.cancel();
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            while self.seeds.lock().unwrap().keys().any(|k| ids.contains(k)) {
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await;
    }

    fn report_seeds(&self) {
        let limit = self.lock().settings.torrent.upload_limit;
        let seeds = self.seeds.lock().unwrap();
        if seeds.is_empty() {
            return;
        }
        let share = if limit == 0 { 0 } else { (limit / seeds.len() as u64).max(1) };
        let list = seeds.iter().map(|(&id, s)| {
            s.live.limit.store(share, Relaxed);
            SeedProgress {
                id,
                speed: s.live.speed.load(Relaxed),
                uploaded: s.live.uploaded.load(Relaxed),
                peers: s.live.peers.load(Relaxed),
            }
        });
        self.emit(Event::Seeds(list.collect()));
    }

    /// Whether a torrent that has just finished is to be shared.
    fn wants_seeding(&self, settings: &Settings, item: &Item) -> bool {
        if item.kind != Kind::Torrent || item.incognito || item.moved || !item.files.iter().all(|f| f.selected) {
            return false;
        }
        let Ok(bytes) = std::fs::read(self.sources().join(format!("{}.torrent", item.id))) else { return false };
        let Ok(t) = torrent::Torrent::parse(&bytes) else { return false };
        let rule = seed::rule(settings, item, &t.trackers);
        !seed::done(&rule, item.total.unwrap_or(0), item.uploaded, item.seeded_ms)
    }

    /// Torrent files stay for sharing, but not longer than their entry.
    fn forget_sources(&self) {
        let known: Vec<Id> = self.lock().items.iter().map(|x| x.id).collect();
        for f in std::fs::read_dir(self.sources()).into_iter().flatten().flatten() {
            let id = f.path().file_stem().and_then(|s| s.to_str()?.parse::<Id>().ok());
            if id.is_some_and(|id| !known.contains(&id)) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }

    /// Files that describe a download are of no use once it is over.
    fn drop_sources(&self, id: Id) {
        for ext in ["torrent", "nzb", "done"] {
            let _ = std::fs::remove_file(self.sources().join(format!("{id}.{ext}")));
        }
    }

    /// Removes entries. Partial files always go, finished files only on request
    /// and then into the recycle bin.
    pub async fn remove(&self, ids: &[Id], delete_files: bool) -> Result<()> {
        self.stop_and_wait(ids).await;
        self.stop_seeds(ids).await;
        let gone: Vec<Item> = {
            let mut i = self.lock();
            let (gone, keep) = std::mem::take(&mut i.items).into_iter().partition(|x| ids.contains(&x.id));
            i.items = keep;
            i.dirty = true;
            gone
        };
        for x in &gone {
            self.drop_sources(x.id);
            self.emit(Event::Removed(x.id));
        }
        tokio::task::spawn_blocking(move || {
            for item in gone {
                if item.status != Status::Completed && item.completed_at.is_none() {
                    // An empty name would stand for the folder itself.
                    if !item.file_name.is_empty() && !item.auto_name {
                        discard(&item.part_path());
                    }
                } else if delete_files && !item.moved && !item.file_name.is_empty() && item.path().exists() {
                    trash::delete(item.path()).map_err(std::io::Error::other)?;
                }
            }
            Ok::<_, std::io::Error>(())
        })
        .await
        .map_err(std::io::Error::other)??;
        self.pump();
        Ok(())
    }

    async fn stop_and_wait(&self, ids: &[Id]) {
        self.pause(ids);
        loop {
            let ended = self.idle.notified();
            if !ids.iter().any(|id| self.lock().running.contains_key(id)) {
                return;
            }
            // The timeout covers a job that ended between the two lines above.
            let _ = tokio::time::timeout(Duration::from_millis(100), ended).await;
        }
    }

    /// Replaces an expired address while keeping the downloaded data.
    pub fn set_url(&self, id: Id, url: &str) -> Result<()> {
        let mut parsed = http::parse_url(url)?;
        let mut i = self.lock();
        if i.running.contains_key(&id) {
            return Err(Error::Invalid("pause the download first"));
        }
        let item = i.item(id).ok_or(Error::NotFound)?;
        if !matches!(item.kind, Kind::Http | Kind::Hls) || item.origin.is_some() {
            return Err(Error::Invalid("this download has no address that could be replaced"));
        }
        take_userinfo(&mut parsed, &mut item.secrets);
        item.url = parsed.into();
        // Validators differ between mirrors; the size is still checked.
        item.etag = None;
        item.last_modified = None;
        self.emit_item(item);
        i.dirty = true;
        Ok(())
    }

    /// Sign-in for the next attempt. Archives and protected links only need
    /// the password.
    pub fn set_login(&self, id: Id, username: &str, password: &str) -> Result<()> {
        let mut i = self.lock();
        let secrets = &mut i.item(id).ok_or(Error::NotFound)?.secrets;
        (secrets.username, secrets.password) = (username.into(), password.into());
        i.dirty = true;
        Ok(())
    }

    pub fn configure(&self, id: Id, speed_limit: u64, connections: Option<u32>) -> Result<()> {
        let mut i = self.lock();
        if let Some(r) = i.running.get(&id) {
            r.live.limiter.set_rate(speed_limit);
        }
        let item = i.item(id).ok_or(Error::NotFound)?;
        item.speed_limit = speed_limit;
        item.connections = connections.map(|c| c.clamp(1, MAX_CONNECTIONS));
        self.emit_item(item);
        i.dirty = true;
        Ok(())
    }

    pub fn move_to_queue(&self, ids: &[Id], queue: &str) -> Result<()> {
        let mut i = self.lock();
        if !i.queues.iter().any(|q| q.id == queue) {
            return Err(Error::NotFound);
        }
        for item in i.items.iter_mut().filter(|x| ids.contains(&x.id)) {
            item.queue = queue.into();
            self.emit_item(item);
        }
        i.dirty = true;
        self.apply_limits(&i);
        drop(i);
        self.pump();
        Ok(())
    }

    /// Puts downloads at the front of the line.
    pub fn prioritize(&self, ids: &[Id]) {
        let mut i = self.lock();
        i.items.sort_by_key(|x| !ids.contains(&x.id));
        i.dirty = true;
    }

    // ---- queues and settings ----------------------------------------------

    pub fn save_queue(&self, mut queue: Queue) {
        queue.max_active = queue.max_active.clamp(1, 32);
        let mut i = self.lock();
        i.in_window.remove(&queue.id);
        match i.queues.iter_mut().find(|q| q.id == queue.id) {
            Some(q) => {
                queue.running = q.running;
                *q = queue;
            }
            None => i.queues.push(queue),
        }
        self.apply_limits(&i);
        self.queues_changed(i);
        self.check_schedules();
        self.pump();
    }

    pub fn remove_queue(&self, id: &str) -> Result<()> {
        if id == MAIN_QUEUE {
            return Err(Error::Invalid("the main queue cannot be removed"));
        }
        let mut i = self.lock();
        i.queues.retain(|q| q.id != id);
        for item in i.items.iter_mut().filter(|x| x.queue == id) {
            item.queue = MAIN_QUEUE.into();
            self.emit_item(item);
        }
        self.apply_limits(&i);
        self.queues_changed(i);
        self.pump();
        Ok(())
    }

    pub fn set_queue_running(&self, id: &str, running: bool) {
        let mut i = self.lock();
        let Some(q) = i.queues.iter_mut().find(|q| q.id == id) else { return };
        q.running = running;
        let active: Vec<Id> =
            i.items.iter().filter(|x| x.queue == id && !x.forced && i.running.contains_key(&x.id)).map(|x| x.id).collect();
        self.queues_changed(i);
        if !running {
            self.halt(&active, Status::Queued);
        }
        self.pump();
    }

    fn queues_changed(&self, mut i: MutexGuard<'_, Inner>) {
        i.dirty = true;
        self.emit(Event::Queues(i.queues.clone()));
    }

    pub fn set_settings(&self, mut s: Settings) -> Result<()> {
        s.max_active = s.max_active.clamp(1, 32);
        s.connections = s.connections.clamp(1, MAX_CONNECTIONS);
        s.max_connections = s.max_connections.clamp(1, MAX_CONNECTIONS);
        s.retries = s.retries.min(100);
        if !s.download_dir.is_absolute() {
            return Err(Error::Invalid("the download folder must be an absolute path"));
        }
        let client = http::build_client(&s, None)?;
        let mut i = self.lock();
        for x in &s.indexers {
            if x.kind == IndexerKind::Web {
                crate::search::check_rules(&x.url, &x.web)?;
            }
        }
        // Accepting the terms is a step of its own.
        s.consent = i.settings.consent.clone();
        s.version = i.settings.version;
        // Keys of accounts and servers that no longer exist have to go.
        let known = |key: &str| match key.split(':').collect::<Vec<_>>()[..] {
            ["account", id] => s.accounts.iter().any(|a| a.id == id),
            ["news", id] => s.usenet.servers.iter().any(|a| a.id == id),
            ["indexer", id] => s.indexers.iter().any(|a| a.id == id),
            ["storage", id, _] => s.destinations.iter().any(|a| a.id == id),
            _ => true,
        };
        i.vault.retain(|k, _| known(k));
        self.net.configure(RouteConfig::from(&s));
        if s.use_system_proxy != i.settings.use_system_proxy || s.privacy.https_only != i.settings.privacy.https_only {
            i.client = client;
        }
        let was = i.settings.focus.active || self.focus_auto.load(Relaxed);
        // Sharing goes on with the new rules and above all the new route.
        let (a, b) = (&s, &i.settings);
        if (a.p2p_route, &a.vpn_interface, &a.proxy_url) != (b.p2p_route, &b.vpn_interface, &b.proxy_url)
            || (&a.torrent.seed, &a.torrent.seed_sites, a.torrent.dht) != (&b.torrent.seed, &b.torrent.seed_sites, b.torrent.dht)
        {
            self.seeds.lock().unwrap().values().for_each(|x| x.cancel.cancel());
        }
        i.settings = s.clone();
        i.dirty = true;
        self.apply_limits(&i);
        drop(i);
        self.emit(Event::Settings(Box::new(s)));
        self.check_focus();
        if self.focused() != was {
            self.focus_changed(!was);
        }
        self.pump();
        self.pump_seeds();
        Ok(())
    }

    /// Records that the user has accepted the terms for torrents and Usenet.
    pub fn accept_terms(&self) {
        let mut i = self.lock();
        i.settings.consent = Consent { version: CONSENT_VERSION, at: now_ms() };
        i.dirty = true;
        let s = i.settings.clone();
        drop(i);
        self.emit(Event::Settings(Box::new(s)));
    }

    // ---- scheduling -------------------------------------------------------

    /// Starts waiting downloads as long as there are free slots.
    fn pump(&self) {
        let mut i = self.lock();
        let current = self.current(&i);
        let hold = current.focus.hold_low && self.focus_of(&i.settings);
        loop {
            // Jobs at a provider cost nothing here and take no slot.
            let mut busy: HashMap<&str, usize> = HashMap::new();
            for x in i.items.iter().filter(|x| x.kind != Kind::Remote && i.running.contains_key(&x.id)) {
                *busy.entry(&x.queue).or_default() += 1;
            }
            let free = busy.values().sum::<usize>() < current.max_active.min(i.settings.max_active);
            let allowed = |x: &Item| {
                let queue = || i.queues.iter().find(|q| q.id == x.queue && q.running);
                if x.kind == Kind::Remote {
                    return i.settings.max_active > 0 && (x.forced || queue().is_some());
                }
                let held = hold && x.priority == Priority::Low && !x.forced;
                !held
                    && free
                    && (x.forced || queue().is_some_and(|q| busy.get(q.id.as_str()).copied().unwrap_or(0) < q.max_active))
            };
            let waiting = |x: &&Item| x.status == Status::Queued && !i.running.contains_key(&x.id);
            let next = i
                .items
                .iter()
                .enumerate()
                .filter(|(_, x)| waiting(x) && allowed(x))
                .max_by_key(|(n, x)| (x.forced, x.priority.weight(), std::cmp::Reverse(*n)));
            let Some(id) = next.map(|(_, x)| x.id) else { return };
            self.launch(&mut i, id);
        }
    }

    fn launch(&self, i: &mut Inner, id: Id) {
        let focused = self.focus_of(&i.settings);
        let current = self.current(i);
        let settings = Arc::new(i.settings.clone());
        let client = i.client.clone();
        let Some(item) = i.item(id) else { return };
        // Torrents, Usenet and cloud jobs keep track of their state themselves,
        // and finished downloads only wait for their copy.
        if matches!(item.kind, Kind::Http | Kind::Hls) && item.completed_at.is_none() {
            // A recording is continued, never started over.
            let started = item.hls_done > 0 || (!item.segments.is_empty() && item.resumable == Some(true));
            if !(started && item.part_path().is_file()) {
                // Without usable data a leftover partial file only blocks the name.
                // `resumable` is known as soon as the name belongs to us.
                if item.resumable.is_some() {
                    discard(&item.part_path());
                }
                item.reset();
            }
        }
        item.status = Status::Active;
        item.error = None;
        item.stats.starts += 1;
        item.stats.started_at.get_or_insert_with(now_ms);
        let snapshot = item.clone();
        self.emit_item(item);
        i.dirty = true;

        let route = settings.route_for(&snapshot);
        let rule = settings.category(&snapshot.category);
        let limit = match snapshot.speed_limit {
            0 => rule.map_or(0, |c| c.speed_limit),
            own => own,
        };
        let host = url::Url::parse(&snapshot.url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
        let site = settings.host_rules.iter().find(|r| r.covers(&host));
        // Numbers the user has chosen are taken as they are.
        let chosen = snapshot.connections.or(site.and_then(|r| r.connections)).or(rule.and_then(|c| c.connections));
        let auto = chosen.is_none() && settings.auto_connections;
        let connections = chosen.unwrap_or(if auto { current.max_connections } else { current.connections });
        let learns = settings.learn_hosts && !snapshot.incognito && route != Route::Tor;
        let known = self.learned.get(&host).filter(|_| learns && auto).map(|p| p.connections).filter(|&n| n > 0);
        let live = Arc::new(Live::new(limit));
        live.share.store(current.effective_limit() / (i.running.len() as u64 + 1), Relaxed);
        if focused {
            live.cap.store(current.max_connections.max(1), Relaxed);
        }
        *live.extra.lock().unwrap() = self.shared_limits_of(i, &snapshot);
        let cancel = CancellationToken::new();
        i.running.insert(
            id,
            Running {
                live: live.clone(),
                cancel: cancel.clone(),
                on_cancel: Status::Paused,
                last: (Instant::now(), 0, 0),
                second: (Instant::now(), 0),
                speed: 0.0,
                upload_speed: 0.0,
            },
        );
        let meta_engine = self.me.clone();
        let ctx = Ctx {
            client,
            spec: Spec::none(),
            name: None,
            global: self.limiter.clone(),
            live,
            cancel,
            connections: connections.clamp(1, MAX_CONNECTIONS),
            auto,
            known,
            retries: settings.retries,
            on_meta: Box::new(move |m| meta_engine.upgrade().ok_or(Error::Cancelled)?.apply_meta(id, route, m)),
            settings,
            net: self.net.clone(),
            route,
            sources: self.sources(),
            components: self.components_dir(),
            engine: self.me.clone(),
        };
        let engine = self.me.clone();
        self.wake.notify_one();
        self.runtime.spawn(async move {
            // The extra task turns a panic into a failed download.
            let live = ctx.live.clone();
            let result = tokio::spawn(job::run(ctx, snapshot)).await.unwrap_or_else(|e| Err(std::io::Error::other(e).into()));
            live.over.store(true, Relaxed);
            if let Some(engine) = engine.upgrade() {
                engine.settle(&mut engine.lock(), id, result);
                engine.idle.notify_waiters();
                engine.pump();
                engine.pump_seeds();
                let _ = engine.save(false).await;
            }
        });
    }

    /// Stores what the first response revealed and fixes the final file name.
    fn apply_meta(&self, id: Id, route: Route, m: &Meta) -> Result<PathBuf> {
        let mut i = self.lock();
        let settings = i.settings.clone();
        let taken = i.taken(id);
        let limiter = i.running.get(&id).map(|r| r.live.clone());
        let item = i.item(id).ok_or(Error::Cancelled)?;
        let mut name = if item.auto_name { m.name.clone() } else { item.file_name.clone() };
        if m.hls {
            item.kind = Kind::Hls;
            name = hls::output_name(&name);
        }
        item.category = settings.category_of(&name).to_owned();
        if item.auto_dir {
            item.dir = settings.dir_for(&item.category);
        }
        if settings.route_for(item) != route {
            // Only now it is clear that rules for this type demand another
            // route. Nothing has been written yet, so start over there.
            item.file_name = name;
            item.auto_name = false;
            i.running.get_mut(&id).ok_or(Error::Cancelled)?.on_cancel = Status::Queued;
            return Err(Error::Cancelled);
        }
        if let (0, Some(live), Some(rule)) = (item.speed_limit, limiter, settings.category(&item.category)) {
            live.limiter.set_rate(rule.speed_limit);
        }
        std::fs::create_dir_all(&item.dir)?;
        item.file_name = file::unique_name(&item.dir, &name, |p| taken.iter().any(|t| t == p));
        item.auto_name = false;
        item.auto_dir = false;
        item.total = m.total.filter(|_| !m.hls);
        item.resumable = Some(m.resumable || m.hls);
        item.info.content_type = m.content_type.clone();
        item.info.server = m.server.clone();
        item.info.modified = m.last_modified.clone().unwrap_or_default();
        item.etag = m.etag.clone();
        item.last_modified = m.last_modified.clone();
        let part = item.part_path();
        self.emit_item(item);
        i.dirty = true;
        Ok(part)
    }

    /// Same for torrents and Usenet: stores the contents and returns the
    /// folder to work in together with the files and their selection.
    pub(crate) fn apply_bundle(&self, id: Id, name: &str, files: Vec<FileEntry>) -> Result<(PathBuf, Vec<FileEntry>)> {
        let mut i = self.lock();
        let settings = i.settings.clone();
        let taken = i.taken(id);
        let item = i.item(id).ok_or(Error::Cancelled)?;
        if item.files.len() != files.len() || item.files.iter().zip(&files).any(|(a, b)| a.path != b.path) {
            item.files = files;
        }
        if item.category.is_empty() || item.auto_name {
            item.category = bundle_category(&settings, &item.files, name);
        }
        if item.auto_dir {
            item.dir = settings.dir_for(&item.category);
        }
        std::fs::create_dir_all(&item.dir)?;
        if item.auto_name {
            item.file_name = file::unique_name(&item.dir, &file::sanitize(name), |p| taken.iter().any(|t| t == p));
        }
        item.auto_name = false;
        item.auto_dir = false;
        item.total = Some(item.files.iter().filter(|f| f.selected).map(|f| f.size).sum());
        item.resumable = Some(true);
        let result = (item.part_path(), item.files.clone());
        self.emit_item(item);
        i.dirty = true;
        Ok(result)
    }

    /// Records the outcome of a job.
    fn settle(&self, i: &mut Inner, id: Id, result: Result<Outcome>) {
        let running = i.running.remove(&id);
        let on_cancel = running.as_ref().map_or(Status::Paused, |r| r.on_cancel);
        i.dirty = true;
        let settings = i.settings.clone();
        let Some(item) = i.item(id) else { return };
        if let Some(r) = &running {
            store_progress(item, &r.live);
        }
        item.stage = Stage::Transfer;
        let failure = |e: &Error| Failure { code: e.code().into(), message: e.to_string() };
        match result {
            Ok(out) => {
                if let Some(path) = &out.path {
                    if let (Some(dir), Some(name)) = (path.parent(), path.file_name()) {
                        item.dir = dir.to_owned();
                        item.file_name = name.to_string_lossy().into_owned();
                    }
                    if !out.moved {
                        item.downloaded = bundle::size(path);
                        item.total = Some(item.downloaded);
                    }
                } else {
                    item.downloaded = item.total.unwrap_or(item.downloaded);
                }
                item.segments.clear();
                item.scan = out.scan;
                item.report = out.report;
                item.moved = out.moved;
                // The file is there, even if its copy did not work out.
                item.error = out.problem.as_ref().filter(|e| !matches!(e, Error::Cancelled)).map(failure);
                item.completed_at.get_or_insert_with(now_ms);
                item.status = Status::Completed;
                item.seeding = self.wants_seeding(&settings, item);
                // Complete torrents can still be shared later.
                if item.kind != Kind::Torrent || item.incognito || item.files.iter().any(|f| !f.selected) {
                    self.drop_sources(id);
                }
            }
            Err(Error::Cancelled) if item.completed_at.is_some() => item.status = Status::Completed,
            Err(Error::Cancelled) => item.status = on_cancel,
            Err(e) => {
                if let Error::Threat(remains) = e {
                    item.scan = Some(ScanState::Threat);
                    if remains != Remains::Left {
                        // Nothing is left to continue from.
                        item.downloaded = 0;
                        item.segments.clear();
                        item.hls_done = 0;
                        item.files.iter_mut().for_each(|f| f.done = 0);
                        let _ = std::fs::remove_file(self.sources().join(format!("{id}.done")));
                    }
                }
                item.error = Some(failure(&e));
                item.status = Status::Failed;
            }
        }
        if item.status != Status::Queued {
            item.forced = false;
        }
        let (status, queue) = (item.status, item.queue.clone());
        item.unpack &= status == Status::Queued || status == Status::Paused;
        self.emit_item(item);
        let route = settings.route_for(item);
        if settings.keep_history {
            if let Some(record) = Record::of(item, route, now_ms()) {
                self.history.add(record);
            }
        }
        if let Some(r) = &running {
            self.learn_host(&settings, item, route, &r.live);
        }
        // A cloud job has been replaced by its files. Private downloads leave
        // no trace either.
        let replaced = item.kind == Kind::Remote && !item.keep;
        if status == Status::Completed && (item.incognito || replaced) {
            i.items.retain(|x| x.id != id);
            self.emit(Event::Removed(id));
            if replaced {
                return;
            }
        }
        if matches!(status, Status::Completed | Status::Failed) {
            self.emit(Event::Finished { id, ok: status == Status::Completed });
            let pending = i.items.iter().any(|x| x.queue == queue && matches!(x.status, Status::Queued | Status::Active));
            let action = i.queues.iter().find(|q| q.id == queue).map_or(FinishAction::None, |q| q.on_finish);
            if !pending && action != FinishAction::None {
                self.emit(Event::QueueDone { queue, action });
            }
        }
    }

    /// Remembers how the server behaved, for the next download from it.
    fn learn_host(&self, settings: &Settings, item: &Item, route: Route, live: &Live) {
        let over = matches!(item.status, Status::Completed | Status::Failed);
        let private = item.incognito || route == Route::Tor || item.origin.is_some();
        if !settings.learn_hosts || !over || private || item.kind != Kind::Http {
            return;
        }
        let Some(host) = url::Url::parse(&item.url).ok().and_then(|u| u.host_str().map(str::to_owned)) else { return };
        let useful = live.useful.load(Relaxed);
        let seen = Observation {
            ranges: item.resumable == Some(true),
            connections: useful,
            rate: item.stats.average(),
            latency_ms: live.latency.load(Relaxed),
            throttles: useful > 0 && item.stats.most_connections > useful,
            failed: item.status == Status::Failed,
        };
        self.learned.record(&host, seen, now_ms());
    }

    fn check_schedules(&self) {
        let now = chrono::Local::now().naive_local();
        let mut changes = Vec::new();
        {
            let mut guard = self.lock();
            let i = &mut *guard;
            for q in i.queues.iter().filter(|q| q.schedule.enabled) {
                let inside = schedule::in_window(&q.schedule, now);
                // Only act on transitions so manual starts and stops are kept.
                if i.in_window.insert(q.id.clone(), inside) != Some(inside) && q.running != inside {
                    changes.push((q.id.clone(), inside));
                }
            }
        }
        for (id, run) in changes {
            self.set_queue_running(&id, run);
        }
    }

    async fn tick_loop(engine: Weak<Self>) {
        let (mut last_check, mut last_save, mut last_clean) = (Instant::now(), Instant::now(), None::<Instant>);
        let mut last_focus = Instant::now();
        loop {
            let Some(e) = engine.upgrade() else { return };
            let idle = e.lock().running.is_empty();
            let me = Arc::downgrade(&e);
            if idle {
                // Hardly any work while the app only waits in the background.
                let _ = tokio::time::timeout(IDLE_TICK, e.wake.notified()).await;
            }
            drop(e);
            if !idle {
                tokio::time::sleep(TICK).await;
            }
            let Some(e) = me.upgrade() else { return };
            e.report_progress();
            e.report_seeds();
            e.check_boost();
            if last_check.elapsed() >= Duration::from_secs(1) {
                e.check_schedules();
                last_check = Instant::now();
            }
            // Only worth asking while there is something to hold back.
            if last_focus.elapsed() >= Duration::from_secs(5) && (!idle || e.focus_auto.load(Relaxed)) {
                e.check_focus();
                last_focus = Instant::now();
            }
            if last_save.elapsed() >= Duration::from_secs(2) {
                let _ = e.save(false).await;
                last_save = Instant::now();
            }
            if last_clean.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                e.forget_old();
                e.net.tor.stop_if_idle().await;
                last_clean = Some(Instant::now());
            }
        }
    }

    /// Removes finished downloads from the list once they are old enough.
    fn forget_old(&self) {
        let mut i = self.lock();
        let days = i.settings.privacy.history_days;
        if days == 0 {
            return;
        }
        let limit = now_ms() - i64::from(days) * 86_400_000;
        self.history.retain(|r| r.at >= limit);
        i.forget(|x| x.completed_at.is_some_and(|t| t < limit)).into_iter().for_each(|id| self.emit(Event::Removed(id)));
    }

    fn report_progress(&self) {
        let mut guard = self.lock();
        let i = &mut *guard;
        if i.running.is_empty() {
            return;
        }
        let mut out = Vec::with_capacity(i.running.len());
        // Every download gets its part of the limit. What one does not use
        // goes to the others.
        let limit = self.current(i).effective_limit();
        let ids: Vec<Id> = i.running.keys().copied().collect();
        let mut wants = Vec::with_capacity(ids.len());
        let mut counted = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(item) = i.items.iter().find(|x| x.id == id && x.kind != Kind::Remote) else { continue };
            let r = &i.running[&id];
            let given = r.live.share.load(Relaxed) as f64;
            // Clearly below its share for a while: give it just a bit more
            // than it uses, so that it can still grow.
            let slow = item.stats.active_ms >= 3000 && r.speed < given * 0.7;
            wants.push((item.priority.weight(), slow.then(|| (r.speed * 1.25) as u64 + 64 * 1024)));
            counted.push(id);
        }
        let shares = if limit == 0 { vec![0; wants.len()] } else { fair_shares(limit, &wants) };
        for (id, share) in counted.iter().zip(shares) {
            if let Some(r) = i.running.get(id) {
                r.live.share.store(share, Relaxed);
                r.live.fair.set_rate(if counted.len() > 1 { share } else { 0 });
            }
        }
        for (id, r) in &mut i.running {
            let Some(item) = i.items.iter_mut().find(|x| x.id == *id) else { continue };
            store_progress(item, &r.live);
            let (now, bytes, sent) = (Instant::now(), r.live.received.load(Relaxed), r.live.uploaded.load(Relaxed));
            let secs = now.duration_since(r.last.0).as_secs_f64().max(0.001);
            // Exponential average with a time constant of about one second.
            let smooth = 1.0 - (-secs).exp();
            r.speed += (bytes.saturating_sub(r.last.1) as f64 / secs - r.speed) * smooth;
            r.upload_speed += (sent.saturating_sub(r.last.2) as f64 / secs - r.upload_speed) * smooth;
            r.last = (now, bytes, sent);
            if now.duration_since(r.second.0) >= Duration::from_secs(1) {
                item.stats.second(bytes.saturating_sub(r.second.1), r.speed as u64, r.live.connections.load(Relaxed));
                r.second = (r.second.0 + Duration::from_secs(1), bytes);
            }
            let total = if matches!(item.kind, Kind::Hls | Kind::Video) {
                Some(r.live.estimate.load(Relaxed)).filter(|&t| t > 0)
            } else {
                item.total
            };
            let (stage, mut percent) = r.live.stage();
            if stage == Stage::Connecting {
                percent = Some(self.net.tor.progress()).filter(|&p| p > 0);
            }
            out.push(Progress {
                id: *id,
                downloaded: item.downloaded,
                total,
                speed: if item.kind == Kind::Remote { r.live.remote_speed.load(Relaxed) } else { r.speed as u64 },
                connections: r.live.connections.load(Relaxed),
                segments: item.segments.clone(),
                stage,
                upload_speed: r.upload_speed as u64,
                uploaded: item.uploaded,
                percent,
                files: if item.files.len() <= MAX_FILE_PROGRESS {
                    item.files.iter().map(|f| f.done).collect()
                } else {
                    Vec::new()
                },
            });
        }
        i.dirty = true;
        self.emit(Event::Progress(out));
    }

    /// Also called by jobs whenever forgetting something would be costly, such
    /// as the name of a file they are about to create.
    pub(crate) async fn save(&self, force: bool) -> Result<()> {
        let _order = self.saving.lock().await;
        let state = {
            let mut i = self.lock();
            if !std::mem::take(&mut i.dirty) && !force {
                return Ok(());
            }
            State { settings: i.settings.clone(), queues: i.queues.clone(), items: i.items.clone(), vault: i.vault.clone() }
        };
        let store = self.store.clone();
        let res = tokio::task::spawn_blocking(move || store.save(state)).await.map_err(std::io::Error::other)?;
        if res.is_err() {
            self.lock().dirty = true;
        }
        res
    }

    /// Stops all transfers in a resumable state and writes everything to disk.
    pub async fn shutdown(&self) -> Result<()> {
        let ids: Vec<Id> = {
            let mut i = self.lock();
            i.settings.max_active = i.settings.max_active.max(1);
            i.running.keys().copied().collect()
        };
        // Blocks the pump while the jobs wind down.
        let limit = std::mem::replace(&mut self.lock().settings.max_active, 0);
        self.halt(&ids, Status::Queued);
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            while !self.lock().running.is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        {
            let mut i = self.lock();
            i.settings.max_active = limit;
            if i.settings.privacy.clear_on_exit {
                i.forget(|_| true);
                self.history.clear();
            }
        }
        let seeds: Vec<Id> = self.seeds.lock().unwrap().keys().copied().collect();
        self.stop_seeds(&seeds).await;
        self.net.tor.stop().await;
        self.save(true).await
    }
}

fn store_progress(item: &mut Item, live: &Live) {
    if item.kind == Kind::Http {
        let table = live.table.lock().unwrap();
        let segments = table.snapshot();
        // Empty until the server has answered.
        if !segments.is_empty() {
            item.downloaded = table.downloaded();
            // An unknown length cannot be resumed, so there is nothing to keep.
            item.segments = if item.total.is_some() { segments } else { Vec::new() };
        }
        return;
    }
    if item.completed_at.is_some() {
        return;
    }
    item.downloaded = live.written.load(Relaxed);
    if item.kind == Kind::Hls {
        item.hls_done = live.hls_done.load(Relaxed);
    }
    item.uploaded = live.uploaded.load(Relaxed);
    for (f, done) in item.files.iter_mut().zip(live.files.lock().unwrap().iter()) {
        f.done = *done;
    }
}

/// Deletes a partial download, which is a folder for torrents and Usenet.
fn discard(part: &Path) {
    let _ = if part.is_dir() { std::fs::remove_dir_all(part) } else { std::fs::remove_file(part) };
}

/// The type of the largest file decides, otherwise the name.
fn bundle_category(settings: &Settings, files: &[FileEntry], name: &str) -> String {
    let largest = files.iter().filter(|f| f.selected).max_by_key(|f| f.size);
    settings.category_of(largest.map_or(name, |f| &f.path)).to_owned()
}

/// After a crash the list may not know yet that a download had just got its
/// final name. That name was free when it was chosen, so the file is ours.
fn recover(item: &mut Item, settings: &Settings) {
    if item.kind == Kind::Remote || item.resumable.is_none() || item.completed_at.is_some() || item.part_path().exists() {
        return;
    }
    let path = item.path();
    let single = matches!(item.kind, Kind::Http | Kind::Hls);
    let Ok(meta) = path.metadata() else { return };
    if single && (!meta.is_file() || item.total.is_some_and(|t| t != meta.len())) {
        return;
    }
    item.downloaded = bundle::size(&path);
    item.total = Some(item.downloaded);
    item.segments.clear();
    item.completed_at = Some(now_ms());
    if item.upload.is_none() {
        item.upload = settings.category(&item.category).and_then(|c| c.upload.clone());
    }
    if item.upload.is_none() {
        item.status = Status::Completed;
    }
}

fn describe(info: &mut Info, t: &torrent::Torrent) {
    info.description = t.comment.clone();
    info.created_by = t.created_by.clone();
    info.published = t
        .created
        .and_then(|c| chrono::DateTime::from_timestamp(c, 0))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    info.hash = t.hash.clone();
    (info.pieces, info.piece_size) = (Some(t.pieces), Some(t.piece_size));
    (info.private, info.trackers) = (t.private, t.trackers.len() as u32);
    if info.site.is_empty() {
        // Comments often hold the page the torrent comes from.
        let page = t.comment.split_whitespace().find_map(logos::host_of);
        info.site =
            page.or_else(|| t.trackers.iter().find_map(|t| logos::host_of(t)).map(|h| logos::site(&h))).unwrap_or_default();
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Short, unique and without control characters.
fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let tag: String =
            tag.chars().filter(|c| !c.is_control() && *c != ',').collect::<String>().trim().chars().take(30).collect();
        if !tag.is_empty() && !out.iter().any(|t| t.eq_ignore_ascii_case(&tag)) && out.len() < 12 {
            out.push(tag);
        }
    }
    out
}

/// Moves `user:password@` out of the address into protected storage.
fn take_userinfo(url: &mut url::Url, secrets: &mut Secrets) {
    let decode = |s: &str| percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned();
    if !url.username().is_empty() {
        secrets.username = decode(url.username());
        secrets.password = decode(url.password().unwrap_or(""));
        let _ = url.set_username("");
        let _ = url.set_password(None);
    }
}

fn make_item(new: NewDownload, id: Id, settings: &Settings) -> Result<(Item, Option<Source>)> {
    let checksum = match new.checksum.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => Some(file::normalize_checksum(c).ok_or(Error::Invalid("the checksum must be MD5 or SHA-256"))?),
        None => None,
    };
    let chosen = new.file_name.filter(|n| !n.trim().is_empty());
    let auto_name = chosen.is_none();
    let dir = new.dir.filter(|d| d.is_absolute());
    let mut item = Item {
        id,
        referer: new.referer.filter(|r| !r.is_empty()),
        user_agent: new.user_agent.filter(|r| !r.is_empty()),
        auto_dir: dir.is_none(),
        dir: dir.unwrap_or_default(),
        auto_name,
        connections: new.connections.map(|c| c.clamp(1, MAX_CONNECTIONS)),
        speed_limit: new.speed_limit,
        checksum,
        route: new.route,
        account: new.account.filter(|a| !a.is_empty()),
        keep: new.keep,
        airlock: new.airlock,
        upload: new.upload.filter(|u| !u.is_empty()),
        incognito: new.incognito,
        tags: clean_tags(&new.tags),
        priority: new.priority,
        cached_only: new.cached_only,
        record: new.record,
        seed_rule: new.seed,
        info: Info { site: logos::host_of(&new.site).unwrap_or_default(), ..Info::default() },
        added_at: now_ms(),
        secrets: new.secrets,
        ..Item::default()
    };

    let mut source = None;
    let suggested;
    if let Some(encoded) = new.source.filter(|s| !s.is_empty()) {
        let bytes = STANDARD.decode(encoded.trim()).ok().filter(|b| b.len() <= MAX_SOURCE);
        let bytes = bytes.ok_or(Error::Invalid("this is not a valid torrent or NZB file"))?;
        let kind = torrent::inspect(&bytes).ok_or(Error::Invalid("this is not a valid torrent or NZB file"))?;
        if kind == SourceKind::Torrent {
            let t = torrent::Torrent::parse(&bytes)?;
            item.url = format!("magnet:?xt=urn:btih:{}", t.hash);
            item.kind = Kind::Torrent;
            describe(&mut item.info, &t);
            suggested = t.name;
            item.files = t.files;
        } else {
            let nzb = usenet::parse(&bytes)?;
            item.kind = Kind::Usenet;
            item.files = usenet::entries(&nzb);
            suggested = nzb.title.or(item.files.first().map(|f| f.path.clone())).unwrap_or_else(|| "usenet".into());
            item.url = format!("nzb:{}", percent_encoding::utf8_percent_encode(&suggested, percent_encoding::NON_ALPHANUMERIC));
        }
        if let Some(select) = &new.select {
            item.files.iter_mut().enumerate().for_each(|(n, f)| f.selected = select.contains(&n));
            if !item.files.iter().any(|f| f.selected) {
                return Err(Error::Invalid("no file is selected"));
            }
        }
        item.total = Some(item.files.iter().filter(|f| f.selected).map(|f| f.size).sum());
        source = Some((kind, bytes));
    } else if new.url.trim().get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:")) {
        item.url = new.url.trim().to_owned();
        item.url.replace_range(..7, "magnet:");
        suggested = torrent::magnet_name(&item.url)?;
        item.kind = Kind::Torrent;
    } else {
        let mut url = http::parse_url(&new.url)?;
        take_userinfo(&mut url, &mut item.secrets);
        url.set_fragment(None);
        if settings.privacy.strip_tracking {
            http::strip_tracking(&mut url);
        }
        item.video = new.video;
        item.info.site = logos::host_of(url.as_str()).unwrap_or_default();
        item.kind = if item.video.is_some() {
            Kind::Video
        } else if url.path().to_ascii_lowercase().ends_with(".m3u8") {
            Kind::Hls
        } else {
            Kind::Http
        };
        suggested = file::name_from_url(&url).unwrap_or_else(|| url.host_str().unwrap_or("").into());
        item.url = url.into();
    }
    item.file_name = file::sanitize(&chosen.unwrap_or(suggested));

    // Holds for cloud providers as well: it is the same kind of source.
    if item.kind.is_p2p() && !settings.consented() {
        return Err(Error::Consent);
    }
    if let Some(id) = &item.account {
        let (kind, keep, airlock) = (item.kind, item.keep, item.airlock);
        let choice: Vec<_> = settings
            .accounts
            .iter()
            .filter(|a| *id == providers::AUTO_ACCOUNT || a.id == *id)
            .map(|a| providers::provider(&a.provider))
            .collect::<Result<_>>()?;
        if choice.is_empty() {
            return Err(Error::NotFound);
        }
        if !choice.iter().any(|p| p.takes(kind, keep, airlock)) {
            return Err(Error::Invalid("this provider does not support that"));
        }
        // Without `keep`, services that open links directly save the detour.
        // With cached-only nothing may be handed over unasked.
        let links = *id != providers::AUTO_ACCOUNT && choice.iter().all(|p| p.links);
        if kind.is_p2p() || keep || !links {
            item.kind = Kind::Remote;
        }
    }
    Ok((item, source))
}
