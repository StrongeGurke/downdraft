//! A small HTTP/1.1 server whose misbehaviour can be configured per file.

#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

#[derive(Clone)]
pub struct Page {
    pub data: Arc<Vec<u8>>,
    pub ranges: bool,
    pub chunked: bool,
    pub etag: &'static str,
    pub headers: String,
    /// Pause after every 64 KiB.
    pub delay: Duration,
    /// The first n responses break off half way.
    pub broken: usize,
    /// Answer 503 beyond this many parallel transfers.
    pub max_parallel: usize,
    pub redirect: Option<String>,
}

impl Page {
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            data: Arc::new(data),
            ranges: true,
            chunked: false,
            etag: "\"v1\"",
            headers: String::new(),
            delay: Duration::ZERO,
            broken: 0,
            max_parallel: usize::MAX,
            redirect: None,
        }
    }
}

#[derive(Default)]
pub struct Server {
    pub port: u16,
    pub pages: Mutex<HashMap<String, Page>>,
    pub requests: Mutex<Vec<String>>,
    pub active: AtomicUsize,
    pub peak: AtomicUsize,
    pub sent: AtomicU64,
}

impl Server {
    pub async fn start() -> Arc<Self> {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let s = Arc::new(Self { port: l.local_addr().unwrap().port(), ..Default::default() });
        let server = s.clone();
        tokio::spawn(async move {
            while let Ok((c, _)) = l.accept().await {
                let s = server.clone();
                tokio::spawn(async move {
                    let mut c = BufReader::new(c);
                    while s.serve(&mut c).await.is_some() {}
                });
            }
        });
        s
    }

    pub fn put(&self, path: &str, page: Page) -> String {
        self.pages.lock().unwrap().insert(path.into(), page);
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// Handles one request; `None` closes the connection.
    async fn serve(&self, c: &mut BufReader<TcpStream>) -> Option<()> {
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if c.read_line(&mut head).await.ok()? == 0 {
                return None;
            }
        }
        self.requests.lock().unwrap().push(head.clone());
        let path = head.split(' ').nth(1)?.to_owned();
        let page = {
            let mut pages = self.pages.lock().unwrap();
            let page = pages.get_mut(&path).map(|p| {
                let copy = p.clone();
                p.broken = p.broken.saturating_sub(1);
                copy
            });
            page
        };
        let Some(page) = page else {
            c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await.ok()?;
            return Some(());
        };
        if let Some(to) = &page.redirect {
            c.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n").as_bytes()).await.ok()?;
            return Some(());
        }
        let now = self.active.fetch_add(1, SeqCst) + 1;
        let _guard = Leave(&self.active);
        if now > page.max_parallel {
            c.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n").await.ok()?;
            return Some(());
        }
        self.peak.fetch_max(now, SeqCst);

        let header = |name: &str| {
            head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_owned()))
        };
        let len = page.data.len();
        let unchanged = header("if-range").is_none_or(|v| v == page.etag);
        let range = header("range").filter(|_| page.ranges && unchanged && len > 0).and_then(|r| {
            let (a, b) = r.strip_prefix("bytes=")?.split_once('-')?;
            Some((a.parse::<usize>().ok()?, b.parse::<usize>().map_or(len, |b| (b + 1).min(len))))
        });
        let (from, to) = range.unwrap_or((0, len));
        let mut out = match range {
            Some(_) => format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{len}\r\n", to - 1),
            None => "HTTP/1.1 200 OK\r\n".into(),
        };
        out += &format!("ETag: {}\r\n{}", page.etag, page.headers);
        out += &if page.chunked {
            "Transfer-Encoding: chunked\r\n\r\n".into()
        } else {
            format!("Content-Length: {}\r\n\r\n", to - from)
        };
        c.write_all(out.as_bytes()).await.ok()?;
        let stop = if page.broken > 0 { from + (to - from) / 2 } else { to };
        for part in page.data[from..stop].chunks(64 * 1024) {
            if page.chunked {
                c.write_all(format!("{:x}\r\n", part.len()).as_bytes()).await.ok()?;
            }
            c.write_all(part).await.ok()?;
            if page.chunked {
                c.write_all(b"\r\n").await.ok()?;
            }
            self.sent.fetch_add(part.len() as u64, SeqCst);
            if !page.delay.is_zero() {
                tokio::time::sleep(page.delay).await;
            }
        }
        if page.chunked {
            c.write_all(b"0\r\n\r\n").await.ok()?;
        }
        (page.broken == 0).then_some(())
    }
}

struct Leave<'a>(&'a AtomicUsize);
impl Drop for Leave<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

/// Deterministic data in which every offset is distinguishable.
pub fn sample(len: usize) -> Vec<u8> {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut v = Vec::with_capacity(len + 8);
    while v.len() < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.truncate(len);
    v
}

/// A SOCKS5 proxy that records where clients want to go.
#[derive(Default)]
pub struct Socks {
    pub port: u16,
    pub targets: Mutex<Vec<String>>,
}

impl Socks {
    pub async fn start() -> Arc<Self> {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let s = Arc::new(Self { port: l.local_addr().unwrap().port(), ..Default::default() });
        let me = s.clone();
        tokio::spawn(async move {
            while let Ok((c, _)) = l.accept().await {
                tokio::spawn(me.clone().serve(c));
            }
        });
        s
    }

    async fn serve(self: Arc<Self>, mut c: TcpStream) -> Option<()> {
        use tokio::io::AsyncReadExt;
        let mut b = [0u8; 2];
        c.read_exact(&mut b).await.ok()?;
        let mut methods = vec![0; b[1] as usize];
        c.read_exact(&mut methods).await.ok()?;
        c.write_all(&[5, 0]).await.ok()?;
        let mut head = [0u8; 4];
        c.read_exact(&mut head).await.ok()?;
        let host = match head[3] {
            1 => std::net::Ipv4Addr::from(c.read_u32().await.ok()?).to_string(),
            3 => {
                let mut name = vec![0; c.read_u8().await.ok()? as usize];
                c.read_exact(&mut name).await.ok()?;
                String::from_utf8(name).ok()?
            }
            _ => return None,
        };
        let port = c.read_u16().await.ok()?;
        self.targets.lock().unwrap().push(format!("{host}:{port}"));
        let mut to = TcpStream::connect((host.as_str(), port)).await.ok()?;
        c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.ok()?;
        tokio::io::copy_bidirectional(&mut c, &mut to).await.ok().map(drop)
    }
}
