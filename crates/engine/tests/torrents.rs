//! Torrents in a swarm that only exists on this computer.

mod common;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use common::{sample, Socks};
use downdraft_engine::*;
use librqbit::{create_torrent, AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

struct Swarm {
    session: Arc<Session>,
    torrent: Vec<u8>,
    magnet: String,
    announces: Arc<AtomicUsize>,
    peer_port: u16,
    _dir: TempDir,
}

/// Seeds `files` and runs the tracker that knows the seeder.
async fn swarm(name: &str, files: &[(&str, Vec<u8>)]) -> Swarm {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(name);
    for (path, data) in files {
        let to = if path.is_empty() { root.clone() } else { root.join(path) };
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, data).unwrap();
    }
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}/announce", tracker.local_addr().unwrap().port());

    // Find a free port first; the seeder does not reveal the one it got.
    let peer_port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let options = SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: Some(ListenerOptions { listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, peer_port)), ..Default::default() }),
        ..Default::default()
    };
    let session = Session::new_with_opts(dir.path().into(), options).await.unwrap();
    let options = CreateTorrentOptions { name: Some(name), trackers: vec![url.clone()], piece_length: Some(64 * 1024) };
    let made = create_torrent(&root, options, &librqbit::spawn_utils::BlockingSpawner::new(2)).await.unwrap();
    let torrent = made.as_bytes().unwrap().to_vec();
    let out = if root.is_dir() { root } else { dir.path().into() };
    let add = AddTorrentOptions {
        output_folder: Some(out.to_string_lossy().into()),
        overwrite: true,
        disable_trackers: true,
        ..Default::default()
    };
    let handle = session.add_torrent(AddTorrent::from_bytes(torrent.clone()), Some(add)).await.unwrap().into_handle().unwrap();
    handle.wait_until_completed().await.unwrap();

    let announces = Arc::new(AtomicUsize::new(0));
    let count = announces.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = tracker.accept().await {
            count.fetch_add(1, SeqCst);
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf).await;
            let mut body = b"d8:intervali5e5:peers6:".to_vec();
            body.extend([127, 0, 0, 1]);
            body.extend(peer_port.to_be_bytes());
            body.push(b'e');
            let _ = c
                .write_all(format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes())
                .await;
            let _ = c.write_all(&body).await;
        }
    });
    let magnet = format!(
        "magnet:?xt=urn:btih:{}&dn={name}&tr={}",
        made.info_hash().as_string(),
        url.replace(':', "%3A").replace('/', "%2F")
    );
    Swarm { session, torrent, magnet, announces, peer_port, _dir: dir }
}

fn engine(dir: &Path) -> Arc<Engine> {
    let e = Engine::start(dir.join("state.json"), dir.join("dl")).unwrap();
    let mut s = e.settings();
    s.use_system_proxy = false;
    s.scan = ScanMode::Off;
    // The tests must not talk to the outside world.
    s.torrent.dht = false;
    s.retries = 1;
    e.set_settings(s).unwrap();
    e.accept_terms();
    e
}

async fn wait(e: &Engine, id: Id, what: &str, ok: impl Fn(&Item) -> bool) -> Item {
    let start = Instant::now();
    loop {
        let item = e.item(id).unwrap();
        if ok(&item) {
            return item;
        }
        assert!(start.elapsed() < Duration::from_secs(40), "timeout waiting for {what}: {item:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn finished(e: &Engine, id: Id) -> Item {
    wait(e, id, "end", |i| matches!(i.status, Status::Completed | Status::Failed)).await
}

fn source(s: &Swarm) -> NewDownload {
    NewDownload { source: Some(STANDARD.encode(&s.torrent)), ..Default::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_only_the_selected_files() {
    let (a, b, c) = (sample(700_000), sample(300_001), sample(50_000));
    let s = swarm("My Set", &[("one.bin", a.clone()), ("sub/two.bin", b), ("sub/three.bin", c.clone())]).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path());

    let probe = e.probe(&source(&s)).await.unwrap();
    assert_eq!((probe.kind, probe.files.len(), probe.total), (Kind::Torrent, 3, Some(1_050_001)));
    let select = probe.files.iter().enumerate().filter(|(_, f)| !f.path.ends_with("two.bin")).map(|(n, _)| n).collect();
    let id = e.add(vec![NewDownload { select: Some(select), ..source(&s) }], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert_eq!(item.path(), d.path().join("dl").join("My Set"));
    assert!(std::fs::read(item.path().join("one.bin")).unwrap() == a);
    assert!(std::fs::read(item.path().join("sub/three.bin")).unwrap() == c);
    assert!(!item.path().join("sub/two.bin").exists(), "an unwanted file was created");
    assert!(!item.part_path().exists() && std::fs::read_dir(d.path().join("sources")).unwrap().next().is_none());
    assert_eq!(e.probe(&source(&s)).await.unwrap().duplicate.and_then(|d| d.id), Some(id));
    s.session.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn magnet_links_find_their_contents() {
    let data = sample(500_000);
    let s = swarm("film.mkv", &[("", data.clone())]).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path());
    let new = NewDownload { url: s.magnet.clone(), ..Default::default() };
    let probe = e.probe(&new).await.unwrap();
    assert_eq!((probe.files.len(), probe.file_name.as_str(), probe.category.as_str()), (1, "film.mkv", "video"));
    assert!(probe.source.is_some());
    let id = e.add(vec![new], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    // A single file does not need a folder.
    assert!(std::fs::read(d.path().join("dl/film.mkv")).unwrap() == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_restart_and_resume() {
    let data = sample(6_000_000);
    let s = swarm("big.bin", &[("", data.clone())]).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path());
    let id = e.add(vec![NewDownload { speed_limit: 1_500_000, ..source(&s) }], true).unwrap()[0];
    let half = wait(&e, id, "some data", |i| i.downloaded > 1_000_000).await;
    assert!(half.downloaded < 6_000_000, "the speed limit has no effect");
    e.shutdown().await.unwrap();
    drop(e);
    let e = Engine::start(d.path().join("state.json"), d.path().join("dl")).unwrap();
    e.configure(id, 0, None).unwrap();
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert!(std::fs::read(item.path()).unwrap() == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn proxies_carry_everything_or_nothing_happens() {
    let data = sample(400_000);
    let s = swarm("secret.bin", &[("", data.clone())]).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path());
    let route = |proxy: String, route| {
        let mut x = e.settings();
        x.proxy_url = proxy;
        x.p2p_route = route;
        e.set_settings(x).unwrap();
    };
    // A dead proxy, an unusable VPN and a missing Tor: no way around them.
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    for r in [Route::Proxy, Route::Tor, Route::Vpn] {
        let mut x = e.settings();
        x.vpn_interface = "does not exist".into();
        e.set_settings(x).unwrap();
        route(format!("socks5://127.0.0.1:{dead}"), r);
        let id = e.add(vec![source(&s)], true).unwrap()[0];
        tokio::time::sleep(Duration::from_secs(4)).await;
        let item = e.item(id).unwrap();
        assert_ne!(item.status, Status::Completed);
        assert_eq!((item.downloaded, s.announces.load(SeqCst)), (0, 0), "{r:?} leaked");
        e.remove(&[id], true).await.unwrap();
    }
    // A working one sees the tracker as well as the peer.
    let proxy = Socks::start().await;
    route(format!("socks5://127.0.0.1:{}", proxy.port), Route::Proxy);
    let id = e.add(vec![source(&s)], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    let seen = proxy.targets.lock().unwrap().clone();
    assert!(seen.iter().any(|t| t.ends_with(&format!(":{}", s.peer_port))), "{seen:?}");
    assert!(seen.len() > s.announces.load(SeqCst), "the tracker was asked directly");
}

/// The torrent itself knows no tracker here, only the user does.
#[tokio::test(flavor = "multi_thread")]
async fn own_trackers_peers_and_playing() {
    let data = sample(9_000_000);
    let s = swarm("film.mp4", &[("", data.clone())]).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path());
    let hash = s.magnet.split("btih:").nth(1).unwrap().split('&').next().unwrap();
    let tracker =
        percent_encoding::percent_decode_str(s.magnet.split("&tr=").nth(1).unwrap()).decode_utf8().unwrap().into_owned();
    assert!(e.set_trackers(None, &["nonsense".into()]).is_err());
    let mut x = e.settings();
    // Slow enough to have a look at it.
    (x.limit_enabled, x.speed_limit) = (true, 1_500_000);
    e.set_settings(x).unwrap();
    let bare = Torrentless::strip(&s.torrent);
    let id = e.add(vec![NewDownload { source: Some(STANDARD.encode(bare)), ..Default::default() }], true).unwrap()[0];
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!((e.item(id).unwrap().downloaded, s.announces.load(SeqCst)), (0, 0));
    assert_eq!(e.set_trackers(Some(id), &[tracker.clone(), tracker.clone()]).unwrap(), std::slice::from_ref(&tracker));
    wait(&e, id, "data through the added tracker", |i| i.downloaded > 0).await;

    let detail = e.detail(id).unwrap();
    assert_eq!(detail.trackers, ["http://127.0.0.1"], "only hosts are shown");
    assert_eq!((detail.peers.len(), detail.peers[0].country.as_str()), (1, ""));
    assert_eq!(e.item(id).unwrap().info.hash, hash);
    let film = e.play(id, None).await.unwrap();
    let r =
        reqwest::Client::builder().no_proxy().build().unwrap().get(film).header("Range", "bytes=-50000").send().await.unwrap();
    assert!(r.bytes().await.unwrap() == data[data.len() - 50_000..], "the end is loaded out of order");
    assert_eq!(e.item(id).unwrap().status, Status::Active);

    // Passkeys in added trackers are never readable on the disk.
    e.set_trackers(Some(id), &["https://t.example/PASSKEY/announce".into()]).unwrap();
    e.set_trackers(None, &["https://t.example/GENERAL/announce".into()]).unwrap();
    e.shutdown().await.unwrap();
    let text = std::fs::read_to_string(d.path().join("state.json")).unwrap();
    assert!(!text.contains("PASSKEY") && !text.contains("GENERAL"));
    drop(e);
    let e = Engine::start(d.path().join("state.json"), d.path().join("dl")).unwrap();
    assert_eq!((e.trackers().len(), e.trackers_of(id).unwrap().len()), (1, 1));
}

struct Torrentless;
impl Torrentless {
    /// The same torrent without any tracker.
    fn strip(bytes: &[u8]) -> Vec<u8> {
        let at = bytes.windows(6).position(|w| w == b"4:info").unwrap();
        [b"d".as_slice(), &bytes[at..]].concat()
    }
}

/// A finished torrent is passed on, survives a restart and stops at its goal.
#[tokio::test(flavor = "multi_thread")]
async fn shares_what_is_finished() {
    let data = sample(600_000);
    let s = swarm("shared.bin", &[("", data.clone())]).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path());
    let id = e
        .add(vec![NewDownload { seed: Some(SeedRule { mode: SeedMode::Ratio, ratio: 1.0, hours: 0 }), ..source(&s) }], true)
        .unwrap()[0];
    let item = finished(&e, id).await;
    assert!(item.seeding && item.status == Status::Completed, "{item:?}");
    s.session.stop().await;
    e.shutdown().await.unwrap();
    drop(e);

    // Someone new who only knows the tracker's address of the old seeder.
    let there = tempfile::tempdir().unwrap();
    let options = SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: Some(ListenerOptions { listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, s.peer_port)), ..Default::default() }),
        ..Default::default()
    };
    let other = Session::new_with_opts(there.path().into(), options).await.unwrap();
    let add = AddTorrentOptions { disable_trackers: true, ..Default::default() };
    let handle = other.add_torrent(AddTorrent::from_bytes(s.torrent.clone()), Some(add)).await.unwrap().into_handle().unwrap();
    let e = Engine::start(d.path().join("state.json"), d.path().join("dl")).unwrap();
    tokio::time::timeout(Duration::from_secs(40), handle.wait_until_completed()).await.expect("nobody shared it").unwrap();
    let item = wait(&e, id, "the goal", |i| !i.seeding).await;
    assert!(item.uploaded >= 600_000);
    assert!(std::fs::read(item.path()).unwrap() == data, "sharing changed the file");
    e.remove(&[id], false).await.unwrap();
    assert!(!d.path().join("sources").join(format!("{id}.torrent")).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn needs_consent_and_a_valid_source() {
    let s = swarm("x.bin", &[("", sample(1000))]).await;
    let d = tempfile::tempdir().unwrap();
    let e = Engine::start(d.path().join("state.json"), d.path().join("dl")).unwrap();
    let mut forged = e.settings();
    forged.consent = Consent { version: 99, at: 1 };
    e.set_settings(forged).unwrap();
    let magnet = NewDownload { url: s.magnet.clone(), ..Default::default() };
    for new in [source(&s), magnet] {
        assert_eq!(e.add(vec![new.clone()], true).unwrap_err().code(), "consent");
        assert_eq!(e.probe(&new).await.unwrap_err().code(), "consent");
    }
    e.accept_terms();
    for bad in ["", "AAAA", "%%", &STANDARD.encode("d4:infode"), &STANDARD.encode("<nzb></nzb>")] {
        let new = NewDownload { source: Some(bad.into()), ..Default::default() };
        assert!(e.add(vec![new], true).is_err(), "{bad}");
    }
    assert!(e.items().is_empty());
}
