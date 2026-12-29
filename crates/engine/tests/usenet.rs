//! Usenet downloads from news servers that only exist on this computer.

mod common;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use common::sample;
use downdraft_engine::*;
use md5::{Digest, Md5};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

const ARTICLE: usize = 50_000;

/// Articles by message id.
type Articles = HashMap<String, Vec<u8>>;

#[derive(Default)]
struct News {
    port: u16,
    articles: Mutex<Articles>,
    served: AtomicUsize,
    contacts: AtomicUsize,
    delay: Duration,
}

impl News {
    async fn start(articles: Articles, delay: Duration) -> Arc<Self> {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let s =
            Arc::new(Self { port: l.local_addr().unwrap().port(), articles: Mutex::new(articles), delay, ..Default::default() });
        let me = s.clone();
        tokio::spawn(async move {
            while let Ok((c, _)) = l.accept().await {
                me.contacts.fetch_add(1, SeqCst);
                let me = me.clone();
                tokio::spawn(async move {
                    let (r, mut w) = c.into_split();
                    let mut lines = BufReader::new(r).lines();
                    w.write_all(b"200 welcome\r\n").await.ok()?;
                    while let Ok(Some(line)) = lines.next_line().await {
                        let (cmd, arg) = line.split_once(' ').unwrap_or((&line, ""));
                        let answer = match cmd {
                            "AUTHINFO" if arg == "USER me" => b"381 more\r\n".to_vec(),
                            "AUTHINFO" if arg == "PASS pw" => b"281 ok\r\n".to_vec(),
                            "AUTHINFO" => b"481 no\r\n".to_vec(),
                            "QUIT" => b"205 bye\r\n".to_vec(),
                            _ => {
                                tokio::time::sleep(me.delay).await;
                                me.served.fetch_add(1, SeqCst);
                                match me.articles.lock().unwrap().get(arg.trim_matches(['<', '>'])) {
                                    Some(body) => [b"222 body\r\n", body.as_slice()].concat(),
                                    None => b"430 no such article\r\n".to_vec(),
                                }
                            }
                        };
                        w.write_all(&answer).await.ok()?;
                    }
                    Some(())
                });
            }
        });
        s
    }

    fn server(&self, id: &str, backup: bool) -> NewsServer {
        NewsServer {
            id: id.into(),
            host: "127.0.0.1".into(),
            port: self.port,
            tls: false,
            username: "me".into(),
            connections: 3,
            backup,
            enabled: true,
        }
    }
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |mut c, b| {
        c ^= u32::from(*b);
        (0..8).for_each(|_| c = if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 });
        c
    })
}

/// Posts files: returns the NZB and the articles.
fn post(files: &[(&str, &[u8])], head: &str) -> (NewDownload, Articles) {
    let mut articles = Articles::new();
    let mut nzb = format!("<?xml version=\"1.0\"?><nzb xmlns=\"http://www.newzbin.com/DTD/2003/nzb\"><head>{head}</head>");
    for (f, (name, data)) in files.iter().enumerate() {
        let count = data.len().div_ceil(ARTICLE);
        nzb += &format!("<file poster=\"x\" date=\"1\" subject=\"[{f}] - &quot;{name}&quot; yEnc (1/{count})\"><groups><group>a.b</group></groups><segments>");
        for (n, chunk) in data.chunks(ARTICLE).enumerate() {
            let id = format!("{f}.{n}@test");
            nzb += &format!("<segment bytes=\"{}\" number=\"{}\">{id}</segment>", chunk.len() * 103 / 100, n + 1);
            let begin = n * ARTICLE;
            let mut body =
                format!("=ybegin part={} total={count} line=128 size={} name={name}\r\n", n + 1, data.len()).into_bytes();
            body.extend(format!("=ypart begin={} end={}\r\n", begin + 1, begin + chunk.len()).bytes());
            for line in chunk.chunks(128) {
                let start = body.len();
                for b in line {
                    let c = b.wrapping_add(42);
                    if matches!(c, 0 | b'\n' | b'\r' | b'=') {
                        body.extend([b'=', c.wrapping_add(64)]);
                    } else {
                        if c == b'.' && body.len() == start {
                            body.push(b'.');
                        }
                        body.push(c);
                    }
                }
                body.extend(b"\r\n");
            }
            body.extend(format!("=yend size={} part={} pcrc32={:08x}\r\n.\r\n", chunk.len(), n + 1, crc32(chunk)).bytes());
            articles.insert(id, body);
        }
        nzb += "</segments></file>";
    }
    nzb += "</nzb>";
    (NewDownload { source: Some(STANDARD.encode(nzb)), ..Default::default() }, articles)
}

/// Repair data for one file: the index and a volume with a single block.
fn par2(name: &str, data: &[u8], slice: usize) -> (Vec<u8>, Vec<u8>) {
    let md5 = |b: &[u8]| -> [u8; 16] { Md5::digest(b).into() };
    let head = md5(&data[..data.len().min(16384)]);
    let id = md5(&[&head[..], &(data.len() as u64).to_le_bytes(), name.as_bytes()].concat());
    let main = [&(slice as u64).to_le_bytes()[..], &1u32.to_le_bytes(), &id].concat();
    let set = md5(&main);
    let packet = |kind: &[u8; 16], body: &[u8]| {
        let hashed = [&set[..], kind, body].concat();
        [b"PAR2\0PKT", &(64 + body.len() as u64).to_le_bytes()[..], &md5(&hashed), &hashed].concat()
    };
    let mut padded = name.as_bytes().to_vec();
    padded.resize(name.len().next_multiple_of(4), 0);
    let desc = [&id[..], &md5(data), &head, &(data.len() as u64).to_le_bytes(), &padded].concat();
    let mut sums = id.to_vec();
    // The recovery block with exponent 0 is the XOR of all slices.
    let mut recovery = vec![0u8; slice];
    for part in data.chunks(slice) {
        let mut block = part.to_vec();
        block.resize(slice, 0);
        sums.extend(md5(&block));
        sums.extend(crc32(&block).to_le_bytes());
        recovery.iter_mut().zip(&block).for_each(|(r, b)| *r ^= b);
    }
    let index =
        [packet(b"PAR 2.0\0Main\0\0\0\0", &main), packet(b"PAR 2.0\0FileDesc", &desc), packet(b"PAR 2.0\0IFSC\0\0\0\0", &sums)]
            .concat();
    let volume = [index.clone(), packet(b"PAR 2.0\0RecvSlic", &[&0u32.to_le_bytes()[..], &recovery].concat())].concat();
    (index, volume)
}

fn engine(dir: &Path, servers: Vec<NewsServer>) -> Arc<Engine> {
    let e = Engine::start(dir.join("state.json"), dir.join("dl")).unwrap();
    let mut s = e.settings();
    s.use_system_proxy = false;
    s.scan = ScanMode::Off;
    s.retries = 1;
    let ids: Vec<_> = servers.iter().map(|s| format!("news:{}", s.id)).collect();
    s.usenet.servers = servers;
    e.set_settings(s).unwrap();
    ids.iter().for_each(|k| e.set_secret(k, "pw").unwrap());
    e.accept_terms();
    e
}

async fn finished(e: &Engine, id: Id) -> Item {
    let start = Instant::now();
    loop {
        let item = e.item(id).unwrap();
        if matches!(item.status, Status::Completed | Status::Failed) {
            return item;
        }
        assert!(start.elapsed() < Duration::from_secs(40), "timeout: {item:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn backup_server_fills_the_gaps() {
    let (a, b) = (sample(420_000), sample(130_000));
    let (new, all) = post(&[("a.bin", &a), ("b.bin", &b)], "<meta type=\"title\">My Post</meta>");
    let mut incomplete = all.clone();
    for id in ["0.3@test", "0.8@test", "1.1@test"] {
        incomplete.remove(id).unwrap();
    }
    let (main, backup) = (News::start(incomplete, Duration::ZERO).await, News::start(all, Duration::ZERO).await);
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), vec![backup.server("b", true), main.server("a", false)]);
    e.check_news(&main.server("a", false), None).await.unwrap();
    assert!(e.check_news(&main.server("a", false), Some("wrong")).await.is_err());

    let probe = e.probe(&new).await.unwrap();
    assert_eq!((probe.kind, probe.file_name.as_str(), probe.files.len()), (Kind::Usenet, "My Post", 2));
    let id = e.add(vec![new], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert!(std::fs::read(d.path().join("dl/My Post/a.bin")).unwrap() == a);
    assert!(std::fs::read(d.path().join("dl/My Post/b.bin")).unwrap() == b);
    assert_eq!(backup.served.load(SeqCst), 3, "the backup server is only for gaps");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_sent_when_the_chosen_way_is_missing() {
    let (new, all) = post(&[("a.bin", &sample(1000))], "");
    let news = News::start(all, Duration::ZERO).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), vec![news.server("a", false)]);
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    for route in [Route::Proxy, Route::Tor, Route::Vpn] {
        let mut x = e.settings();
        x.proxy_url = format!("socks5://127.0.0.1:{dead}");
        x.vpn_interface = "does not exist".into();
        x.p2p_route = route;
        e.set_settings(x).unwrap();
        assert!(e.check_news(&news.server("a", false), None).await.is_err());
        let id = e.add(vec![new.clone()], true).unwrap()[0];
        assert_eq!(finished(&e, id).await.status, Status::Failed, "{route:?}");
    }
    assert_eq!(news.contacts.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn repairs_damage_and_restores_names() {
    let data = sample(400_000);
    let (index, volume) = par2("holiday.bin", &data, 100_000);
    // Posted under a meaningless name; one article is gone for good.
    let files: [(&str, &[u8]); 3] = [("x91k.bin", &data), ("holiday.par2", &index), ("holiday.vol00+01.par2", &volume)];
    let (new, mut articles) = post(&files, "");
    articles.remove("0.4@test").unwrap();
    let news = News::start(articles, Duration::ZERO).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), vec![news.server("a", false)]);
    let id = e.add(vec![new], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert_eq!(item.path(), d.path().join("dl").join("holiday.bin"));
    assert!(std::fs::read(item.path()).unwrap() == data);

    // Without damage the volume is never requested.
    let (new, articles) = post(&files, "");
    let count = articles.keys().filter(|k| !k.starts_with("2.")).count();
    let news = News::start(articles, Duration::ZERO).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), vec![news.server("a", false)]);
    let id = e.add(vec![new], true).unwrap()[0];
    assert_eq!(finished(&e, id).await.status, Status::Completed);
    assert_eq!(news.served.load(SeqCst), count);
}

#[tokio::test(flavor = "multi_thread")]
async fn incomplete_posts_fail_and_resume_where_they_stopped() {
    let data = sample(1_000_000);
    let (new, all) = post(&[("a.bin", &data)], "");
    let mut some = all.clone();
    some.remove("0.7@test").unwrap();
    let news = News::start(some, Duration::ZERO).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), vec![news.server("a", false)]);
    let id = e.add(vec![new], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.error.unwrap().code, "incomplete");
    // The missing article turns up later; the others are not fetched again.
    *news.articles.lock().unwrap() = all;
    let before = news.served.load(SeqCst);
    e.resume(&[id]);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert!(std::fs::read(item.path()).unwrap() == data);
    assert_eq!(news.served.load(SeqCst) - before, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn unpacks_protected_archives() {
    let tool = Path::new("C:/Program Files/7-Zip/7z.exe");
    if !tool.is_file() {
        return eprintln!("7-Zip is not installed, skipped");
    }
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("inside.txt"), sample(300_000)).unwrap();
    let made = std::process::Command::new(tool)
        .args(["a", "-pgeheim", "-v100k", "-mhe=on", "set.7z", "inside.txt"])
        .current_dir(d.path())
        .output();
    assert!(made.unwrap().status.success());
    let parts: Vec<(String, Vec<u8>)> = (1..=9)
        .map(|n| format!("set.7z.{n:03}"))
        .filter_map(|n| Some((n.clone(), std::fs::read(d.path().join(&n)).ok()?)))
        .collect();
    assert!(parts.len() > 2);
    let files: Vec<(&str, &[u8])> = parts.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let (new, articles) = post(&files, "<meta type=\"title\">set</meta><meta type=\"password\">geheim</meta>");
    let news = News::start(articles, Duration::ZERO).await;
    let e = engine(d.path(), vec![news.server("a", false)]);
    let id = e.add(vec![new], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    // The archives have been cleaned up, so one file is left.
    assert!(std::fs::read(d.path().join("dl/inside.txt")).unwrap() == sample(300_000), "{:?}", item.path());
}
