use crate::{
    file, hls,
    http::{self, Meta, Range, Spec},
    limiter::Limiter,
    model::{Item, Kind},
    segments::SegmentTable,
    Error, Result,
};
use reqwest::{Client, Response};
use std::{
    fs::File,
    future::Future,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::Url;

const WRITE_BUFFER: usize = 256 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_millis(400);

/// State shared between a running job and the engine.
#[derive(Debug)]
pub struct Live {
    pub table: Mutex<SegmentTable>,
    /// Bytes that came in over the network, for speed measurement.
    pub received: AtomicU64,
    pub connections: AtomicU32,
    pub limiter: Limiter,
    /// HLS only: bytes on disk, finished media segments, estimated size.
    pub written: AtomicU64,
    pub hls_done: AtomicUsize,
    pub estimate: AtomicU64,
}

impl Live {
    pub fn new(limit: u64) -> Self {
        Self {
            table: Mutex::default(),
            received: AtomicU64::new(0),
            connections: AtomicU32::new(0),
            limiter: Limiter::new(limit),
            written: AtomicU64::new(0),
            hls_done: AtomicUsize::new(0),
            estimate: AtomicU64::new(0),
        }
    }
}

/// Called once the server has answered; returns the partial file to write to.
pub type OnMeta = Box<dyn Fn(&Meta) -> Result<PathBuf> + Send + Sync>;

pub struct Ctx {
    pub client: Client,
    pub spec: Spec,
    pub global: Arc<Limiter>,
    pub live: Arc<Live>,
    pub cancel: CancellationToken,
    pub connections: u32,
    pub retries: u32,
    pub on_meta: OnMeta,
}

impl Ctx {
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
        self.live.received.fetch_add(n as u64, Relaxed);
        self.cancellable(async {
            self.global.acquire(n).await;
            self.live.limiter.acquire(n).await;
        })
        .await
    }
}

/// Runs a download to completion and returns the path of the finished file.
pub async fn run(ctx: Ctx, item: Item) -> Result<PathBuf> {
    let part = if item.kind == Kind::Hls { hls::run(&ctx, &item, None).await? } else { run_http(ctx, &item).await? };
    if let Some(sum) = &item.checksum {
        file::verify_checksum(part.clone(), sum.clone()).await?;
    }
    finalize(&part)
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
    ctx: Ctx,
    /// Where the first request ended up after redirects.
    url: Url,
    file: Arc<File>,
    total: Option<u64>,
    resumable: bool,
}

async fn run_http(ctx: Ctx, item: &Item) -> Result<PathBuf> {
    let resume = !item.segments.is_empty();
    let first = if resume {
        let mut table = SegmentTable::restore(&item.segments, true);
        let claimed = table.claim();
        *ctx.live.table.lock().unwrap() = table;
        claimed
    } else {
        None
    };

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
        let meta = Meta::read(&resp, &ctx.spec.url);
        let part = (ctx.on_meta)(&meta)?;
        if meta.hls {
            return hls::run(&ctx, item, Some((resp, part))).await;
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

    let file = Arc::new(file::open_part(&part, total, !resume)?);
    let workers = if resumable { ctx.connections.max(1) } else { 1 };
    let shared = Arc::new(Shared { url: resp.url().clone(), ctx, file, total, resumable });
    shared.ctx.live.connections.store(workers, Relaxed);

    let mut set = JoinSet::new();
    set.spawn(worker(shared.clone(), Some((index, resp))));
    for _ in 1..workers {
        set.spawn(worker(shared.clone(), None));
    }
    let mut last_error = None;
    while let Some(done) = set.join_next().await {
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
    shared.ctx.live.connections.store(0, Relaxed);
    if shared.ctx.live.table.lock().unwrap().is_done() {
        return Ok(part);
    }
    Err(if shared.ctx.cancel.is_cancelled() { Error::Cancelled } else { last_error.unwrap_or(Error::Incomplete) })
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
            let Err(e) = transfer(&s, i, resp.take()).await else { break };
            let seg = live.table.lock().unwrap().get(i);
            attempt = if seg.pos > before { 1 } else { attempt + 1 };
            let give_up = !e.is_transient() || !s.resumable || attempt > s.ctx.retries;
            if matches!(e, Error::Cancelled) || give_up || (e.is_throttle() && leave()) {
                live.table.lock().unwrap().release(i);
                if give_up {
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

async fn transfer(s: &Shared, i: usize, resp: Option<Response>) -> Result<()> {
    let (ctx, table) = (&s.ctx, &s.ctx.live.table);
    let seg = table.lock().unwrap().get(i);
    if seg.remaining() == 0 {
        return Ok(());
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
            return if t.get(i).remaining() == 0 { Ok(()) } else { Err(Error::Incomplete) };
        };
        let n = chunk.len();
        buf.extend_from_slice(&chunk);
        let left = table.lock().unwrap().get(i).remaining();
        if buf.len() as u64 >= left {
            buf.truncate(left as usize);
            ctx.live.received.fetch_add(n as u64, Relaxed);
            return flush(s, i, &mut buf).await;
        }
        if buf.len() >= WRITE_BUFFER || flushed.elapsed() >= FLUSH_INTERVAL {
            flush(s, i, &mut buf).await?;
            flushed = Instant::now();
        }
        if let Err(e) = ctx.throttle(n).await {
            flush(s, i, &mut buf).await?;
            return Err(e);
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
