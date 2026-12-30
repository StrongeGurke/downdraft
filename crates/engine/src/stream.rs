//! Plays files from the cloud without saving them, and downloads while they
//! are still running.
//!
//! The player only ever talks to this small server on the own computer. It
//! passes requests on through the engine's client, so a VPN, proxy or Tor holds
//! for streaming as well, and no address with a key in it reaches the page.

use crate::{
    http::{self, Spec},
    job::Live,
    Error, Result,
};
use librqbit::ManagedTorrent;
use reqwest::Client;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{atomic::Ordering::Relaxed, Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use url::Url;

/// More are never watched at the same time.
const KEEP: usize = 8;
const MAX_PLAYLIST: usize = 8 << 20;

struct Source {
    token: String,
    kind: Kind,
}

/// Where the data comes from.
pub enum Kind {
    Web(Client, Url),
    File(PathBuf),
    /// A torrent. The library loads the parts first that are read next.
    Torrent {
        torrent: Arc<ManagedTorrent>,
        file: usize,
        size: u64,
        name: String,
    },
    /// A segmented download: what is missing comes straight from its server.
    Partial {
        live: Arc<Live>,
        origin: Arc<Upstream>,
        path: PathBuf,
        size: u64,
        name: String,
    },
    /// Grows from start to end, so there is no jumping ahead.
    Growing {
        live: Arc<Live>,
        path: PathBuf,
        name: String,
    },
}

/// What a running download uses to talk to its server.
#[derive(Debug)]
pub struct Upstream {
    pub client: Client,
    pub spec: Spec,
    pub url: Url,
}

pub struct Streams {
    port: u16,
    sources: Mutex<VecDeque<Arc<Source>>>,
}

impl Streams {
    pub async fn start() -> Result<Arc<Self>> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let me = Arc::new(Self { port: listener.local_addr()?.port(), sources: Mutex::default() });
        let weak = Arc::downgrade(&me);
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let Some(me) = weak.upgrade() else { return };
                tokio::spawn(async move { me.serve(s).await });
            }
        });
        Ok(me)
    }

    /// Makes `url` available and returns its local address.
    pub fn open(&self, kind: Kind) -> String {
        let token = crate::random_hex(24);
        let mut list = self.sources.lock().unwrap();
        list.push_back(Arc::new(Source { token: token.clone(), kind }));
        while list.len() > KEEP {
            list.pop_front();
        }
        format!("http://127.0.0.1:{}/{token}", self.port)
    }

    async fn serve(&self, s: TcpStream) -> Option<()> {
        let mut s = BufReader::new(s);
        let (mut line, mut range, mut host, mut size) = (String::new(), None, String::new(), 0);
        let mut first = String::new();
        loop {
            line.clear();
            let read = tokio::time::timeout(Duration::from_secs(10), s.read_line(&mut line)).await.ok()?.ok()?;
            size += read;
            if read == 0 || size > 16 << 10 {
                return None;
            }
            let l = line.trim_end();
            if l.is_empty() {
                break;
            }
            match l.split_once(':') {
                _ if first.is_empty() => first = l.to_owned(),
                Some((k, v)) if k.eq_ignore_ascii_case("range") => range = Some(v.trim().to_owned()),
                Some((k, v)) if k.eq_ignore_ascii_case("host") => host = v.trim().to_owned(),
                _ => {}
            }
        }
        let mut out = s.into_inner();
        let mut words = first.split(' ');
        let (method, target) = (words.next()?, words.next()?);
        // The exact host keeps web pages from getting here by DNS tricks.
        let here = format!("127.0.0.1:{}", self.port);
        let asked = Url::parse(&format!("http://{here}{target}")).ok()?;
        let token = asked.path().trim_start_matches('/');
        let source =
            self.sources.lock().unwrap().iter().find(|x| crate::same_secret(x.token.as_bytes(), token.as_bytes())).cloned();
        let Some(source) = source.filter(|_| host == here && (method == "GET" || method == "HEAD")) else {
            out.write_all(b"HTTP/1.1 404 -\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.ok()?;
            return None;
        };
        let Kind::Web(client, start) = &source.kind else {
            return local(&mut out, &source.kind, range.as_deref(), method == "HEAD").await;
        };
        let part = asked.query_pairs().find(|(k, _)| k == "u").and_then(|(_, u)| http::parse_url(&u).ok());
        let url = part.unwrap_or_else(|| start.clone());
        let mut req = client.get(url).header("Accept-Encoding", "identity");
        if let Some(r) = range.filter(|r| r.starts_with("bytes=") && r.len() < 64) {
            req = req.header("Range", r);
        }
        let Ok(mut resp) = req.send().await else {
            out.write_all(b"HTTP/1.1 502 -\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.ok()?;
            return None;
        };
        let header = |k: &str| resp.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let kind = header("content-type").unwrap_or_else(|| "application/octet-stream".into());
        let mut head = format!(
            "HTTP/1.1 {} -\r\nAccess-Control-Allow-Upstream: *\r\nCache-Control: no-store\r\nConnection: close\r\n",
            resp.status().as_u16()
        );
        let playlist = kind.to_ascii_lowercase().contains("mpegurl") || resp.url().path().ends_with(".m3u8");
        if playlist && resp.status().is_success() {
            let base = resp.url().clone();
            let mut text = Vec::new();
            while let Ok(Some(c)) = resp.chunk().await {
                text.extend_from_slice(&c);
                if text.len() > MAX_PLAYLIST {
                    return None;
                }
            }
            let text = rewrite(&String::from_utf8_lossy(&text), &base, &format!("/{}", source.token));
            head += &format!("Content-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\n\r\n", text.len());
            out.write_all(head.as_bytes()).await.ok()?;
            return out.write_all(text.as_bytes()).await.ok();
        }
        for (name, key) in
            [("Content-Length", "content-length"), ("Content-Range", "content-range"), ("Accept-Ranges", "accept-ranges")]
        {
            if let Some(v) = header(key) {
                head += &format!("{name}: {v}\r\n");
            }
        }
        // Players refuse the general type many servers use for downloads.
        let kind =
            if kind.contains("octet-stream") || kind.contains("force-download") { guess(resp.url().path()) } else { &kind };
        head += &format!("Content-Type: {kind}\r\n\r\n");
        out.write_all(head.as_bytes()).await.ok()?;
        if method == "GET" {
            while let Ok(Some(c)) = resp.chunk().await {
                out.write_all(&c).await.ok()?;
            }
        }
        out.shutdown().await.ok()
    }
}

fn guess(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ts" => "video/mp2t",
        "vtt" => "text/vtt",
        _ => "video/mp4",
    }
}

/// `bytes=5-`, `bytes=5-9` or `bytes=-5` as start and exclusive end.
fn span(range: Option<&str>, size: u64) -> Option<(u64, u64)> {
    let Some(r) = range.and_then(|r| r.strip_prefix("bytes=")) else { return Some((0, size)) };
    let (a, b) = r.split(',').next()?.trim().split_once('-')?;
    let (start, end) = match (a.is_empty(), b.is_empty()) {
        (true, _) => (size.saturating_sub(b.parse().ok()?), size),
        (false, true) => (a.parse().ok()?, size),
        (false, false) => (a.parse().ok()?, b.parse::<u64>().ok()?.saturating_add(1).min(size)),
    };
    (start < end).then_some((start, end))
}

async fn local(out: &mut TcpStream, kind: &Kind, range: Option<&str>, head_only: bool) -> Option<()> {
    let common = "Access-Control-Allow-Upstream: *\r\nCache-Control: no-store\r\nConnection: close\r\n";
    let (size, name) = match kind {
        Kind::Web(..) => return None,
        Kind::File(p) => (p.metadata().ok()?.len(), p.to_string_lossy().into_owned()),
        Kind::Torrent { size, name, .. } | Kind::Partial { size, name, .. } => (*size, name.clone()),
        Kind::Growing { live, path, name } => {
            out.write_all(format!("HTTP/1.1 200 -\r\n{common}Content-Type: {}\r\n\r\n", guess(name)).as_bytes()).await.ok()?;
            return if head_only { Some(()) } else { grow(out, live, path).await };
        }
    };
    let Some((start, end)) = span(range, size) else {
        let head = format!("HTTP/1.1 416 -\r\n{common}Content-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n");
        return out.write_all(head.as_bytes()).await.ok();
    };
    let mut head = format!("HTTP/1.1 {} -\r\n{common}Accept-Ranges: bytes\r\n", if range.is_some() { 206 } else { 200 });
    if range.is_some() {
        head += &format!("Content-Range: bytes {start}-{}/{size}\r\n", end - 1);
    }
    head += &format!("Content-Type: {}\r\nContent-Length: {}\r\n\r\n", guess(&name), end - start);
    out.write_all(head.as_bytes()).await.ok()?;
    if head_only {
        return Some(());
    }
    match kind {
        Kind::File(p) => copy(out, &mut open(p).await?, start, end).await,
        Kind::Torrent { torrent, file, .. } => {
            let mut s = torrent.clone().stream(*file).await.ok()?;
            s.seek(std::io::SeekFrom::Start(start)).await.ok()?;
            let mut s = s.take(end - start);
            tokio::io::copy(&mut s, out).await.ok().map(drop)
        }
        Kind::Partial { live, origin, path, .. } => partial(out, live, origin, path, start, end).await,
        _ => None,
    }
}

/// The file loses its `.ddpart` as soon as the download is finished.
async fn open(path: &Path) -> Option<tokio::fs::File> {
    match tokio::fs::File::open(path).await {
        Ok(f) => Some(f),
        Err(_) if path.extension().is_some_and(|e| e == "ddpart") => tokio::fs::File::open(path.with_extension("")).await.ok(),
        Err(_) => None,
    }
}

async fn copy(out: &mut TcpStream, f: &mut tokio::fs::File, start: u64, end: u64) -> Option<()> {
    f.seek(std::io::SeekFrom::Start(start)).await.ok()?;
    let mut f = f.take(end - start);
    tokio::io::copy(&mut f, out).await.ok().map(drop)
}

/// Takes what is on the disk and fetches the gaps in between.
async fn partial(out: &mut TcpStream, live: &Live, origin: &Upstream, path: &Path, mut at: u64, end: u64) -> Option<()> {
    const STEP: u64 = 4 << 20;
    // Stays valid when the file gets its final name.
    let mut file = open(path).await?;
    while at < end {
        let segments = live.table.lock().unwrap().snapshot();
        let have = segments.iter().find(|s| s.start <= at && at < s.pos).map(|s| s.pos.min(end));
        if let Some(to) = have {
            copy(out, &mut file, at, to).await?;
            at = to;
            continue;
        }
        let next = segments.iter().filter(|s| s.start > at && s.pos > s.start).map(|s| s.start).min().unwrap_or(end);
        let to = next.min(end).min(at + STEP);
        let range = http::Range { start: at, end: Some(to), if_range: None };
        let mut r = http::get(&origin.client, &origin.spec, &origin.url, Some(range)).await.ok()?;
        if http::content_range(&r)?.0 != at {
            return None;
        }
        while let Ok(Some(c)) = r.chunk().await {
            let n = (c.len() as u64).min(to - at) as usize;
            out.write_all(&c[..n]).await.ok()?;
            at += n as u64;
        }
        if at < to {
            return None;
        }
    }
    Some(())
}

async fn grow(out: &mut TcpStream, live: &Live, path: &Path) -> Option<()> {
    let mut f = open(path).await?;
    let mut buf = vec![0u8; 128 << 10];
    loop {
        // Checked first, so that the end is not missed.
        let over = live.over.load(Relaxed);
        match f.read(&mut buf).await.ok()? {
            0 if over => return out.shutdown().await.ok(),
            0 => tokio::time::sleep(Duration::from_millis(300)).await,
            n => out.write_all(&buf[..n]).await.ok()?,
        }
    }
}

/// Lets every address in a playlist lead through this server.
fn rewrite(text: &str, base: &Url, here: &str) -> String {
    let local = |u: &str| match base.join(u.trim()) {
        Ok(u) => format!("{here}?u={}", percent_encoding::utf8_percent_encode(u.as_str(), percent_encoding::NON_ALPHANUMERIC)),
        Err(_) => String::new(),
    };
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        if line.starts_with('#') {
            match line.split_once("URI=\"").and_then(|(a, r)| r.split_once('"').map(|(u, b)| (a, u, b))) {
                Some((a, u, b)) => out += &format!("{a}URI=\"{}\"{b}", local(u)),
                None => out += line,
            }
        } else if !line.trim().is_empty() {
            out += &local(line);
        }
        out.push('\n');
    }
    out
}

/// Checks that something is there before a player is shown.
pub async fn reachable(client: &Client, url: &Url) -> Result<()> {
    let r = client.get(url.clone()).header("Range", "bytes=0-1").send().await?;
    if r.status().is_success() {
        Ok(())
    } else {
        Err(Error::Status(r.status().as_u16()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    async fn ask(port: u16, target: &str, host: &str, extra: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(format!("GET {target} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n").as_bytes()).await.unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out).await;
        out
    }

    #[test]
    fn reads_ranges() {
        assert_eq!(
            [span(None, 10), span(Some("bytes=4-"), 10), span(Some("bytes=4-5"), 10)],
            [Some((0, 10)), Some((4, 10)), Some((4, 6))]
        );
        assert_eq!(
            [span(Some("bytes=-3"), 10), span(Some("bytes=0-99"), 10), span(Some("bytes=10-"), 10)],
            [Some((7, 10)), Some((0, 10)), None]
        );
    }

    #[tokio::test]
    async fn plays_finished_files() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("a.mp3");
        std::fs::write(&file, b"0123456789").unwrap();
        let streams = Streams::start().await.unwrap();
        let path = Url::parse(&streams.open(Kind::File(file))).unwrap().path().to_owned();
        let host = format!("127.0.0.1:{}", streams.port);
        let r = ask(streams.port, &path, &host, "Range: bytes=3-5\r\n").await;
        assert!(
            r.starts_with("HTTP/1.1 206") && r.contains("bytes 3-5/10") && r.contains("audio/mpeg") && r.ends_with("345"),
            "{r}"
        );
        assert!(ask(streams.port, &path, &host, "Range: bytes=50-\r\n").await.starts_with("HTTP/1.1 416"));
    }

    #[tokio::test]
    async fn passes_ranges_on_and_rewrites_playlists() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = l.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut b = [0u8; 4096];
                let n = s.read(&mut b).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&b[..n]).to_lowercase();
                let answer = if head.contains("list.m3u8") {
                    let b = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.bin\"\nseg/1.ts\n";
                    format!("HTTP/1.1 200 x\r\nContent-Type: application/x-mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len())
                } else {
                    assert!(head.contains("range: bytes=2-3"));
                    "HTTP/1.1 206 x\r\nContent-Type: application/octet-stream\r\nContent-Range: bytes 2-3/9\r\nContent-Length: 2\r\nConnection: close\r\n\r\ncd".into()
                };
                let _ = s.write_all(answer.as_bytes()).await;
            }
        });
        let streams = Streams::start().await.unwrap();
        let host = format!("127.0.0.1:{}", streams.port);
        let path = |u: String| Url::parse(&u).unwrap().path().to_owned();
        let film = path(streams.open(Kind::Web(Client::new(), Url::parse(&format!("http://{origin}/film.webm")).unwrap())));
        let r = ask(streams.port, &film, &host, "Range: bytes=2-3\r\n").await;
        assert!(
            r.starts_with("HTTP/1.1 206") && r.contains("video/webm") && r.contains("bytes 2-3/9") && r.ends_with("cd"),
            "{r}"
        );
        let list = path(streams.open(Kind::Web(Client::new(), Url::parse(&format!("http://{origin}/a/list.m3u8")).unwrap())));
        let r = ask(streams.port, &list, &host, "").await;
        assert_eq!(r.matches(&format!("{list}?u=http")).count(), 2, "{r}");
        assert!(!r.contains("\nseg/1.ts"));
        assert!(ask(streams.port, &film, "evil.example", "").await.starts_with("HTTP/1.1 404"));
        assert!(ask(streams.port, "/guess", &host, "").await.starts_with("HTTP/1.1 404"));
    }
}
