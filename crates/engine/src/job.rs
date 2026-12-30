use crate::{
    adaptive::Controller,
    archive, bundle, file, hls,
    http::{self, Meta, Range, Spec},
    limiter::Limiter,
    model::{AfterAction, Id, Item, Kind, Report, Route, ScanState, Settings, Stage},
    net::Router,
    providers, scan,
    segments::SegmentTable,
    storage,
    stream::Upstream,
    torrent, usenet, video, Engine, Error, Remains, Result,
};
use reqwest::{Client, Response};
use std::{
    fs::File,
    future::Future,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::Url;

const WRITE_BUFFER: usize = 256 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_millis(400);
/// How often the number of connections is reconsidered.
const ADAPT_INTERVAL: Duration = Duration::from_millis(1500);

/// State shared between a running job and the engine.
pub struct Live {
    pub table: Mutex<SegmentTable>,
    /// Bytes that came in over the network, for speed measurement.
    pub received: AtomicU64,
    pub connections: AtomicU32,
    /// How many connections there should be.
    pub target: AtomicU32,
    /// Upper bound while the focus mode is on, 0 is none.
    pub cap: AtomicU32,
    /// The server has turned a connection away.
    pub refused: AtomicBool,
    /// Connections that were worth it, for the next download from there.
    pub useful: AtomicU32,
    /// Milliseconds until the server answered.
    pub latency: AtomicU32,
    pub limiter: Limiter,
    /// Ends a recording and keeps what there is.
    pub finish: AtomicBool,
    /// Picture and sound are still in separate files.
    pub split: AtomicBool,
    /// Part of the global limit, so that no download starves the others.
    pub fair: Limiter,
    /// Limits shared with others, of the queue or the site.
    pub extra: Mutex<Vec<Arc<Limiter>>>,
    /// HLS only: bytes on disk, finished media segments, estimated size.
    pub written: AtomicU64,
    pub hls_done: AtomicUsize,
    pub estimate: AtomicU64,
    /// Share of the global limit for transfers that limit themselves.
    pub share: AtomicU64,
    pub uploaded: AtomicU64,
    /// Speed a cloud provider reports for its own download.
    pub remote_speed: AtomicU64,
    /// Progress per file of a bundle.
    pub files: Mutex<Vec<u64>>,
    stage: Mutex<(Stage, Option<u8>)>,
    /// The running torrent, for its peers and for playing from it.
    pub torrent: Mutex<Option<Arc<librqbit::ManagedTorrent>>>,
    /// How the running download reaches its server.
    pub origin: Mutex<Option<Arc<Upstream>>>,
    /// The job has ended, whoever reads along can stop.
    pub over: AtomicBool,
}

impl Live {
    pub fn new(limit: u64) -> Self {
        Self {
            table: Mutex::default(),
            received: AtomicU64::new(0),
            connections: AtomicU32::new(0),
            target: AtomicU32::new(0),
            cap: AtomicU32::new(0),
            refused: AtomicBool::new(false),
            useful: AtomicU32::new(0),
            latency: AtomicU32::new(0),
            limiter: Limiter::new(limit),
            finish: AtomicBool::new(false),
            split: AtomicBool::new(false),
            fair: Limiter::new(0),
            extra: Mutex::default(),
            written: AtomicU64::new(0),
            hls_done: AtomicUsize::new(0),
            estimate: AtomicU64::new(0),
            share: AtomicU64::new(0),
            uploaded: AtomicU64::new(0),
            remote_speed: AtomicU64::new(0),
            files: Mutex::default(),
            stage: Mutex::default(),
            torrent: Mutex::default(),
            origin: Mutex::default(),
            over: AtomicBool::new(false),
        }
    }

    pub fn set_stage(&self, stage: Stage) {
        let mut s = self.stage.lock().unwrap();
        if s.0 != stage {
            *s = (stage, None);
        }
    }

    pub fn set_percent(&self, percent: Option<u8>) {
        self.stage.lock().unwrap().1 = percent;
    }

    pub fn stage(&self) -> (Stage, Option<u8>) {
        *self.stage.lock().unwrap()
    }

    /// The tighter of the own and the global limit, 0 is unlimited.
    pub fn allowance(&self) -> u64 {
        let extra = self.extra.lock().unwrap();
        let shared = extra.iter().map(|l| l.rate());
        [self.limiter.rate(), self.share.load(Relaxed)].into_iter().chain(shared).filter(|&r| r > 0).min().unwrap_or(0)
    }

    /// Waits until `n` bytes fit every limit that applies.
    async fn acquire(&self, global: &Limiter, n: usize) {
        self.received.fetch_add(n as u64, Relaxed);
        global.acquire(n).await;
        let extra = self.extra.lock().unwrap().clone();
        for limiter in extra {
            limiter.acquire(n).await;
        }
        self.limiter.acquire(n).await;
        self.fair.acquire(n).await;
    }

    /// Connections that may be open right now.
    fn wanted(&self) -> u32 {
        let (target, cap) = (self.target.load(Relaxed).max(1), self.cap.load(Relaxed));
        if cap == 0 {
            target
        } else {
            target.min(cap)
        }
    }

    /// Gives up a connection if there are more than there should be.
    fn retire(&self) -> bool {
        let wanted = self.wanted();
        self.connections.try_update(Relaxed, Relaxed, |n| (n > wanted).then(|| n - 1)).is_ok()
    }
}

/// Called once the server has answered; returns the partial file to write to.
pub type OnMeta = Box<dyn Fn(&Meta) -> Result<PathBuf> + Send + Sync>;

pub struct Ctx {
    pub client: Client,
    pub spec: Spec,
    /// Name that is better than what the server would tell.
    pub name: Option<String>,
    pub global: Arc<Limiter>,
    pub live: Arc<Live>,
    pub cancel: CancellationToken,
    /// The number to use, or the most to use if it is chosen automatically.
    pub connections: u32,
    pub auto: bool,
    /// What worked for this server before.
    pub known: Option<u32>,
    pub retries: u32,
    pub on_meta: OnMeta,
    pub settings: Arc<Settings>,
    pub net: Arc<Router>,
    pub route: Route,
    /// Folder for torrent and NZB files of unfinished downloads.
    pub sources: PathBuf,
    /// Folder for optional helper programs.
    pub components: PathBuf,
    pub engine: Weak<Engine>,
}

/// The part of [`Ctx`] that worker tasks can own.
pub struct Light {
    pub net: Arc<Router>,
    pub route: Route,
    pub live: Arc<Live>,
    pub global: Arc<Limiter>,
    pub retries: u32,
}

impl Light {
    pub async fn throttle(&self, n: usize) {
        self.live.acquire(&self.global, n).await;
    }
}

impl Ctx {
    pub fn clone_light(&self) -> Arc<Light> {
        Arc::new(Light {
            net: self.net.clone(),
            route: self.route,
            live: self.live.clone(),
            global: self.global.clone(),
            retries: self.retries,
        })
    }

    pub fn engine(&self) -> Result<Arc<Engine>> {
        self.engine.upgrade().ok_or(Error::Cancelled)
    }

    /// Fixes the name of the file and remembers it before the file exists.
    pub async fn reserve(&self, meta: &Meta) -> Result<PathBuf> {
        let part = (self.on_meta)(meta)?;
        if let Ok(engine) = self.engine() {
            let _ = engine.save(false).await;
        }
        Ok(part)
    }

    pub fn source_path(&self, id: Id, kind: &str) -> PathBuf {
        self.sources.join(format!("{id}.{kind}"))
    }

    pub fn write_source(&self, id: Id, kind: &str, data: &[u8]) -> Result<()> {
        std::fs::create_dir_all(&self.sources)?;
        Ok(std::fs::write(self.source_path(id, kind), data)?)
    }

    pub async fn cancellable<T>(&self, f: impl Future<Output = T>) -> Result<T> {
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err(Error::Cancelled),
            v = f => Ok(v),
        }
    }

    /// Exponential backoff with a little jitter: 0.5 s, 1 s, 2 s ... 30 s.
    pub async fn backoff(&self, attempt: u32) -> Result<()> {
        let base = 500u64 << attempt.saturating_sub(1).min(6);
        let jitter = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| u64::from(d.subsec_nanos()) % 250);
        self.cancellable(tokio::time::sleep(Duration::from_millis(base.min(30_000) + jitter))).await
    }

    /// Repeats `f` until it succeeds, fails for good or the retries run out.
    pub async fn retry<T, F: Future<Output = Result<T>>>(&self, f: impl Fn() -> F) -> Result<T> {
        let mut attempt = 0;
        loop {
            match self.cancellable(f()).await? {
                Err(e) if e.is_transient() && attempt < self.retries => {
                    attempt += 1;
                    self.backoff(attempt).await?;
                }
                other => return other,
            }
        }
    }

    pub async fn throttle(&self, n: usize) -> Result<()> {
        self.cancellable(self.live.acquire(&self.global, n)).await
    }

    /// For transfers that do not adapt: the fixed number, or a sensible one.
    pub fn fixed_connections(&self) -> u32 {
        let n = if self.auto { self.connections.min(self.known.unwrap_or(8)) } else { self.connections };
        match self.live.cap.load(Relaxed) {
            0 => n.max(1),
            cap => n.clamp(1, cap),
        }
    }
}

/// What a finished job leaves behind.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Missing if everything stays at a provider.
    pub path: Option<PathBuf>,
    pub scan: Option<ScanState>,
    pub report: Option<Report>,
    /// The local copy was removed after the upload.
    pub moved: bool,
    /// The download is fine, but the copy to the cloud storage failed.
    pub problem: Option<Error>,
}

/// Runs a download to completion, including everything that follows it.
pub async fn run(mut ctx: Ctx, item: Item) -> Result<Outcome> {
    if item.completed_at.is_some() && item.unpack {
        let mut out = Outcome { scan: item.scan, report: item.report.clone(), ..Outcome::default() };
        let category = category(&ctx.settings, &item, &item.path());
        out.path = Some(unpack(&ctx, &item, &category, item.path(), &mut out).await);
        return Ok(out);
    }
    if item.completed_at.is_some() {
        // Only the copy to a cloud storage is missing.
        let mut out = Outcome { scan: item.scan, report: item.report.clone(), ..Outcome::default() };
        send(&ctx, item.upload.as_deref(), &item.path(), &mut out).await;
        out.path = Some(item.path());
        return Ok(out);
    }
    let part = match item.kind {
        Kind::Remote => return providers::run(&ctx, &item).await.map(|()| Outcome::default()),
        Kind::Torrent => torrent::run(&ctx, &item).await?,
        Kind::Usenet => usenet::run(&ctx, &item).await?,
        Kind::Video => video::run(&ctx, &item).await?,
        Kind::Http | Kind::Hls => {
            let _tor = (ctx.route == Route::Tor).then(|| ctx.net.tor.lease());
            prepare(&mut ctx, &item).await?;
            let ctx = Arc::new(ctx);
            let part = if item.kind == Kind::Hls { hls::run(&ctx, &item, None).await? } else { run_http(&ctx, &item).await? };
            return finish(&ctx, &item, part).await;
        }
    };
    finish(&ctx, &item, part).await
}

/// Finds the way to the file: opens the route and, for files at a provider,
/// asks for a fresh address.
async fn prepare(ctx: &mut Ctx, item: &Item) -> Result<()> {
    let engine = ctx.engine()?;
    if ctx.route != Route::Direct {
        ctx.live.set_stage(Stage::Connecting);
        let isolate = format!("h{}", item.id);
        ctx.client = ctx.retry(|| engine.client_for(ctx.route, &isolate)).await?;
    }
    let mut item = item.clone();
    let resolved = if let Some(o) = &item.origin {
        ctx.live.set_stage(Stage::Connecting);
        let api = engine.provider_api(&o.account).await?;
        Some(ctx.retry(|| api.link(&o.reference)).await?)
    } else if let Some(account) = engine.unlocking_account(&item).await {
        ctx.live.set_stage(Stage::Connecting);
        let api = engine.provider_api(&account).await?;
        Some(ctx.retry(|| api.unlock(&item.url, &item.secrets.password)).await?)
    } else {
        None
    };
    if let Some(direct) = resolved {
        // What belongs to the original address must not reach the new one.
        item.url = direct.url.into();
        item.secrets = Default::default();
        item.referer = None;
        ctx.name = direct.name;
    }
    ctx.spec = Spec::new(&item, &ctx.settings)?;
    ctx.live.set_stage(Stage::Transfer);
    Ok(())
}

async fn finish(ctx: &Ctx, item: &Item, part: PathBuf) -> Result<Outcome> {
    if let Some(sum) = item.checksum.as_ref().filter(|_| part.is_file()) {
        ctx.live.set_stage(Stage::Verifying);
        file::verify_checksum(part.clone(), sum.clone()).await?;
    }
    // Name and type may have changed since the start.
    let item = ctx.engine()?.item(item.id)?;
    let category = category(&ctx.settings, &item, &part);
    let mut out = Outcome::default();
    if ctx.settings.scans(&category) {
        // Before the file gets its final name, so nothing opens it early.
        ctx.live.set_stage(Stage::Scanning);
        let state = ctx.cancellable(scan::scan(&part)).await?;
        out.scan = Some(state);
        if state == ScanState::Threat {
            return Err(Error::Threat(remove_infected(&part).await));
        }
        // A scanner watching in the background may have been faster.
        if state == ScanState::Unknown && gone(&part) {
            return Err(Error::Invalid("the file disappeared during the virus check, an antivirus program may have removed it"));
        }
        if !item.incognito {
            out.report = second_opinion(ctx, &part).await?;
        }
    }
    let mut path = if part.is_dir() { bundle::finalize(&part)? } else { finalize(&part)? };
    let rule = ctx.settings.category(&category);
    if rule.is_some_and(|c| c.after == AfterAction::Extract) && archive::is_first_volume(&path) {
        path = unpack(ctx, &item, &category, path, &mut out).await;
    }
    let target = item.upload.as_deref().or(rule.and_then(|c| c.upload.as_deref()));
    // Nothing is passed on that a scanner has just objected to.
    if out.scan != Some(ScanState::Threat) {
        send(ctx, target, &path, &mut out).await;
    }
    out.path = Some(path);
    Ok(out)
}

/// Unpacks an archive next to it, scans what came out and, if the type says
/// so, moves the archive to the recycle bin. Trouble here does not undo the
/// download. Returns what stands for the download afterwards: the archive, or
/// its contents if it is gone.
async fn unpack(ctx: &Ctx, item: &Item, category: &str, path: PathBuf, out: &mut Outcome) -> PathBuf {
    ctx.live.set_stage(Stage::Extracting);
    let (Some(tool), Some(dir)) = (archive::find(&ctx.components), path.parent()) else {
        out.problem = Some(Error::Missing("7zip"));
        return path;
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let into = match claim_folder(dir, &stem) {
        Ok(into) => into,
        Err(e) => {
            out.problem = Some(Error::Io(e));
            return path;
        }
    };
    let password = Some(item.secrets.password.as_str()).filter(|p| !p.is_empty());
    let limits = &ctx.settings.extract_limits;
    let done = ctx.cancellable(archive::extract(&tool, &path, &into, password, limits, &ctx.live)).await;
    if let Err(e) = done.and_then(|r| r) {
        // Half an archive is no use and only takes space.
        let _ = std::fs::remove_dir_all(&into);
        out.problem = Some(e);
        return path;
    }
    // What was inside could not be looked at before.
    if ctx.settings.scan != crate::ScanMode::Off {
        ctx.live.set_stage(Stage::Scanning);
        let found = ctx.cancellable(scan::scan(&into)).await;
        if !judge_unpacked(&path, &into, found, out).await {
            return path;
        }
    }
    // Only single files: the other volumes of a split archive stay.
    let remove = ctx.settings.category(category).is_some_and(|c| c.remove_archive) && !archive::is_split(&path);
    if remove && trash::delete(&path).is_ok() {
        return into;
    }
    path
}

/// Acts on the scan of what came out of an archive and says whether it stays.
/// What the scanner objects to, or was stopped from checking, does not. Without
/// a working scanner the files stay, like any download, but no longer count as
/// checked.
async fn judge_unpacked(archive: &Path, into: &Path, found: Result<ScanState>, out: &mut Outcome) -> bool {
    match found {
        Ok(ScanState::Clean) => true,
        Ok(ScanState::Unknown) => {
            if out.scan.is_some() {
                out.scan = Some(ScanState::Unknown);
            }
            true
        }
        Ok(ScanState::Threat) => {
            out.scan = Some(ScanState::Threat);
            let remains = match discard(into).await {
                false => Remains::Unpacked,
                true if gone(archive) => Remains::Removed,
                true => Remains::Archive,
            };
            out.problem = Some(Error::Threat(remains));
            false
        }
        Err(e) => {
            out.scan = Some(ScanState::Unknown);
            out.problem = Some(if discard(into).await { e } else { Error::Invalid(UNCHECKED_LEFT) });
            false
        }
    }
}

const UNCHECKED_LEFT: &str =
    "the unpacked files were not checked for viruses and could not be deleted, delete their folder yourself";

/// Gets rid of a download the scanner has objected to, and tells how that went.
async fn remove_infected(part: &Path) -> Remains {
    if gone(part) {
        Remains::Removed
    } else if discard(part).await {
        Remains::Deleted
    } else {
        Remains::Left
    }
}

/// Whether nothing is there anymore. Being refused a look does not count.
fn gone(path: &Path) -> bool {
    path.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// Makes a new folder for the contents of an archive. Only a folder made here
/// may be deleted again, never one that another download or the user has.
fn claim_folder(dir: &Path, stem: &str) -> std::io::Result<PathBuf> {
    for _ in 0..100 {
        let into = dir.join(file::unique_name(dir, stem, |_| false));
        match std::fs::create_dir(&into) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| into),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Deletes a file or folder that must not stay, without following links out of
/// it. A scanner or the unpacker may hold it for a moment. Says whether it is
/// gone.
async fn discard(path: &Path) -> bool {
    for attempt in 1..=5 {
        if gone(path) {
            return true;
        }
        let folder = path.symlink_metadata().is_ok_and(|m| m.is_dir());
        let done = if folder { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        if done.is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200 * attempt)).await;
    }
    gone(path)
}

/// Asks VirusTotal, for bundles about the files that could do harm. Without an
/// answer the download is not held up.
async fn second_opinion(ctx: &Ctx, part: &Path) -> Result<Option<Report>> {
    let Some(checker) = ctx.engine()?.checker(ctx.route).await else { return Ok(None) };
    let mut files = Vec::new();
    bundle::walk(part, &mut files)?;
    if part.is_dir() {
        files.retain(|f| ctx.settings.scans(ctx.settings.category_of(&f.to_string_lossy())));
        files.sort_by_key(|f| (crate::risk(&f.to_string_lossy()).is_none(), f.metadata().map_or(0, |m| m.len())));
        files.truncate(3);
    }
    let mut worst: Option<Report> = None;
    for f in files {
        if let Ok(Some(r)) = ctx.cancellable(checker.check(&f)).await? {
            if worst.as_ref().is_none_or(|w| r.flagged > w.flagged) {
                worst = Some(r);
            }
        }
    }
    Ok(worst)
}

/// Copies the result to a cloud storage. Trouble there does not undo the
/// download.
async fn send(ctx: &Ctx, target: Option<&str>, path: &Path, out: &mut Outcome) {
    let Some(dest) = target.and_then(|id| ctx.settings.destinations.iter().find(|d| d.id == id)) else { return };
    ctx.live.set_stage(Stage::Uploading);
    // Tried again after a pause: copying the same file twice does no harm.
    let mut attempt = 0;
    loop {
        match storage::upload(ctx, dest, path).await {
            Ok(moved) => out.moved = moved,
            Err(e) => {
                // A missing helper does not appear by waiting.
                let again = !matches!(e, Error::Missing(_) | Error::Invalid(_)) && attempt < ctx.retries.min(3);
                attempt += 1;
                if again && ctx.backoff(attempt).await.is_ok() {
                    continue;
                }
                out.problem = Some(e);
            }
        }
        return;
    }
}

/// For a bundle the type of its largest file counts, except that one program
/// is enough to call for a scan.
fn category(settings: &Settings, item: &Item, part: &Path) -> String {
    if !part.is_dir() {
        return item.category.clone();
    }
    let mut files = Vec::new();
    let _ = bundle::walk(part, &mut files);
    let of = |p: &PathBuf| settings.category_of(&p.to_string_lossy()).to_owned();
    if let Some(risky) = files.iter().map(of).find(|c| c != Settings::OTHER && settings.scans(c)) {
        return risky;
    }
    files.iter().max_by_key(|p| p.metadata().map_or(0, |m| m.len())).map_or_else(|| item.category.clone(), of)
}

fn finalize(part: &Path) -> Result<PathBuf> {
    let (dir, name) = (part.parent().unwrap_or(Path::new("")), part.file_stem().unwrap_or_default());
    let mut target = dir.join(name);
    if target.exists() {
        // Something else created the file while we were downloading.
        let taken = target.clone();
        target = dir.join(file::unique_name(dir, &name.to_string_lossy(), |p| p == taken));
    }
    std::fs::rename(part, &target)?;
    file::mark_of_the_web(&target);
    Ok(target)
}

struct Shared {
    ctx: Arc<Ctx>,
    /// Where the first request ended up after redirects.
    url: Url,
    file: Arc<File>,
    total: Option<u64>,
    resumable: bool,
}

async fn run_http(ctx: &Arc<Ctx>, item: &Item) -> Result<PathBuf> {
    let resume = !item.segments.is_empty();
    let first = if resume {
        let mut table = SegmentTable::restore(&item.segments, true);
        let claimed = table.claim();
        *ctx.live.table.lock().unwrap() = table;
        claimed
    } else {
        None
    };

    let asked = Instant::now();
    let (index, resp, total, resumable, part) = if resume {
        let Some(i) = first else { return Ok(item.part_path()) };
        let seg = ctx.live.table.lock().unwrap().get(i);
        let validator = item.etag.as_deref().or(item.last_modified.as_deref());
        let range = Range { start: seg.pos, end: Some(seg.end), if_range: validator };
        let resp = ctx.retry(|| http::get(&ctx.client, &ctx.spec, &ctx.spec.url, Some(range))).await?;
        if http::content_range(&resp) != Some((seg.pos, item.total)) {
            return Err(Error::Changed);
        }
        (i, resp, item.total, true, item.part_path())
    } else {
        let resp = ctx.retry(|| http::open_start(&ctx.client, &ctx.spec)).await?;
        let mut meta = Meta::read(&resp, &ctx.spec.url);
        if let Some(name) = &ctx.name {
            meta.name = name.clone();
        }
        let part = ctx.reserve(&meta).await?;
        if meta.hls {
            return hls::run(ctx, item, Some((resp, part))).await;
        }
        let mut table = SegmentTable::new(meta.total.unwrap_or(u64::MAX), meta.resumable);
        let i = table.claim();
        *ctx.live.table.lock().unwrap() = table;
        let Some(i) = i else {
            file::open_part(&part, None, true)?; // empty file
            return Ok(part);
        };
        (i, resp, meta.total, meta.resumable, part)
    };

    ctx.live.latency.store(asked.elapsed().as_millis().clamp(1, u32::MAX.into()) as u32, Relaxed);
    let file = Arc::new(file::open_part(&part, total, !resume)?);
    if resumable && total.is_some() {
        let origin = Upstream { client: ctx.client.clone(), spec: ctx.spec.clone(), url: resp.url().clone() };
        *ctx.live.origin.lock().unwrap() = Some(Arc::new(origin));
    }
    let shared = Arc::new(Shared { url: resp.url().clone(), ctx: ctx.clone(), file, total, resumable });
    let live = &ctx.live;
    // Only the rest counts when a download is resumed.
    let left = total.map(|t| t.saturating_sub(live.table.lock().unwrap().downloaded()));
    let mut controller = (ctx.auto && resumable && left.is_some()).then(|| Controller::new(left, ctx.connections, ctx.known));
    let target = match &controller {
        Some(c) => c.target(),
        None if resumable => ctx.connections.max(1),
        None => 1,
    };
    live.target.store(target, Relaxed);

    let mut set = JoinSet::new();
    live.connections.store(1, Relaxed);
    set.spawn(worker(shared.clone(), Some((index, resp))));
    fill(&shared, &mut set);
    let mut interval = tokio::time::interval(ADAPT_INTERVAL);
    interval.tick().await;
    let mut measured = (Instant::now(), live.received.load(Relaxed));
    let mut last_error = None;
    loop {
        tokio::select! {
            done = set.join_next() => {
                let Some(done) = done else { break };
                match done.map_err(std::io::Error::other)? {
                    Ok(()) => {}
                    // Disk problems affect everyone, stop right away.
                    Err(e @ (Error::Io(_) | Error::DiskFull)) => {
                        set.shutdown().await;
                        return Err(e);
                    }
                    Err(e) => last_error = Some(e),
                }
            }
            _ = interval.tick(), if !shared.ctx.cancel.is_cancelled() => {
                let (now, bytes) = (Instant::now(), live.received.load(Relaxed));
                let rate = bytes.saturating_sub(measured.1) as f64 / now.duration_since(measured.0).as_secs_f64().max(0.001);
                measured = (now, bytes);
                if let Some(c) = &mut controller {
                    if live.refused.swap(false, Relaxed) {
                        c.throttled(live.connections.load(Relaxed));
                    }
                    let allowance = live.allowance();
                    let limited = (allowance > 0 && rate >= allowance as f64 * 0.8) || live.cap.load(Relaxed) > 0;
                    live.target.store(c.observe(rate, limited), Relaxed);
                }
                if resumable {
                    fill(&shared, &mut set);
                }
            }
        }
    }
    live.useful.store(controller.as_ref().map_or(live.target.load(Relaxed), Controller::target), Relaxed);
    live.connections.store(0, Relaxed);
    if live.table.lock().unwrap().is_done() {
        return Ok(part);
    }
    Err(if shared.ctx.cancel.is_cancelled() { Error::Cancelled } else { last_error.unwrap_or(Error::Incomplete) })
}

/// Opens connections until there are as many as wanted or no work is left.
fn fill(shared: &Arc<Shared>, set: &mut JoinSet<Result<()>>) {
    let live = &shared.ctx.live;
    // An empty set means the download is over, one way or the other.
    while !set.is_empty() && live.connections.load(Relaxed) < live.wanted() && live.table.lock().unwrap().has_work() {
        live.connections.fetch_add(1, Relaxed);
        set.spawn(worker(shared.clone(), None));
    }
}

/// One connection: keeps claiming work until there is none left.
async fn worker(s: Arc<Shared>, mut first: Option<(usize, Response)>) -> Result<()> {
    let live = &s.ctx.live;
    // Leaves only if another worker can finish the job.
    let leave = || live.connections.try_update(Relaxed, Relaxed, |n| (n > 1).then(|| n - 1)).is_ok();
    loop {
        let (i, mut resp) = match first.take() {
            Some((i, r)) => (i, Some(r)),
            None => match live.table.lock().unwrap().claim() {
                Some(i) => (i, None),
                None => {
                    leave();
                    return Ok(());
                }
            },
        };
        let mut attempt = 0;
        loop {
            let before = live.table.lock().unwrap().get(i).pos;
            let e = match transfer(&s, i, resp.take()).await {
                Ok(false) => break,
                // There are more connections than wanted and this one is out.
                Ok(true) => {
                    live.table.lock().unwrap().release(i);
                    return Ok(());
                }
                Err(e) => e,
            };
            let seg = live.table.lock().unwrap().get(i);
            attempt = if seg.pos > before { 1 } else { attempt + 1 };
            let give_up = !e.is_transient() || !s.resumable || attempt > s.ctx.retries;
            let refused = e.is_throttle() && leave();
            if refused {
                live.refused.store(true, Relaxed);
                live.target.store(live.connections.load(Relaxed), Relaxed);
            }
            if matches!(e, Error::Cancelled) || give_up || refused {
                live.table.lock().unwrap().release(i);
                if give_up && !refused {
                    leave();
                }
                return Err(e);
            }
            if let Err(e) = s.ctx.backoff(attempt).await {
                live.table.lock().unwrap().release(i);
                return Err(e);
            }
        }
        live.table.lock().unwrap().release(i);
    }
}

/// Loads one segment. `true` means the connection has been given up in the
/// middle of it.
async fn transfer(s: &Shared, i: usize, resp: Option<Response>) -> Result<bool> {
    let (ctx, table) = (&s.ctx, &s.ctx.live.table);
    let seg = table.lock().unwrap().get(i);
    if seg.remaining() == 0 {
        return Ok(false);
    }
    let mut resp = match resp {
        Some(r) => r,
        None => {
            let range = Range { start: seg.pos, end: Some(seg.end), if_range: None };
            let r = match ctx.cancellable(http::get(&ctx.client, &ctx.spec, &s.url, Some(range))).await? {
                // A redirect target may have been valid only once.
                Err(Error::Status(401 | 403 | 404 | 410)) if s.url != ctx.spec.url => {
                    ctx.cancellable(http::get(&ctx.client, &ctx.spec, &ctx.spec.url, Some(range))).await??
                }
                other => other?,
            };
            if http::content_range(&r) != Some((seg.pos, s.total)) {
                return Err(Error::Changed);
            }
            r
        }
    };

    let mut buf: Vec<u8> = Vec::with_capacity(WRITE_BUFFER + 64 * 1024);
    let mut flushed = Instant::now();
    loop {
        let chunk = match ctx.cancellable(resp.chunk()).await {
            Ok(Ok(chunk)) => chunk,
            Ok(Err(e)) => {
                flush(s, i, &mut buf).await?;
                return Err(e.into());
            }
            Err(e) => {
                flush(s, i, &mut buf).await?;
                return Err(e);
            }
        };
        let Some(chunk) = chunk else {
            flush(s, i, &mut buf).await?;
            let mut t = table.lock().unwrap();
            if s.total.is_none() {
                t.close(i);
            }
            return if t.get(i).remaining() == 0 { Ok(false) } else { Err(Error::Incomplete) };
        };
        let n = chunk.len();
        buf.extend_from_slice(&chunk);
        let left = table.lock().unwrap().get(i).remaining();
        if buf.len() as u64 >= left {
            buf.truncate(left as usize);
            ctx.live.received.fetch_add(n as u64, Relaxed);
            flush(s, i, &mut buf).await?;
            return Ok(false);
        }
        if buf.len() >= WRITE_BUFFER || flushed.elapsed() >= FLUSH_INTERVAL {
            flush(s, i, &mut buf).await?;
            flushed = Instant::now();
        }
        if let Err(e) = ctx.throttle(n).await {
            flush(s, i, &mut buf).await?;
            return Err(e);
        }
        if s.resumable && ctx.live.retire() {
            flush(s, i, &mut buf).await?;
            return Ok(true);
        }
    }
}

/// Writes the buffer at the segment's position and only then records progress,
/// so persisted offsets never claim data that was not written.
async fn flush(s: &Shared, i: usize, buf: &mut Vec<u8>) -> Result<()> {
    if buf.is_empty() {
        return Ok(());
    }
    let offset = s.ctx.live.table.lock().unwrap().get(i).pos;
    let (file, data) = (s.file.clone(), std::mem::take(buf));
    let (data, res) = tokio::task::spawn_blocking(move || {
        let res = file::write_all_at(&file, &data, offset);
        (data, res)
    })
    .await
    .map_err(std::io::Error::other)?;
    res?;
    s.ctx.live.table.lock().unwrap().advance(i, data.len() as u64);
    *buf = data;
    buf.clear();
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::{Engine, NewDownload, ScanMode, Status};
    use std::{
        io::{BufRead, BufReader, Write},
        os::windows::fs::OpenOptionsExt,
    };

    /// Answers every request with the same file.
    fn serve(name: &str, body: Vec<u8>) -> String {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/{name}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut peer in server.incoming().flatten() {
                let mut lines = BufReader::new(peer.try_clone().unwrap()).lines();
                while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = peer.write_all(head.as_bytes()).and_then(|()| peer.write_all(&body));
            }
        });
        address
    }

    /// An engine that scans everything and unpacks archives.
    fn scanning(d: &Path) -> std::sync::Arc<Engine> {
        let engine = Engine::start(d.join("state.json"), d.join("dl")).unwrap();
        let mut settings = engine.settings();
        settings.use_system_proxy = false;
        settings.scan = ScanMode::All;
        let archives = settings.categories.iter_mut().find(|c| c.id == "archive").unwrap();
        archives.after = AfterAction::Extract;
        engine.set_settings(settings).unwrap();
        engine
    }

    async fn ended(engine: &Engine, id: crate::Id) -> Item {
        let start = std::time::Instant::now();
        loop {
            let item = engine.item(id).unwrap();
            if matches!(item.status, Status::Completed | Status::Failed) {
                return item;
            }
            assert!(start.elapsed() < Duration::from_secs(120), "{item:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn fetch(engine: &Engine, name: &str, body: Vec<u8>) -> Item {
        let url = serve(name, body);
        let id = engine.add(vec![NewDownload { url, ..Default::default() }], true).unwrap()[0];
        ended(engine, id).await
    }

    fn code(item: &Item) -> &str {
        item.error.as_ref().map_or("", |e| &e.code)
    }

    #[tokio::test]
    async fn an_infected_download_does_not_stay_behind() {
        let d = tempfile::tempdir().unwrap();
        let engine = scanning(d.path());
        for (name, expected) in [("dd-test-virus.bin", "threatDeleted"), ("dd-test-quarantine.bin", "threatRemoved")] {
            let item = fetch(&engine, name, vec![7; 1000]).await;
            assert_eq!((item.status, code(&item)), (Status::Failed, expected), "{item:?}");
            assert_eq!((item.scan, item.downloaded), (Some(ScanState::Threat), 0), "{item:?}");
            assert!(!item.part_path().exists() && !item.path().exists());
            // Trying again starts over and is judged again.
            engine.resume(&[item.id]);
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(ended(&engine, item.id).await.scan, Some(ScanState::Threat));
            assert!(!item.part_path().exists());
        }
    }

    #[tokio::test]
    async fn a_name_stays_reserved_after_a_detection() {
        let d = tempfile::tempdir().unwrap();
        let engine = scanning(d.path());
        let first = fetch(&engine, "dd-test-virus.bin", vec![7; 1000]).await;
        // Its partial file is gone, but the entry can still be removed or
        // retried, which must never touch another download's data.
        let second = fetch(&engine, "dd-test-virus.bin", vec![7; 1000]).await;
        assert_ne!(first.part_path(), second.part_path());
    }

    #[tokio::test]
    async fn a_download_that_cannot_be_deleted_is_admitted() {
        let d = tempfile::tempdir().unwrap();
        let engine = scanning(d.path());
        let item = fetch(&engine, "dd-test-locked.bin", vec![7; 1000]).await;
        assert_eq!((item.status, code(&item)), (Status::Failed, "threatLeft"), "{item:?}");
        assert!(item.part_path().exists() && !item.path().exists());
        crate::scan::tests::HELD.lock().unwrap().clear();
    }

    #[tokio::test]
    async fn a_failed_scan_is_neither_clean_nor_a_threat() {
        let d = tempfile::tempdir().unwrap();
        let engine = scanning(d.path());
        let item = fetch(&engine, "dd-test-unscannable.bin", vec![7; 1000]).await;
        assert_eq!((item.status, code(&item), item.scan), (Status::Completed, "", Some(ScanState::Unknown)), "{item:?}");
        assert!(item.path().is_file());

        let item = fetch(&engine, "dd-test-vanished.bin", vec![7; 1000]).await;
        assert_eq!((item.status, code(&item)), (Status::Failed, "invalid"), "{item:?}");
        assert_ne!(item.scan, Some(ScanState::Threat));
    }

    #[tokio::test]
    async fn unpacking_reports_what_became_of_the_files() {
        if crate::archive::tests::tool().is_none() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let dl = d.path().join("dl");
        let mine = dl.join("dd-test-infected");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join("mine.txt"), "keep me").unwrap();
        let engine = scanning(d.path());
        let zip = crate::archive::tests::zip(&[("inside.txt", 0o100_644, "payload")]);

        // A threat inside: the archive stays and the message says so.
        let item = fetch(&engine, "dd-test-infected.zip", zip.clone()).await;
        assert_eq!((item.status, code(&item)), (Status::Completed, "threatUnpacked"), "{item:?}");
        assert_eq!(item.scan, Some(ScanState::Threat));
        assert_eq!(std::fs::read(item.path()).unwrap(), zip, "the archive itself stays");
        assert!(!dl.join("dd-test-infected (1)").exists(), "the unpacked files stayed");
        assert_eq!(std::fs::read_to_string(mine.join("mine.txt")).unwrap(), "keep me");

        // Contents nobody could check: kept, but not shown as clean.
        let item = fetch(&engine, "dd-test-opaque.zip", zip.clone()).await;
        assert_eq!((code(&item), item.scan), ("", Some(ScanState::Unknown)), "{item:?}");
        assert!(dl.join("dd-test-opaque").join("inside.txt").is_file());

        // And an ordinary archive is unpacked as before.
        let item = fetch(&engine, "ordinary.zip", zip).await;
        assert_eq!((item.status, code(&item)), (Status::Completed, ""), "{item:?}");
        assert_eq!(std::fs::read_to_string(dl.join("ordinary").join("inside.txt")).unwrap(), "payload");
    }

    #[tokio::test]
    async fn what_cannot_be_removed_from_an_archive_is_said() {
        let d = tempfile::tempdir().unwrap();
        let (archive, into) = (d.path().join("a.zip"), d.path().join("a"));
        std::fs::write(&archive, "x").unwrap();
        std::fs::create_dir(&into).unwrap();
        std::fs::write(into.join("held"), "x").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(into.join("held")).unwrap();

        let mut out = Outcome::default();
        assert!(!judge_unpacked(&archive, &into, Ok(ScanState::Threat), &mut out).await);
        assert_eq!(out.problem.as_ref().map(Error::code), Some("threatUnpackedLeft"));

        // A stopped scan is not a detection.
        let mut out = Outcome { scan: Some(ScanState::Clean), ..Outcome::default() };
        assert!(!judge_unpacked(&archive, &into, Err(Error::Cancelled), &mut out).await);
        assert_eq!((out.scan, out.problem.as_ref().map(Error::code)), (Some(ScanState::Unknown), Some("invalid")));
        drop(held);
    }

    #[test]
    fn every_unpacking_gets_a_folder_of_its_own() {
        let d = tempfile::tempdir().unwrap();
        let first = claim_folder(d.path(), "a").unwrap();
        let second = claim_folder(d.path(), "a").unwrap();
        assert!(first != second && first.is_dir() && second.is_dir());
    }

    #[tokio::test]
    async fn discarding_stays_inside_and_admits_what_it_cannot_delete() {
        let d = tempfile::tempdir().unwrap();
        let (into, outside) = (d.path().join("unpacked"), d.path().join("outside"));
        std::fs::create_dir_all(into.join("deep")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("precious.txt"), "x").unwrap();
        let locked_down = into.join("deep").join("read-only.exe");
        std::fs::write(&locked_down, "x").unwrap();
        let mut rights = std::fs::metadata(&locked_down).unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&locked_down, rights).unwrap();
        let junction = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(into.join("way-out"))
            .arg(&outside)
            .output()
            .unwrap();
        assert!(junction.status.success(), "{junction:?}");

        let held = into.join("held.bin");
        std::fs::write(&held, "x").unwrap();
        // Shared with nobody, so it cannot be deleted while open.
        let handle = std::fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
        assert!(!discard(&into).await);
        drop(handle);
        assert!(discard(&into).await);
        assert!(!into.exists() && outside.join("precious.txt").exists());
    }
}
