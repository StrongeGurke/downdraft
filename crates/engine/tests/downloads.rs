mod common;

use common::{sample, Page, Server};
use downdraft_engine::*;
use std::{
    path::Path,
    sync::{atomic::Ordering::SeqCst, Arc},
    time::{Duration, Instant},
};
use tempfile::TempDir;

const MB: usize = 1024 * 1024;

fn engine(dir: &Path) -> Arc<Engine> {
    let e = Engine::start(dir.join("state.json"), dir.join("dl")).unwrap();
    let mut s = e.settings();
    s.use_system_proxy = false;
    s.scan = ScanMode::Off;
    e.set_settings(s).unwrap();
    e
}

async fn setup() -> (Arc<Server>, TempDir, Arc<Engine>) {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path());
    (Server::start().await, dir, e)
}

fn url(u: &str) -> NewDownload {
    NewDownload { url: u.into(), ..Default::default() }
}

async fn wait(e: &Engine, id: Id, what: &str, ok: impl Fn(&Item) -> bool) -> Item {
    let start = Instant::now();
    loop {
        let item = e.item(id).unwrap();
        if ok(&item) {
            return item;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timeout waiting for {what}: {item:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn finished(e: &Engine, id: Id) -> Item {
    wait(e, id, "end", |i| matches!(i.status, Status::Completed | Status::Failed)).await
}

#[track_caller]
fn assert_file(item: &Item, data: &[u8]) {
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert!(std::fs::read(item.path()).unwrap() == data, "content differs");
    assert!(!item.part_path().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn segmented_download_is_complete_and_parallel() {
    let (s, _d, e) = setup().await;
    let data = sample(12 * MB + 123);
    let mut page = Page::new(data.clone());
    page.delay = Duration::from_millis(3);
    page.headers = "Content-Disposition: attachment; filename=\"my file.zip\"\r\n".into();
    let id = e.add(vec![url(&s.put("/x", page))], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_file(&item, &data);
    assert_eq!(item.file_name, "my file.zip");
    assert_eq!(item.category, "archive");
    assert!(s.peak.load(SeqCst) >= 6, "peak {}", s.peak.load(SeqCst));
    if cfg!(windows) {
        let mut zone = item.path().into_os_string();
        zone.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(zone).unwrap().contains("ZoneId=3"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn servers_without_ranges_or_length() {
    let (s, _d, e) = setup().await;
    let data = sample(3 * MB);
    let mut plain = Page::new(data.clone());
    plain.ranges = false;
    let mut chunked = plain.clone();
    chunked.chunked = true;
    let urls = [s.put("/plain.bin", plain), s.put("/chunked.bin", chunked), s.put("/empty.bin", Page::new(vec![]))];
    let ids = e.add(urls.iter().map(|u| url(u)).collect(), true).unwrap();
    for (id, want) in ids.iter().zip([&data[..], &data[..], &[]]) {
        assert_file(&finished(&e, *id).await, want);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn survives_dropped_connections_and_connection_limits() {
    let (s, _d, e) = setup().await;
    let data = sample(8 * MB);
    let mut dropping = Page::new(data.clone());
    dropping.broken = 4;
    let a = e.add(vec![url(&s.put("/drop.bin", dropping))], true).unwrap()[0];
    assert_file(&finished(&e, a).await, &data);

    let mut limited = Page::new(data.clone());
    limited.max_parallel = 2;
    limited.delay = Duration::from_millis(2);
    let b = e.add(vec![url(&s.put("/limited.bin", limited))], true).unwrap()[0];
    assert_file(&finished(&e, b).await, &data);
}

#[tokio::test(flavor = "multi_thread")]
async fn resumes_after_restarting_the_app() {
    let (s, d, e) = setup().await;
    let data = sample(16 * MB);
    let mut page = Page::new(data.clone());
    page.delay = Duration::from_millis(15);
    let id = e.add(vec![url(&s.put("/big.bin", page.clone()))], true).unwrap()[0];
    wait(&e, id, "progress", |i| i.downloaded > 6 * MB as u64).await;
    e.shutdown().await.unwrap();
    drop(e);

    page.delay = Duration::ZERO;
    s.put("/big.bin", page);
    let before = s.sent.swap(0, SeqCst);
    assert!(before < 15 * MB as u64, "test server was too fast");
    let e = Engine::start(d.path().join("state.json"), d.path().join("dl")).unwrap();
    assert!(e.item(id).unwrap().downloaded > 6 * MB as u64);
    assert_file(&finished(&e, id).await, &data);
    assert!(s.sent.load(SeqCst) < 13 * MB as u64, "started over instead of resuming");
}

/// The process may die at any time, so the list on the disk can be older than
/// the files next to it.
#[tokio::test(flavor = "multi_thread")]
async fn recognizes_its_files_after_a_crash() {
    let (s, d, e) = setup().await;
    let (state, data) = (d.path().join("state.json"), sample(8 * MB));
    let mut page = Page::new(data.clone());
    page.delay = Duration::from_millis(15);
    let id = e.add(vec![url(&s.put("/a.bin", page.clone()))], true).unwrap()[0];
    wait(&e, id, "progress", |i| i.downloaded > MB as u64).await;
    let old = std::fs::read(&state).unwrap();
    let listed: serde_json::Value = serde_json::from_slice(&old).unwrap();
    assert_eq!(listed["items"][0]["fileName"], "a.bin", "the name is stored before the file exists");
    assert_file(&finished(&e, id).await, &data);
    e.shutdown().await.unwrap();
    drop(e);

    // Killed right after the download got its final name.
    std::fs::write(&state, &old).unwrap();
    s.sent.store(0, SeqCst);
    let e = Engine::start(state.clone(), d.path().join("dl")).unwrap();
    assert_file(&finished(&e, id).await, &data);
    e.shutdown().await.unwrap();
    drop(e);
    assert_eq!(s.sent.load(SeqCst), 0, "loaded again");

    // Killed right after the partial file was created.
    let dl = d.path().join("dl");
    std::fs::rename(dl.join("a.bin"), dl.join("a.bin.ddpart")).unwrap();
    let mut early = listed;
    early["items"][0]["segments"] = serde_json::json!([]);
    std::fs::write(&state, early.to_string()).unwrap();
    let e = Engine::start(state, dl.clone()).unwrap();
    assert_file(&finished(&e, id).await, &data);
    assert_eq!(std::fs::read_dir(dl).unwrap().count(), 1, "leftovers");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_sent_when_the_chosen_way_is_missing() {
    let (s, _d, e) = setup().await;
    let file = url(&s.put("/a.zip", Page::new(sample(MB))));
    let stream = url(&s.put("/b.m3u8", Page::new(b"#EXTM3U\n".to_vec())));
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut x = e.settings();
    x.retries = 0;
    x.proxy_url = format!("socks5://127.0.0.1:{dead}");
    x.vpn_interface = "does not exist".into();
    e.set_settings(x).unwrap();
    for route in [Route::Proxy, Route::Tor, Route::Vpn] {
        // Once for these downloads only and once for everything.
        for global in [false, true] {
            let mut x = e.settings();
            x.route = if global { route } else { Route::Direct };
            e.set_settings(x).unwrap();
            let with = |d: &NewDownload| NewDownload { route: (!global).then_some(route), ..d.clone() };
            assert!(e.probe(&with(&file)).await.is_err());
            for id in e.add(vec![with(&file), with(&stream)], true).unwrap() {
                assert_eq!(finished(&e, id).await.status, Status::Failed, "{route:?}");
            }
        }
    }
    let seen = s.requests.lock().unwrap().clone();
    assert!(seen.is_empty(), "leaked: {seen:?}");
}

async fn part(url: &str, range: &str) -> Vec<u8> {
    let r = reqwest::Client::builder().no_proxy().build().unwrap().get(url).header("Range", range).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 206);
    r.bytes().await.unwrap().to_vec()
}

#[tokio::test(flavor = "multi_thread")]
async fn plays_while_it_is_still_loading() {
    let (s, _d, e) = setup().await;
    let data = sample(16 * MB);
    let mut page = Page::new(data.clone());
    page.delay = Duration::from_millis(25);
    let id = e.add(vec![NewDownload { connections: Some(2), ..url(&s.put("/film.mp4", page)) }], true).unwrap()[0];
    wait(&e, id, "progress", |i| i.downloaded > MB as u64).await;
    let film = e.play(id, None).await.unwrap();
    // The end first, as players do, then a jump into the middle.
    let tail = part(&film, "bytes=-100000").await;
    assert!(tail == data[data.len() - 100_000..]);
    let from = 7 * MB + 123;
    assert!(part(&film, &format!("bytes={from}-{}", from + 3 * MB - 1)).await == data[from..from + 3 * MB]);
    assert!(e.item(id).unwrap().status == Status::Active, "the test server was too fast");
    assert_file(&finished(&e, id).await, &data);
    let item = e.item(id).unwrap();
    assert!(item.stats.received >= data.len() as u64 / 2 && item.stats.starts == 1 && item.info.site == "127.0.0.1", "{item:?}");
    assert!(part(&e.play(id, None).await.unwrap(), "bytes=0-9").await == data[..10]);

    // Without ranges nobody can jump, and the reason is told.
    let mut page = Page::new(sample(4 * MB));
    (page.ranges, page.delay) = (false, Duration::from_millis(40));
    let id = e.add(vec![url(&s.put("/b.mp4", page))], true).unwrap()[0];
    wait(&e, id, "start", |i| i.downloaded > 0).await;
    assert_eq!(e.play(id, None).await.unwrap_err().code(), "invalid");
}

#[tokio::test(flavor = "multi_thread")]
async fn detects_a_changed_file_and_restarts() {
    let (s, _d, e) = setup().await;
    let mut page = Page::new(sample(8 * MB));
    page.delay = Duration::from_millis(20);
    let id = e.add(vec![url(&s.put("/c.bin", page.clone()))], true).unwrap()[0];
    wait(&e, id, "progress", |i| i.downloaded > MB as u64).await;
    e.pause(&[id]);
    wait(&e, id, "pause", |i| i.status == Status::Paused).await;

    let mut data = sample(8 * MB);
    data.reverse();
    let mut changed = Page::new(data.clone());
    changed.etag = "\"v2\"";
    s.put("/c.bin", changed);
    e.resume(&[id]);
    let item = finished(&e, id).await;
    assert_eq!(item.error.unwrap().code, "changed");
    e.restart(&[id]).await;
    assert_file(&wait(&e, id, "restart", |i| i.status == Status::Completed).await, &data);
}

#[tokio::test(flavor = "multi_thread")]
async fn credentials_stay_on_their_host_and_off_the_disk() {
    let (s, d, e) = setup().await;
    let other = Server::start().await;
    let data = sample(3 * MB);
    let target = other.put("/real.bin", Page::new(data.clone()));
    let mut page = Page::new(vec![]);
    page.redirect = Some(target);
    let u = s.put("/r", page).replace("http://", "http://me:s3cret@");
    let mut new = url(&u);
    new.secrets.cookie = "session=topsecret".into();
    let id = e.add(vec![new], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_file(&item, &data);
    assert!(!item.url.contains("s3cret"));

    let own = s.requests.lock().unwrap().join("").to_lowercase();
    assert!(own.contains("authorization: basic") && own.contains("session=topsecret"));
    let foreign = other.requests.lock().unwrap().join("").to_lowercase();
    assert!(!foreign.contains("authorization") && !foreign.contains("topsecret"), "{foreign}");

    e.shutdown().await.unwrap();
    let saved = std::fs::read_to_string(d.path().join("state.json")).unwrap();
    assert!(!saved.contains("s3cret") && !saved.contains("topsecret"));
    assert!(!serde_json::to_string(&item).unwrap().contains("s3cret"));
}

#[tokio::test(flavor = "multi_thread")]
async fn checks_checksums() {
    use sha2::{Digest, Sha256};
    let (s, _d, e) = setup().await;
    let data = sample(MB);
    let u = s.put("/sum.bin", Page::new(data.clone()));
    let good: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    let with = |sum: &str| NewDownload { checksum: Some(sum.into()), ..url(&u) };
    let ids = e.add(vec![with(&good), with(&"0".repeat(64))], true).unwrap();
    assert_file(&finished(&e, ids[0]).await, &data);
    assert_eq!(finished(&e, ids[1]).await.error.unwrap().code, "checksum");
    assert!(e.add(vec![with("nonsense")], true).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn respects_queues_and_speed_limit() {
    let (s, _d, e) = setup().await;
    e.save_queue(Queue { id: "night".into(), running: false, max_active: 1, ..Default::default() });
    let u = s.put("/q.bin", Page::new(sample(2 * MB)));
    let new = || NewDownload { queue: Some("night".into()), speed_limit: 4 * MB as u64, ..url(&u) };
    let ids = e.add(vec![new(), new(), new()], true).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(e.items().iter().all(|i| i.status == Status::Queued), "stopped queue must not start");

    let start = Instant::now();
    e.set_queue_running("night", true);
    while !e.items().iter().all(|i| i.status == Status::Completed) {
        assert!(e.items().iter().filter(|i| i.status == Status::Active).count() <= 1);
        assert!(start.elapsed() < Duration::from_secs(15));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // 6 MB one after another at 4 MB/s.
    assert!(start.elapsed() > Duration::from_millis(1000), "{:?}", start.elapsed());
    let names: Vec<_> = e.items().into_iter().map(|i| i.file_name).collect();
    assert_eq!(names, ["q.bin", "q (1).bin", "q (2).bin"]);

    e.remove(&ids[..1], false).await.unwrap();
    assert_eq!(e.items().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_encrypted_hls_streams() {
    use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
    let (s, _d, e) = setup().await;
    let key = [7u8; 16];
    let clear: Vec<Vec<u8>> = (0..12).map(|i| sample(100_000 + i * 17)).collect();
    let mut list = String::from("#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:3\n#EXT-X-KEY:METHOD=AES-128,URI=\"key\"\n");
    for (i, c) in clear.iter().enumerate() {
        let iv = (i as u128 + 3).to_be_bytes();
        let enc = cbc::Encryptor::<aes::Aes128>::new(&key.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(c);
        s.put(&format!("/v/{i}.ts"), Page::new(enc));
        list += &format!("#EXTINF:4,\n{i}.ts\n");
    }
    s.put("/v/key", Page::new(key.to_vec()));
    s.put("/v/hi.m3u8", Page::new((list + "#EXT-X-ENDLIST\n").into_bytes()));
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nlo.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2\nhi.m3u8\n";
    let u = s.put("/v/movie.m3u8", Page::new(master.into()));

    let probe = e.probe(&url(&u)).await.unwrap();
    assert_eq!((probe.kind, probe.file_name.as_str()), (Kind::Hls, "movie.ts"));
    let id = e.add(vec![url(&u)], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_file(&item, &clear.concat());
    assert_eq!(item.file_name, "movie.ts");
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_missing_files() {
    let (s, _d, e) = setup().await;
    let u = format!("http://127.0.0.1:{}/nope", s.port);
    assert_eq!(e.probe(&url(&u)).await.unwrap_err().code(), "expired");
    let id = e.add(vec![url(&u)], true).unwrap()[0];
    assert_eq!(finished(&e, id).await.error.unwrap().code, "expired");
    assert!(e.add(vec![url("file:///c:/windows/win.ini")], true).is_err());
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "sets off the virus scanner"]
async fn threats_are_not_kept() {
    let (s, _d, e) = setup().await;
    let mut settings = e.settings();
    settings.scan = ScanMode::All;
    e.set_settings(settings).unwrap();
    // The harmless EICAR test file, reversed so that this source is not flagged.
    let eicar: Vec<u8> = br"*H+H$!ELIF-TSET-SURIVITNA-DRADNATS-RACIE$}7)CC7)^P(45XZP\4[PA@%P!O5X".iter().rev().copied().collect();
    let bad = s.put("/invoice.txt", Page::new(eicar));
    let good = s.put("/letter.txt", Page::new(b"Dear Sir or Madam".to_vec()));
    let ids = e.add(vec![url(&bad), url(&good)], true).unwrap();
    let start = Instant::now();
    while e.items().iter().any(|i| !matches!(i.status, Status::Completed | Status::Failed)) {
        assert!(start.elapsed() < Duration::from_secs(180), "the scan takes too long");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (bad, good) = (e.item(ids[0]).unwrap(), e.item(ids[1]).unwrap());
    assert_eq!(good.status, Status::Completed);
    assert_eq!(good.scan, Some(ScanState::Clean), "is Defender running?");
    assert_eq!(bad.status, Status::Failed);
    let code = bad.error.as_ref().unwrap().code.as_str();
    assert!(matches!(code, "threatDeleted" | "threatRemoved"), "{code}");
    assert!(!bad.path().exists() && !bad.part_path().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn grows_the_connections_while_it_pays_off() {
    let (s, _d, e) = setup().await;
    let data = sample(40 * MB);
    let mut page = Page::new(data.clone());
    // Every connection is slow on its own, so more of them help.
    page.delay = Duration::from_millis(80);
    let id = e.add(vec![url(&s.put("/x.bin", page))], true).unwrap()[0];
    let item = wait(&e, id, "end", |i| matches!(i.status, Status::Completed | Status::Failed)).await;
    assert_file(&item, &data);
    let peak = s.peak.load(SeqCst);
    assert!(peak > 8 && peak <= 16, "peak {peak}");
    assert_eq!(e.host_profiles().len(), 1);
    e.clear_host_profiles();
    assert!(e.host_profiles().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_a_history_that_outlives_the_list() {
    let (s, _d, e) = setup().await;
    let link = s.put("/a.bin?access_token=topsecret", Page::new(sample(MB)));
    let new = NewDownload { url: link, tags: vec!["Linux".into(), "linux".into(), "  ".into()], ..Default::default() };
    let id = e.add(vec![new.clone()], true).unwrap()[0];
    assert_eq!(finished(&e, id).await.tags, ["Linux"]);
    let records = e.history();
    assert_eq!((records.len(), records[0].ok, records[0].size), (1, true, MB as u64));
    assert!(!records[0].url.contains("topsecret"), "{}", records[0].url);
    let file = e.item(id).unwrap().path();
    e.remove(&[id], false).await.unwrap();
    assert!(e.items().is_empty() && e.history().len() == 1 && file.exists());
    let seen = e.probe(&new).await.unwrap().duplicate.unwrap();
    assert_eq!((seen.reason, seen.certain()), (Reason::History, false));
    assert_eq!(e.summary(0).bytes, MB as u64);
    e.clear_history();
    assert!(e.history().is_empty() && file.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn focus_holds_back_and_lets_go_again() {
    let (s, _d, e) = setup().await;
    let mut settings = e.settings();
    settings.focus.speed_limit = 0;
    e.set_settings(settings).unwrap();
    e.set_focus(true);
    let mut page = Page::new(sample(8 * MB));
    page.delay = Duration::from_millis(30);
    let link = s.put("/x.bin", page);
    let low = NewDownload { priority: Priority::Low, ..url(&link) };
    let ids = e.add(vec![low, url(&link), url(&link)], true).unwrap();
    wait(&e, ids[1], "start", |i| i.status == Status::Active).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let status: Vec<Status> = e.items().iter().map(|i| i.status).collect();
    assert_eq!(status, [Status::Queued, Status::Active, Status::Queued]);
    assert!(s.peak.load(SeqCst) <= 2, "peak {}", s.peak.load(SeqCst));
    e.set_focus(false);
    for id in ids {
        assert_eq!(finished(&e, id).await.status, Status::Completed);
    }
    // What the user has chosen was never changed.
    assert_eq!((e.settings().max_active, e.settings().limit_enabled), (4, false));
}

/// Publishes a live playlist with the segments `0..count`.
fn live_playlist(s: &Server, count: usize, ended: bool) -> String {
    let mut text = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n");
    for i in 0..count {
        s.put(&format!("/live/{i}.ts"), Page::new(vec![i as u8; 1000]));
        text += &format!("#EXTINF:1,\n{i}.ts\n");
    }
    if ended {
        text += "#EXT-X-ENDLIST\n";
    }
    s.put("/live/index.m3u8", Page::new(text.into_bytes()))
}

#[tokio::test(flavor = "multi_thread")]
async fn records_a_live_stream_only_when_asked() {
    let (s, _d, e) = setup().await;
    let link = live_playlist(&s, 2, false);
    let id = e.add(vec![url(&link)], true).unwrap()[0];
    assert_eq!(finished(&e, id).await.error.unwrap().code, "unsupported");
    assert!(e.probe(&url(&link)).await.unwrap().live);

    let new = NewDownload { record: true, ..url(&link) };
    let id = e.add(vec![new.clone()], true).unwrap()[0];
    wait(&e, id, "the first pieces", |i| i.downloaded == 2000).await;
    live_playlist(&s, 4, false);
    wait(&e, id, "the new pieces", |i| i.downloaded == 4000).await;
    live_playlist(&s, 5, true);
    let want: Vec<u8> = (0..5u8).flat_map(|i| vec![i; 1000]).collect();
    assert_file(&finished(&e, id).await, &want);

    // Finishing by hand keeps what has been recorded.
    live_playlist(&s, 3, false);
    let id = e.add(vec![new], true).unwrap()[0];
    wait(&e, id, "the first pieces", |i| i.downloaded == 3000).await;
    e.finish_recording(&[id]);
    assert_file(&finished(&e, id).await, &want[..3000]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_download_follows_its_new_queue() {
    let (s, _d, e) = setup().await;
    let data = sample(4 * MB);
    let link = url(&s.put("/slow.bin", Page::new(data.clone())));
    let slow = Queue { id: "slow".into(), name: "Slow".into(), speed_limit: 100 << 10, ..e.queues()[0].clone() };
    e.save_queue(slow);
    for remove in [false, true] {
        let new = NewDownload { queue: Some("slow".into()), ..link.clone() };
        let id = e.add(vec![new], true).unwrap()[0];
        let start = Instant::now();
        while e.item(id).unwrap().status != Status::Active {
            assert!(start.elapsed() < Duration::from_secs(10));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // At the old limit this would take about forty seconds.
        match remove {
            false => e.move_to_queue(&[id], "main").unwrap(),
            true => e.remove_queue("slow").unwrap(),
        }
        assert_file(&finished(&e, id).await, &data);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_boost_lifts_limit_and_focus_for_a_while() {
    let (s, _d, e) = setup().await;
    let data = sample(2 * MB);
    let link = url(&s.put("/b.bin", Page::new(data.clone())));
    let mut x = e.settings();
    (x.limit_enabled, x.speed_limit, x.focus.active) = (true, 20 << 10, true);
    x.focus.hold_low = true;
    e.set_settings(x).unwrap();
    let id = e.add(vec![NewDownload { priority: Priority::Low, ..link }], true).unwrap()[0];
    assert_eq!(e.item(id).unwrap().status, Status::Queued);
    assert!(e.focused() && e.boost_left() == 0);
    // At the limit this would take more than a minute.
    e.boost(30);
    assert!(!e.focused() && e.boost_left() > 1700);
    assert_file(&finished(&e, id).await, &data);
    e.boost(0);
    assert!(e.focused() && e.boost_left() == 0);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn keys_move_to_another_installation_only_with_their_password() {
    let (_s, _d, old) = setup().await;
    let mut x = old.settings();
    x.accounts.push(Account { id: "a".into(), provider: "torbox".into(), ..Account::default() });
    old.set_settings(x).unwrap();
    old.set_secret("account:a", "key-of-mine").unwrap();
    let file = old.export_backup("a password of mine").unwrap();
    assert!(!file.contains("key-of-mine"));

    let (_s2, _d2, new) = setup().await;
    assert!(new.import_backup(&file, "a password of yours").is_err());
    assert!(new.settings().accounts.is_empty() && new.secrets().is_empty());
    new.import_backup(&file, "").unwrap();
    assert!(new.secrets().is_empty());
    new.import_backup(&file, "a password of mine").unwrap();
    assert_eq!(new.secrets(), ["account:a"]);
}
