use crate::{
    file, hls,
    http::{self, Meta, Spec},
    job::{self, Ctx, Live},
    limiter::Limiter,
    model::*,
    schedule,
    store::{State, Store},
    Error, Result,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{atomic::Ordering::Relaxed, Arc, Mutex, MutexGuard, Weak},
    time::{Duration, Instant},
};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

const TICK: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Default, Deserialize)]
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
    #[serde(flatten)]
    pub secrets: Secrets,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub file_name: String,
    pub total: Option<u64>,
    pub resumable: bool,
    pub kind: Kind,
    pub category: String,
    pub dir: PathBuf,
    /// An existing entry for the same address.
    pub duplicate: Option<Id>,
}

struct Running {
    live: Arc<Live>,
    cancel: CancellationToken,
    /// Status to fall back to when the job is cancelled.
    on_cancel: Status,
    last: (Instant, u64),
    speed: f64,
}

struct Inner {
    items: Vec<Item>,
    queues: Vec<Queue>,
    settings: Settings,
    running: HashMap<Id, Running>,
    in_window: HashMap<String, bool>,
    client: reqwest::Client,
    dirty: bool,
}

impl Inner {
    fn item(&mut self, id: Id) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }
}

pub struct Engine {
    me: Weak<Engine>,
    /// Lets callers outside the runtime start downloads.
    runtime: tokio::runtime::Handle,
    inner: Mutex<Inner>,
    events: broadcast::Sender<Event>,
    limiter: Arc<Limiter>,
    store: Store,
    saving: tokio::sync::Mutex<()>,
    /// Signalled whenever a job has ended and its files are closed.
    idle: tokio::sync::Notify,
}

impl Engine {
    /// Loads the saved state and starts working. Must be called inside a
    /// Tokio runtime.
    pub fn start(state_file: PathBuf, default_dir: PathBuf) -> Result<Arc<Self>> {
        let store = Store::new(state_file);
        let State { mut settings, mut queues, mut items } = store.load();
        if settings.download_dir.as_os_str().is_empty() {
            settings.download_dir = default_dir;
        }
        if !queues.iter().any(|q| q.id == MAIN_QUEUE) {
            queues.insert(0, Queue::default());
        }
        for i in items.iter_mut().filter(|i| i.status == Status::Active) {
            i.status = Status::Queued;
        }
        // A broken proxy setting must not keep the app from starting.
        let client = http::build_client(&settings).or_else(|_| http::build_client(&Settings::default()))?;
        let engine = Arc::new_cyclic(|me| Self {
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
                dirty: true,
            }),
            events: broadcast::channel(4096).0,
            store,
            saving: tokio::sync::Mutex::new(()),
            idle: tokio::sync::Notify::new(),
        });
        engine.check_schedules();
        engine.pump();
        tokio::spawn(Self::tick_loop(Arc::downgrade(&engine)));
        Ok(engine)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, e: Event) {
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

    /// Asks the server what is behind an address without downloading it.
    pub async fn probe(&self, new: &NewDownload) -> Result<Probe> {
        let item = make_item(new.clone(), 0)?;
        let (client, spec) = {
            let i = self.lock();
            (i.client.clone(), Spec::new(&item, &i.settings)?)
        };
        let resp = http::open_start(&client, &spec).await?;
        let meta = Meta::read(&resp, &spec.url);
        drop(resp);
        let i = self.lock();
        let name = if meta.hls { hls::output_name(&meta.name) } else { meta.name };
        let category = i.settings.category_of(&name).to_owned();
        Ok(Probe {
            total: meta.total.filter(|_| !meta.hls),
            resumable: meta.resumable || meta.hls,
            kind: if meta.hls { Kind::Hls } else { Kind::Http },
            dir: i.settings.dir_for(&category),
            category,
            file_name: name,
            duplicate: i.items.iter().find(|x| x.url == item.url).map(|x| x.id),
        })
    }

    /// Adds downloads in one go; invalid entries are rejected as a whole.
    pub fn add(&self, new: Vec<NewDownload>, start: bool) -> Result<Vec<Id>> {
        let mut i = self.lock();
        let first = i.items.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        let mut made = Vec::with_capacity(new.len());
        for (id, n) in (first..).zip(new) {
            let mut item = make_item(n, id)?;
            if !i.queues.iter().any(|q| q.id == item.queue) {
                item.queue = MAIN_QUEUE.into();
            }
            item.category = i.settings.category_of(&item.file_name).to_owned();
            if item.auto_dir {
                item.dir = i.settings.dir_for(&item.category);
            }
            item.status = if start { Status::Queued } else { Status::Paused };
            made.push(item);
        }
        let ids = made.iter().map(|x| x.id).collect();
        made.iter().for_each(|x| self.emit_item(x));
        i.items.extend(made);
        i.dirty = true;
        drop(i);
        self.pump();
        Ok(ids)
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
                let _ = std::fs::remove_file(item.part_path());
                item.reset();
                item.status = Status::Paused;
            }
        }
        drop(i);
        self.resume(ids);
    }

    /// Removes entries. Partial files always go, finished files only on request
    /// and then into the recycle bin.
    pub async fn remove(&self, ids: &[Id], delete_files: bool) -> Result<()> {
        self.stop_and_wait(ids).await;
        let gone: Vec<Item> = {
            let mut i = self.lock();
            let (gone, keep) = std::mem::take(&mut i.items).into_iter().partition(|x| ids.contains(&x.id));
            i.items = keep;
            i.dirty = true;
            gone
        };
        gone.iter().for_each(|x| self.emit(Event::Removed(x.id)));
        tokio::task::spawn_blocking(move || {
            for item in gone {
                if item.status != Status::Completed {
                    let _ = std::fs::remove_file(item.part_path());
                } else if delete_files && item.path().is_file() {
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
        take_userinfo(&mut parsed, &mut item.secrets);
        item.url = parsed.into();
        // Validators differ between mirrors; the size is still checked.
        item.etag = None;
        item.last_modified = None;
        self.emit_item(item);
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
        s.retries = s.retries.min(100);
        if !s.download_dir.is_absolute() {
            return Err(Error::Invalid("the download folder must be an absolute path"));
        }
        let client = http::build_client(&s)?;
        let mut i = self.lock();
        if (s.proxy_mode, &s.proxy_url) != (i.settings.proxy_mode, &i.settings.proxy_url) {
            i.client = client;
        }
        self.limiter.set_rate(s.effective_limit());
        i.settings = s.clone();
        i.dirty = true;
        drop(i);
        self.emit(Event::Settings(Box::new(s)));
        self.pump();
        Ok(())
    }

    // ---- scheduling -------------------------------------------------------

    /// Starts waiting downloads as long as there are free slots.
    fn pump(&self) {
        let mut i = self.lock();
        while i.running.len() < i.settings.max_active {
            let mut busy: HashMap<&str, usize> = HashMap::new();
            for x in i.items.iter().filter(|x| i.running.contains_key(&x.id)) {
                *busy.entry(&x.queue).or_default() += 1;
            }
            let allowed = |x: &Item| {
                x.forced
                    || i.queues
                        .iter()
                        .any(|q| q.id == x.queue && q.running && busy.get(q.id.as_str()).copied().unwrap_or(0) < q.max_active)
            };
            let waiting = |x: &&Item| x.status == Status::Queued && !i.running.contains_key(&x.id);
            let next = i
                .items
                .iter()
                .filter(waiting)
                .filter(|x| allowed(x))
                .max_by_key(|x| (x.forced, std::cmp::Reverse(i.items.iter().position(|y| y.id == x.id))));
            let Some(id) = next.map(|x| x.id) else { return };
            self.launch(&mut i, id);
        }
    }

    fn launch(&self, i: &mut Inner, id: Id) {
        let settings = i.settings.clone();
        let client = i.client.clone();
        let Some(item) = i.item(id) else { return };
        let started = item.hls_done > 0 || (!item.segments.is_empty() && item.resumable == Some(true));
        if !(started && item.part_path().is_file()) {
            // Without usable data a leftover partial file only blocks the name.
            if started {
                let _ = std::fs::remove_file(item.part_path());
            }
            item.reset();
        }
        item.status = Status::Active;
        item.error = None;
        let snapshot = item.clone();
        self.emit_item(item);
        i.dirty = true;

        let spec = match Spec::new(&snapshot, &settings) {
            Ok(s) => s,
            Err(e) => return self.settle(i, id, Err(e)),
        };
        let live = Arc::new(Live::new(snapshot.speed_limit));
        let cancel = CancellationToken::new();
        i.running.insert(
            id,
            Running {
                live: live.clone(),
                cancel: cancel.clone(),
                on_cancel: Status::Paused,
                last: (Instant::now(), 0),
                speed: 0.0,
            },
        );
        let meta_engine = self.me.clone();
        let ctx = Ctx {
            client,
            spec,
            global: self.limiter.clone(),
            live,
            cancel,
            connections: snapshot.connections.unwrap_or(settings.connections),
            retries: settings.retries,
            on_meta: Box::new(move |m| meta_engine.upgrade().ok_or(Error::Cancelled)?.apply_meta(id, m)),
        };
        let engine = self.me.clone();
        self.runtime.spawn(async move {
            // The extra task turns a panic into a failed download.
            let result = tokio::spawn(job::run(ctx, snapshot)).await.unwrap_or_else(|e| Err(std::io::Error::other(e).into()));
            if let Some(engine) = engine.upgrade() {
                engine.settle(&mut engine.lock(), id, result);
                engine.idle.notify_waiters();
                engine.pump();
            }
        });
    }

    /// Stores what the first response revealed and fixes the final file name.
    fn apply_meta(&self, id: Id, m: &Meta) -> Result<PathBuf> {
        let mut i = self.lock();
        let settings = i.settings.clone();
        // Names of running downloads whose partial file may not exist yet.
        let taken: Vec<PathBuf> =
            i.items.iter().filter(|x| x.id != id && !x.auto_name && x.status == Status::Active).map(Item::path).collect();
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
        std::fs::create_dir_all(&item.dir)?;
        item.file_name = file::unique_name(&item.dir, &name, |p| taken.iter().any(|t| t == p));
        item.auto_name = false;
        item.auto_dir = false;
        item.total = m.total.filter(|_| !m.hls);
        item.resumable = Some(m.resumable || m.hls);
        item.etag = m.etag.clone();
        item.last_modified = m.last_modified.clone();
        let part = item.part_path();
        self.emit_item(item);
        i.dirty = true;
        Ok(part)
    }

    /// Records the outcome of a job.
    fn settle(&self, i: &mut Inner, id: Id, result: Result<PathBuf>) {
        let running = i.running.remove(&id);
        let on_cancel = running.as_ref().map_or(Status::Paused, |r| r.on_cancel);
        i.dirty = true;
        let Some(item) = i.item(id) else { return };
        if let Some(r) = &running {
            store_progress(item, &r.live);
        }
        match result {
            Ok(path) => {
                item.file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                item.downloaded = path.metadata().map_or(item.downloaded, |m| m.len());
                item.total = Some(item.downloaded);
                item.segments.clear();
                item.completed_at = Some(now_ms());
                item.status = Status::Completed;
            }
            Err(Error::Cancelled) => item.status = on_cancel,
            Err(e) => {
                item.error = Some(Failure { code: e.code().into(), message: e.to_string() });
                item.status = Status::Failed;
            }
        }
        if item.status != Status::Queued {
            item.forced = false;
        }
        let (status, queue) = (item.status, item.queue.clone());
        self.emit_item(item);
        if matches!(status, Status::Completed | Status::Failed) {
            self.emit(Event::Finished { id, ok: status == Status::Completed });
            let pending = i.items.iter().any(|x| x.queue == queue && matches!(x.status, Status::Queued | Status::Active));
            let action = i.queues.iter().find(|q| q.id == queue).map_or(FinishAction::None, |q| q.on_finish);
            if !pending && action != FinishAction::None {
                self.emit(Event::QueueDone { queue, action });
            }
        }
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
        let mut timer = tokio::time::interval(TICK);
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        for n in 0u64.. {
            timer.tick().await;
            let Some(e) = engine.upgrade() else { return };
            e.report_progress();
            if n % 4 == 0 {
                e.check_schedules();
            }
            if n % 8 == 7 {
                let _ = e.save(false).await;
            }
        }
    }

    fn report_progress(&self) {
        let mut guard = self.lock();
        let i = &mut *guard;
        if i.running.is_empty() {
            return;
        }
        let mut out = Vec::with_capacity(i.running.len());
        for (id, r) in &mut i.running {
            let Some(item) = i.items.iter_mut().find(|x| x.id == *id) else { continue };
            store_progress(item, &r.live);
            let (now, bytes) = (Instant::now(), r.live.received.load(Relaxed));
            let secs = now.duration_since(r.last.0).as_secs_f64().max(0.001);
            let current = (bytes - r.last.1) as f64 / secs;
            // Exponential average with a time constant of about one second.
            r.speed += (current - r.speed) * (1.0 - (-secs).exp());
            r.last = (now, bytes);
            let hls = item.kind == Kind::Hls;
            let total = if hls { Some(r.live.estimate.load(Relaxed)).filter(|&t| t > 0) } else { item.total };
            out.push(Progress {
                id: *id,
                downloaded: item.downloaded,
                total,
                speed: r.speed as u64,
                connections: r.live.connections.load(Relaxed),
                segments: item.segments.clone(),
            });
        }
        i.dirty = true;
        self.emit(Event::Progress(out));
    }

    async fn save(&self, force: bool) -> Result<()> {
        let _order = self.saving.lock().await;
        let state = {
            let mut i = self.lock();
            if !std::mem::take(&mut i.dirty) && !force {
                return Ok(());
            }
            State { settings: i.settings.clone(), queues: i.queues.clone(), items: i.items.clone() }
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
        }
        self.save(true).await
    }
}

fn store_progress(item: &mut Item, live: &Live) {
    if item.kind == Kind::Hls {
        item.hls_done = live.hls_done.load(Relaxed);
        item.downloaded = live.written.load(Relaxed);
        return;
    }
    let table = live.table.lock().unwrap();
    let segments = table.snapshot();
    // Empty until the server has answered.
    if !segments.is_empty() {
        item.downloaded = table.downloaded();
        // An unknown length cannot be resumed, so there is nothing to keep.
        item.segments = if item.total.is_some() { segments } else { Vec::new() };
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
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

fn make_item(new: NewDownload, id: Id) -> Result<Item> {
    let mut url = http::parse_url(&new.url)?;
    let mut secrets = new.secrets;
    take_userinfo(&mut url, &mut secrets);
    url.set_fragment(None);
    let checksum = match new.checksum.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => Some(file::normalize_checksum(c).ok_or(Error::Invalid("the checksum must be MD5 or SHA-256"))?),
        None => None,
    };
    let chosen = new.file_name.filter(|n| !n.trim().is_empty());
    let auto_name = chosen.is_none();
    let file_name =
        file::sanitize(&chosen.or_else(|| file::name_from_url(&url)).unwrap_or_else(|| url.host_str().unwrap_or("").into()));
    let is_hls = url.path().to_ascii_lowercase().ends_with(".m3u8");
    let dir = new.dir.filter(|d| d.is_absolute());
    Ok(Item {
        id,
        url: url.into(),
        referer: new.referer.filter(|r| !r.is_empty()),
        user_agent: new.user_agent.filter(|r| !r.is_empty()),
        auto_dir: dir.is_none(),
        dir: dir.unwrap_or_default(),
        file_name,
        auto_name,
        queue: new.queue.unwrap_or_else(|| MAIN_QUEUE.into()),
        kind: if is_hls { Kind::Hls } else { Kind::Http },
        connections: new.connections.map(|c| c.clamp(1, MAX_CONNECTIONS)),
        speed_limit: new.speed_limit,
        checksum,
        added_at: now_ms(),
        secrets,
        ..Item::default()
    })
}
