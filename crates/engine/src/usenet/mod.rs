//! Usenet downloads: fetch articles, repair with PAR2, unpack.

mod nntp;
mod nzb;
mod post;
mod yenc;

pub use nzb::{parse, Nzb};

use crate::{
    bundle,
    file::write_all_at,
    job::Ctx,
    model::{FileEntry, Item, NewsServer, Stage},
    Error, Result,
};
use nzb::Post;
use std::{
    collections::VecDeque,
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc, Mutex,
    },
};
use tokio::{sync::Notify, task::JoinSet};

/// Requests sent ahead per connection.
const PIPELINE: usize = 4;

pub async fn run(ctx: &Ctx, item: &Item) -> Result<PathBuf> {
    ctx.live.set_stage(Stage::Connecting);
    let servers = servers(ctx)?;
    let _tor = (ctx.route == crate::model::Route::Tor).then(|| ctx.net.tor.lease());
    ctx.retry(|| ctx.net.ready(ctx.route)).await?;
    let bytes = std::fs::read(ctx.source_path(item.id, "nzb")).map_err(|_| Error::Invalid("the NZB file is gone"))?;
    let nzb = parse(&bytes)?;
    let name = nzb.title.clone().unwrap_or_else(|| item.file_name.trim_end_matches(".nzb").to_owned());
    let (root, files) = ctx.engine()?.apply_bundle(item.id, &name, entries(&nzb))?;
    let _ = ctx.engine()?.save(false).await;
    let posts: Vec<Post> = nzb.posts.iter().zip(&files).map(|(p, f)| Post { name: f.path.clone(), ..p.clone() }).collect();
    std::fs::create_dir_all(&root)?;

    // Repair data is only fetched when it turns out to be needed.
    let wanted: Vec<usize> = (0..posts.len()).filter(|&i| files[i].selected && !posts[i].is_volume()).collect();
    if wanted.is_empty() {
        return Err(Error::Invalid("no file is selected"));
    }
    let journal = ctx.source_path(item.id, "done");
    let job = Arc::new(Job::new(ctx, &root, posts, &journal));
    *ctx.live.files.lock().unwrap() = vec![0; files.len()];
    ctx.live.set_stage(Stage::Transfer);
    let fetched = fetch(ctx, &job, &servers, &wanted, item.id).await;
    job.save_journal(&journal);
    fetched?;

    let password = Some(item.secrets.password.clone()).filter(|p| !p.is_empty()).or(nzb.password.clone());
    let damaged = job.missing.load(Relaxed);
    let volumes: Vec<usize> = (0..job.posts.len()).filter(|&i| job.posts[i].is_volume()).collect();
    if ctx.settings.usenet.repair {
        let mut more = VecDeque::from(volumes);
        loop {
            job.close();
            match ctx.cancellable(post::repair(&root, ctx.live.clone())).await?? {
                post::Repair::Done => break,
                // Without repair data only a complete download is good.
                post::Repair::Impossible if damaged == 0 => break,
                post::Repair::Impossible => return Err(Error::Incomplete),
                post::Repair::Needs(blocks) => {
                    let mut chosen = Vec::new();
                    let mut have = 0;
                    while have < blocks {
                        let Some(i) = more.pop_front() else { break };
                        have += volume_blocks(&job.posts[i].name).max(1);
                        chosen.push(i);
                    }
                    if chosen.is_empty() {
                        return Err(Error::Incomplete);
                    }
                    ctx.live.set_stage(Stage::Transfer);
                    fetch(ctx, &job, &servers, &chosen, item.id).await?;
                }
            }
        }
    } else if damaged > 0 {
        return Err(Error::Incomplete);
    }
    job.close();
    if ctx.settings.usenet.extract {
        ctx.live.set_stage(Stage::Extracting);
        ctx.cancellable(post::extract(ctx, &root, password.as_deref())).await??;
    }
    if ctx.settings.usenet.cleanup && ctx.settings.usenet.repair {
        post::remove_repair_data(&root)?;
    }
    Ok(root)
}

pub fn entries(nzb: &Nzb) -> Vec<FileEntry> {
    let mut files: Vec<FileEntry> = nzb
        .posts
        .iter()
        // Encoded articles are about 3 % larger than their contents.
        .map(|p| FileEntry { path: p.name.clone(), size: p.bytes() * 97 / 100, done: 0, selected: true })
        .collect();
    bundle::unique_paths(&mut files);
    files
}

fn servers(ctx: &Ctx) -> Result<Vec<(NewsServer, String)>> {
    let mut list: Vec<_> =
        ctx.settings.usenet.servers.iter().filter(|s| s.enabled && !s.host.trim().is_empty()).cloned().collect();
    list.sort_by_key(|s| s.backup);
    // Their results are kept as bits of a number.
    list.truncate(32);
    if list.is_empty() {
        return Err(Error::Invalid("no news server has been set up"));
    }
    if list.iter().all(|s| s.backup) {
        list[0].backup = false;
    }
    if ctx.settings.privacy.https_only && list.iter().any(|s| !s.tls) {
        return Err(Error::Insecure);
    }
    let engine = ctx.engine()?;
    Ok(list.into_iter().map(|s| (s.clone(), engine.secret(&format!("news:{}", s.id)).unwrap_or_default())).collect())
}

/// Logs in once to check the settings.
pub async fn check(
    router: &Arc<crate::net::Router>,
    route: crate::model::Route,
    server: &NewsServer,
    password: &str,
) -> Result<()> {
    router.ready(route).await?;
    nntp::Connection::open(router, route, server, password, "check").await?.quit().await;
    Ok(())
}

/// `name.vol03+04.par2` contains four blocks.
fn volume_blocks(name: &str) -> u32 {
    let lower = name.to_ascii_lowercase();
    let after = lower.rsplit(".vol").next().unwrap_or("");
    after.split(['+', '-']).nth(1).and_then(|r| r.split('.').next()?.parse().ok()).unwrap_or(0)
}

#[derive(Debug, Clone, Copy)]
struct Task {
    post: usize,
    article: usize,
    /// Bit per server that does not have it.
    tried: u64,
}

struct Job {
    posts: Vec<Post>,
    root: PathBuf,
    files: Vec<Mutex<Option<Arc<File>>>>,
    /// Finished articles per post.
    done: Mutex<Vec<Vec<bool>>>,
    queue: Mutex<Queue>,
    changed: Notify,
    missing: AtomicU64,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Task>,
    in_flight: usize,
    /// Workers of the main servers that are still at work.
    primaries: usize,
}

impl Job {
    fn new(ctx: &Ctx, root: &Path, posts: Vec<Post>, journal: &Path) -> Self {
        let mut done: Vec<Vec<bool>> = posts.iter().map(|p| vec![false; p.articles.len()]).collect();
        let total: usize = done.iter().map(Vec::len).sum();
        let mut written = 0;
        if let Some(saved) = std::fs::read(journal).ok().filter(|j| j.len() == total) {
            let mut at = 0;
            for (p, flags) in posts.iter().zip(&mut done) {
                // Trust the journal only if the file is still there.
                let exists = root.join(&p.name).is_file();
                for (a, flag) in p.articles.iter().zip(flags) {
                    *flag = exists && saved[at] == b'1';
                    if *flag {
                        written += a.bytes * 97 / 100;
                    }
                    at += 1;
                }
            }
        }
        ctx.live.written.store(written, Relaxed);
        Self {
            files: posts.iter().map(|_| Mutex::new(None)).collect(),
            root: root.to_owned(),
            done: Mutex::new(done),
            queue: Mutex::default(),
            changed: Notify::new(),
            missing: AtomicU64::new(0),
            posts,
        }
    }

    fn save_journal(&self, path: &Path) {
        let flags: Vec<u8> = self.done.lock().unwrap().iter().flatten().map(|&d| if d { b'1' } else { b'0' }).collect();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, flags);
    }

    fn close(&self) {
        self.files.iter().for_each(|f| *f.lock().unwrap() = None);
    }

    fn write(&self, post: usize, part: &yenc::Part) -> Result<()> {
        let file = {
            let mut slot = self.files[post].lock().unwrap();
            match &*slot {
                Some(f) => f.clone(),
                None => {
                    // The size comes from the network; no post is this large.
                    if part.size > 1 << 42 {
                        return Err(Error::Incomplete);
                    }
                    let path = bundle::inside(&self.root, &self.posts[post].name)?;
                    let f = Arc::new(crate::file::open_part(&path, Some(part.size), false)?);
                    *slot = Some(f.clone());
                    f
                }
            }
        };
        Ok(write_all_at(&file, &part.data, part.offset)?)
    }

    /// Next articles server `s` can try, or `None` when it is done.
    async fn take(&self, s: usize, backup: bool, primaries: u64) -> Option<Vec<Task>> {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut q = self.queue.lock().unwrap();
                let fits = |t: &Task| t.tried & (1 << s) == 0 && (!backup || t.tried & primaries == primaries);
                let mut out = Vec::new();
                while out.len() < PIPELINE {
                    let Some(i) = q.waiting.iter().take(4096).position(fits) else { break };
                    out.extend(q.waiting.remove(i));
                }
                if !out.is_empty() {
                    q.in_flight += out.len();
                    return Some(out);
                }
                // Something another server fails to deliver may still come up.
                // A backup server also waits for what the main servers have
                // not even asked for yet.
                let later = backup && q.primaries > 0 && q.waiting.iter().any(|t| t.tried & (1 << s) == 0);
                if q.in_flight == 0 && !later && !q.waiting.iter().any(fits) {
                    return None;
                }
            }
            changed.await;
        }
    }

    /// Hands tasks back. Those no server has are given up.
    fn give_back(&self, tasks: impl IntoIterator<Item = Task>, all: u64) {
        let mut q = self.queue.lock().unwrap();
        for t in tasks {
            q.in_flight -= 1;
            if t.tried & all == all {
                self.missing.fetch_add(1, Relaxed);
            } else {
                q.waiting.push_front(t);
            }
        }
        drop(q);
        self.changed.notify_waiters();
    }

    fn finish(&self, t: Task) {
        self.done.lock().unwrap()[t.post][t.article] = true;
        self.queue.lock().unwrap().in_flight -= 1;
        self.changed.notify_waiters();
    }
}

async fn fetch(ctx: &Ctx, job: &Arc<Job>, servers: &[(NewsServer, String)], posts: &[usize], id: u64) -> Result<()> {
    {
        let done = job.done.lock().unwrap();
        let mut q = job.queue.lock().unwrap();
        q.in_flight = 0;
        q.waiting = posts
            .iter()
            .flat_map(|&post| (0..job.posts[post].articles.len()).map(move |article| Task { post, article, tried: 0 }))
            .filter(|t| !done[t.post][t.article])
            .collect();
        if q.waiting.is_empty() {
            return Ok(());
        }
    }
    let all = (1u64 << servers.len()) - 1;
    let primaries = servers.iter().enumerate().filter(|(_, s)| !s.0.backup).fold(0, |m, (i, _)| m | 1 << i);
    // Counted before the first one runs, so no backup worker leaves too early.
    job.queue.lock().unwrap().primaries = servers.iter().filter(|s| !s.0.backup).map(|s| s.0.connections.clamp(1, 60)).sum();
    let mut set = JoinSet::new();
    let shared = ctx.clone_light();
    for (s, (server, password)) in servers.iter().enumerate() {
        for n in 0..server.connections.clamp(1, 60) {
            let worker = Worker {
                ctx: shared.clone(),
                job: job.clone(),
                server: server.clone(),
                password: password.clone(),
                index: s,
                all,
                primaries,
                isolate: format!("u{id}x{n}"),
            };
            set.spawn(worker.run());
        }
    }
    let mut last = None;
    while let Some(res) = ctx.cancellable(set.join_next()).await? {
        match res.map_err(std::io::Error::other)? {
            Ok(()) => {}
            Err(e @ (Error::Io(_) | Error::DiskFull)) => return Err(e),
            Err(e) => last = Some(e),
        }
    }
    ctx.live.connections.store(0, Relaxed);
    let q = job.queue.lock().unwrap();
    // Everyone left while there was still work.
    match last {
        Some(e) if !q.waiting.is_empty() => Err(e),
        // Whatever was never fetched is missing, never a finished file.
        _ => {
            job.missing.fetch_add(q.waiting.len() as u64, Relaxed);
            Ok(())
        }
    }
}

struct Worker {
    ctx: Arc<crate::job::Light>,
    job: Arc<Job>,
    server: NewsServer,
    password: String,
    index: usize,
    all: u64,
    primaries: u64,
    isolate: String,
}

impl Worker {
    async fn run(self) -> Result<()> {
        let result = self.work().await;
        if !self.server.backup {
            self.job.queue.lock().unwrap().primaries -= 1;
            self.job.changed.notify_waiters();
        }
        result
    }

    async fn work(&self) -> Result<()> {
        let mut failures = 0;
        loop {
            let e = match self.session(&mut failures).await {
                Ok(()) => return Ok(()),
                Err(e) => e,
            };
            failures += 1;
            // A login the server refuses because of too many connections only
            // costs this worker, the others carry on.
            if !e.is_transient() || failures > self.ctx.retries.max(1) {
                return Err(e);
            }
            tokio::time::sleep(std::time::Duration::from_millis(500 << failures.min(6))).await;
        }
    }

    async fn session(&self, failures: &mut u32) -> Result<()> {
        let (ctx, job) = (&self.ctx, &self.job);
        // Do not connect if there is nothing to do, for example for backups.
        let mut tasks = match job.take(self.index, self.server.backup, self.primaries).await {
            Some(t) => t,
            None => return Ok(()),
        };
        let connect = nntp::Connection::open(&ctx.net, ctx.route, &self.server, &self.password, &self.isolate);
        let mut c = match connect.await {
            Ok(c) => c,
            Err(e) => {
                job.give_back(tasks, u64::MAX);
                return Err(e);
            }
        };
        ctx.live.connections.fetch_add(1, Relaxed);
        let mut body = Vec::with_capacity(1 << 20);
        let result = loop {
            let ids: Vec<&str> = tasks.iter().map(|t| job.posts[t.post].articles[t.article].id.as_str()).collect();
            if let Err(e) = c.request(&ids).await {
                break Err((e, tasks));
            }
            let mut rest: VecDeque<Task> = tasks.into();
            let mut failed = None;
            while let Some(&task) = rest.front() {
                match self.one(&mut c, &mut body, task).await {
                    Ok(()) => {
                        *failures = 0;
                        rest.pop_front();
                    }
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
            }
            if let Some(e) = failed {
                break Err((e, rest.into()));
            }
            match job.take(self.index, self.server.backup, self.primaries).await {
                Some(t) => tasks = t,
                None => break Ok(()),
            }
        };
        ctx.live.connections.fetch_sub(1, Relaxed);
        match result {
            Ok(()) => {
                c.quit().await;
                Ok(())
            }
            Err((e, tasks)) => {
                job.give_back(tasks, u64::MAX);
                Err(e)
            }
        }
    }

    async fn one(&self, c: &mut nntp::Connection, body: &mut Vec<u8>, task: Task) -> Result<()> {
        let (live, job) = (&self.ctx.live, self.job.clone());
        let found = c.body(body).await?;
        let size = body.len();
        if found {
            self.ctx.throttle(size).await;
            let data = std::mem::take(body);
            let write = tokio::task::spawn_blocking(move || {
                let ok = match yenc::parse(&data) {
                    Some(part) => job.write(task.post, &part).map(|()| true),
                    None => Ok(false),
                };
                (data, ok)
            });
            let (data, ok) = write.await.map_err(std::io::Error::other)?;
            *body = data;
            if ok? {
                let bytes = self.job.posts[task.post].articles[task.article].bytes * 97 / 100;
                live.written.fetch_add(bytes, Relaxed);
                if let Some(f) = live.files.lock().unwrap().get_mut(task.post) {
                    *f += bytes;
                }
                self.job.finish(task);
                return Ok(());
            }
        }
        // Missing or damaged here; another server may have a good copy.
        self.job.give_back([Task { tried: task.tried | 1 << self.index, ..task }], self.all);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_backup_server_waits_for_the_main_one_to_fail() {
        let job = Job {
            posts: Vec::new(),
            root: PathBuf::new(),
            files: Vec::new(),
            done: Mutex::default(),
            queue: Mutex::new(Queue { waiting: [Task { post: 0, article: 0, tried: 0 }].into(), in_flight: 0, primaries: 1 }),
            changed: Notify::new(),
            missing: AtomicU64::new(0),
        };
        // Server 0 is the main one and has not asked for anything yet.
        let early = tokio::time::timeout(std::time::Duration::from_millis(50), job.take(1, true, 1)).await;
        assert!(early.is_err(), "the backup worker gave up before the main server was asked");
        let asked = job.take(0, false, 1).await.unwrap();
        job.give_back(asked.into_iter().map(|t| Task { tried: 1, ..t }), 3);
        assert_eq!(job.take(1, true, 1).await.unwrap().len(), 1);
    }

    #[test]
    fn counts_repair_blocks() {
        assert_eq!(volume_blocks("a.vol03+04.PAR2"), 4);
        assert_eq!(volume_blocks("a.vol003-010.par2"), 10);
        assert_eq!(volume_blocks("a.par2"), 0);
    }
}
