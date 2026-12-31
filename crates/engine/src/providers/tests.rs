//! Every provider against a stand-in that answers like its documentation.

use super::*;
use crate::model::SeedMode;
use crate::{Engine, NewDownload, Route, ScanMode, Status};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

type Answer = Box<dyn Fn(&Request) -> Option<Value> + Send + Sync>;

struct Request {
    /// `GET /path?query`
    line: String,
    auth: String,
    body: String,
}

/// Serves `/file/<name>` as data and everything else through `answer`.
async fn serve(answer: Answer) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let (seen, answer) = (log.clone(), Arc::new(answer));
    tokio::spawn(async move {
        while let Ok((c, _)) = l.accept().await {
            let (seen, answer) = (seen.clone(), answer.clone());
            tokio::spawn(async move {
                let mut c = BufReader::new(c);
                loop {
                    let mut head = String::new();
                    while !head.ends_with("\r\n\r\n") {
                        if c.read_line(&mut head).await.ok()? == 0 {
                            return None;
                        }
                    }
                    let header = |n: &str| {
                        head.lines().find_map(|l| {
                            l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.to_owned())
                        })
                    };
                    let mut body = vec![0; header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0)];
                    c.read_exact(&mut body).await.ok()?;
                    let line = head.split(" HTTP").next()?.to_owned();
                    let r = Request {
                        line,
                        auth: header("authorization").unwrap_or_default(),
                        body: String::from_utf8_lossy(&body).into_owned(),
                    };
                    seen.lock().unwrap().push(format!("{} | {}", r.line, header("cookie").unwrap_or_default()));
                    let (code, data) = if r.line.contains(" /file/") {
                        (200, r.line.clone().into_bytes())
                    } else {
                        let v = answer(&r);
                        (if v.is_some() { 200 } else { 404 }, v.unwrap_or(Value::Null).to_string().into_bytes())
                    };
                    c.write_all(format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n", data.len()).as_bytes()).await.ok()?;
                    c.write_all(&data).await.ok()?;
                }
                #[allow(unreachable_code)]
                Some(())
            });
        }
    });
    (base, log)
}

fn api(id: &str, base: &str) -> Api {
    let mut a = Api::new(reqwest::Client::builder().no_proxy().build().unwrap(), id, "secret key".into()).unwrap();
    a.redirect(Some(base.into()));
    a
}

const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Set";

/// Answers from a table of request lines.
fn table(entries: Vec<(&'static str, Value)>) -> Answer {
    let map: HashMap<&str, Value> = entries.into_iter().collect();
    Box::new(move |r| {
        let known = map.get(r.line.as_str()).cloned();
        known.filter(|_| r.auth == "Bearer secret key" || r.auth == "Token secret key" || r.line.contains("key=secret%20key"))
    })
}

#[tokio::test]
async fn every_provider_goes_from_order_to_link() {
    let link = "https://cdn.example/a%20b.bin";
    let cases: Vec<(&str, Vec<(&'static str, Value)>)> = vec![
        (
            "torbox",
            vec![
                (
                    "POST /v1/api/torrents/createtorrent",
                    json!({"success": true, "error": null, "detail": "ok", "data": {"torrent_id": 7, "hash": "x"}}),
                ),
                (
                    "GET /v1/api/torrents/mylist?bypass_cache=true&id=7",
                    json!({"success": true, "data": {"id": 7, "name": "Set", "size": 30, "progress": 1, "download_state": "uploading", "download_present": true, "airlocked": false, "files": [{"id": 0, "name": "Set/a b.bin", "size": 30}]}}),
                ),
                (
                    "GET /v1/api/torrents/requestdl?token=secret%20key&torrent_id=7&file_id=0",
                    json!({"success": true, "data": link}),
                ),
            ],
        ),
        (
            "realdebrid",
            vec![
                ("POST /rest/1.0/torrents/addMagnet", json!({"id": "R7", "uri": "x"})),
                ("POST /rest/1.0/torrents/selectFiles/R7", Value::Null),
                (
                    "GET /rest/1.0/torrents/info/R7",
                    json!({"id": "R7", "filename": "Set", "bytes": 30, "progress": 100, "status": "downloaded", "links": ["https://real-debrid.com/d/1"], "files": [{"id": 1, "path": "/Set/a b.bin", "bytes": 30, "selected": 1}, {"id": 2, "path": "/x", "bytes": 1, "selected": 0}]}),
                ),
                ("POST /rest/1.0/unrestrict/link", json!({"id": "1", "filename": "a b.bin", "filesize": 30, "download": link})),
            ],
        ),
        (
            "alldebrid",
            vec![
                (
                    "POST /v4/magnet/upload",
                    json!({"status": "success", "data": {"magnets": [{"magnet": "x", "id": 7, "ready": false}]}}),
                ),
                (
                    "POST /v4.1/magnet/status",
                    json!({"status": "success", "data": {"magnets": {"id": 7, "filename": "Set", "size": 30, "statusCode": 4}}}),
                ),
                (
                    "POST /v4/magnet/files",
                    json!({"status": "success", "data": {"magnets": [{"id": "7", "files": [{"n": "Set", "e": [{"n": "a b.bin", "s": 30, "l": "https://alldebrid.com/f/1"}]}]}]}}),
                ),
                (
                    "POST /v4/link/unlock",
                    json!({"status": "success", "data": {"link": link, "filename": "a b.bin", "filesize": 30}}),
                ),
            ],
        ),
        (
            "premiumize",
            vec![
                ("POST /api/transfer/create", json!({"status": "success", "id": "P7", "name": "Set"})),
                (
                    "GET /api/transfer/list",
                    json!({"status": "success", "transfers": [{"id": "P7", "name": "Set", "status": "finished", "progress": 1, "folder_id": "F1", "file_id": null}]}),
                ),
                (
                    "GET /api/folder/list?id=F1",
                    json!({"status": "success", "content": [{"id": "D2", "name": "Set", "type": "folder"}]}),
                ),
                (
                    "GET /api/folder/list?id=D2",
                    json!({"status": "success", "content": [{"id": "I3", "name": "a b.bin", "type": "file", "size": 30}]}),
                ),
                ("GET /api/item/details?id=I3", json!({"id": "I3", "name": "a b.bin", "size": 30, "link": link})),
            ],
        ),
        (
            "debridlink",
            vec![
                ("POST /api/v2/seedbox/add", json!({"success": true, "value": {"id": "D7", "name": "Set"}})),
                (
                    "GET /api/v2/seedbox/list?ids=D7",
                    json!({"success": true, "value": [{"id": "D7", "name": "Set", "totalSize": 30, "downloadPercent": 100, "status": 100, "files": [{"id": "D7-1", "name": "Set/a b.bin", "size": 30, "downloadUrl": link, "downloadPercent": 100}]}]}),
                ),
            ],
        ),
        (
            "offcloud",
            vec![
                ("POST /api/cloud?key=secret%20key", json!({"requestId": "O7", "fileName": "Set", "status": "created"})),
                (
                    "POST /api/cloud/status?key=secret%20key",
                    json!({"requests": {"requestId": "O7", "fileName": "a b.bin", "fileSize": 30, "status": "downloaded"}}),
                ),
                ("GET /api/cloud/explore/O7?key=secret%20key", json!([link])),
            ],
        ),
        (
            "deepbrid",
            vec![
                ("POST /api/v1/torrents/add", json!({"error": 0, "message": "OK", "id": "7"})),
                (
                    "GET /api/v1/torrents/info?id=7",
                    json!({"error": 0, "id": "7", "filename": "a b.bin", "progress": 100, "speed": "0.00 MB/s", "links": ["https://www.deepbrid.com/t?1"], "status": "downloaded"}),
                ),
                ("POST /api/v1/generate/link", json!({"error": 0, "link": link, "filename": "a b.bin"})),
            ],
        ),
        (
            "putio",
            vec![
                ("POST /v2/transfers/add", json!({"status": "OK", "transfer": {"id": 7}})),
                (
                    "GET /v2/transfers/7",
                    json!({"status": "OK", "transfer": {"id": 7, "name": "Set", "size": 30, "percent_done": 100, "status": "COMPLETED", "file_id": 9}}),
                ),
                (
                    "GET /v2/files/list?parent_id=9&per_page=1000",
                    json!({"status": "OK", "parent": {"id": 9, "name": "a b.bin", "file_type": "FILE", "size": 30}, "files": []}),
                ),
                ("GET /v2/files/9/url", json!({"status": "OK", "url": link})),
            ],
        ),
    ];
    for (id, entries) in cases {
        let (base, log) = serve(table(entries)).await;
        let api = api(id, &base);
        let step = |s: &str, e: Error| -> ! { panic!("{id} {s}: {e}, {:?}", log.lock().unwrap()) };
        let order =
            api.submit(Order::Magnet(MAGNET.into()), "", SeedMode::Never, false).await.unwrap_or_else(|e| step("submit", e));
        let r = api.status(&order).await.unwrap_or_else(|e| step("status", e));
        assert!(r.ready && !r.failed && r.files.len() == 1, "{id}: {r:?}");
        assert!((r.progress - 1.0).abs() < 0.001, "{id}: {r:?}");
        let entry = &r.entries()[0];
        if !r.files[0].path.is_empty() {
            assert!(entry.path.ends_with("a b.bin") && entry.size == 30, "{id}: {entry:?}");
        }
        let direct = api.link(&r.files[0].reference).await.unwrap_or_else(|e| step("link", e));
        assert_eq!(direct.url.as_str(), link, "{id}");
    }
}

#[tokio::test]
async fn errors_are_understood_and_never_contain_the_key() {
    let cases = [
        (
            "torbox",
            json!({"success": false, "error": "BAD_TOKEN", "detail": "The token is wrong.", "data": null}),
            "The token is wrong.",
        ),
        ("realdebrid", json!({"error": "bad_token", "error_code": 8}), "bad_token"),
        (
            "alldebrid",
            json!({"status": "error", "error": {"code": "AUTH_BAD_APIKEY", "message": "The auth apikey is invalid"}}),
            "apikey is invalid",
        ),
        ("premiumize", json!({"status": "error", "message": "Not logged in."}), "Not logged in."),
        ("debridlink", json!({"success": false, "error": "badToken"}), "badToken"),
        ("deepbrid", json!({"error": 5, "message": "Invalid key"}), "Invalid key"),
        ("putio", json!({"status": "ERROR", "error_type": "x", "error_message": "Token is invalid"}), "Token is invalid"),
        ("onefichier", json!({"status": "KO", "message": "Not authenticated"}), "Not authenticated"),
    ];
    for (id, answer, text) in cases {
        let (base, _) = serve(Box::new(move |_| Some(answer.clone()))).await;
        let e = api(id, &base).account().await.unwrap_err().to_string();
        assert!(e.contains(text) && !e.contains("secret"), "{id}: {e}");
    }
    let e = api("torbox", "http://127.0.0.1:1").link("torrents/7/0").await.unwrap_err();
    assert!(!format!("{e:?} {e}").contains("secret"), "{e:?}");
}

#[tokio::test]
async fn host_lists_and_odd_ids() {
    let (base, _) = serve(Box::new(|r| {
        Some(if r.line.contains("services") {
            json!({"status": "success", "directdl": ["host.example"], "aliases": {"host.example": ["www.h0.example", "not a host", "1.5"]}})
        } else {
            json!({"id": "../../account/delete"})
        })
    }))
    .await;
    assert_eq!(api("premiumize", &base).hosts().await.unwrap(), ["h0.example", "host.example"]);
    // Ids become part of addresses, so they must not change the path.
    assert!(api("realdebrid", &base).submit(Order::Magnet(MAGNET.into()), "", SeedMode::Never, false).await.is_err());
    let odd = Remote { files: vec![RemoteFile { path: "../../C:/x/..".into(), ..Default::default() }], ..Default::default() };
    assert!(crate::bundle::inside(std::path::Path::new("r"), &odd.entries()[0].path).is_ok());
}

/// Behaves like TorBox: the first query still reports progress.
async fn torbox_cloud() -> (String, Arc<Mutex<Vec<String>>>) {
    let state = Mutex::new((0, false));
    let base = Arc::new(Mutex::new(String::new()));
    let own = base.clone();
    let (url, log) = serve(Box::new(move |r| {
        let mut s = state.lock().unwrap();
        let ok = |d: Value| Some(json!({"success": true, "detail": "", "data": d}));
        if r.line.contains("requestdl") {
            let file = r.line.rsplit('=').next()?.to_owned();
            return ok(json!(format!("{}/file/{file}?ticket=1", own.lock().unwrap())));
        }
        if r.line.starts_with("PUT") {
            let body: Value = serde_json::from_str(&r.body).ok()?;
            // Everything that is left out would be lost.
            s.1 = body["airlocked"] == true && body["name"] == "Set" && body["tags"] == json!(["mine"]);
            return ok(Value::Null);
        }
        if r.line.starts_with("POST") {
            return ok(json!({"torrent_id": 7}));
        }
        s.0 += 1;
        let files = json!([{"id": 0, "name": "Set/one.bin", "size": 27}, {"id": 1, "name": "Set/sub/two.bin", "size": 27}]);
        ok(json!({"id": 7, "name": "Set", "size": 54, "progress": 0.5, "download_speed": 100, "download_state": "downloading",
            "download_present": s.0 > 1, "airlocked": s.1, "tags": ["mine"], "files": files}))
    }))
    .await;
    *base.lock().unwrap() = url.clone();
    (url, log)
}

fn engine(dir: &std::path::Path, base: &str) -> Arc<Engine> {
    let e = Engine::start(dir.join("state.json"), dir.join("dl")).unwrap();
    let mut s = e.settings();
    s.use_system_proxy = false;
    s.scan = ScanMode::Off;
    s.accounts = vec![crate::Account { id: "t".into(), provider: "torbox".into(), ..Default::default() }];
    e.set_settings(s).unwrap();
    e.set_secret("account:t", "secret key").unwrap();
    e.accept_terms();
    *e.provider_base.lock().unwrap() = Some(base.into());
    e
}

async fn until(e: &Engine, what: &str, ok: impl Fn(&[Item]) -> bool) -> Vec<Item> {
    let start = Instant::now();
    loop {
        let items = e.items();
        if ok(&items) {
            return items;
        }
        assert!(start.elapsed().as_secs() < 20, "timeout waiting for {what}: {items:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cloud_download_arrives_as_ordinary_files() {
    let (base, log) = torbox_cloud().await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), &base);
    let new = NewDownload { url: MAGNET.into(), account: Some("t".into()), ..Default::default() };
    e.add(vec![new], true).unwrap();
    let done = |i: &[Item]| i.len() == 2 && i.iter().all(|x| x.status == Status::Completed);
    let items = until(&e, "both files", done).await;
    assert_eq!(items[0].path(), d.path().join("dl/Set").join("one.bin"));
    assert!(std::fs::read_to_string(d.path().join("dl/Set/sub/two.bin")).unwrap().contains("/file/1"));
    // Neither the key nor the short-lived address is kept.
    e.shutdown().await.unwrap();
    let state = std::fs::read_to_string(d.path().join("state.json")).unwrap();
    assert!(!state.contains("secret key") && !state.contains("ticket") && !state.contains("token="));
    assert!(log.lock().unwrap().iter().filter(|l| l.contains("/file/")).all(|l| !l.contains("secret")));
}

#[tokio::test(flavor = "multi_thread")]
async fn can_stay_in_the_cloud_and_be_locked_there() {
    let (base, log) = torbox_cloud().await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), &base);
    let new = NewDownload { url: MAGNET.into(), account: Some("t".into()), keep: true, airlock: true, ..Default::default() };
    let id = e.add(vec![new.clone()], true).unwrap()[0];
    let items = until(&e, "the end", |i| matches!(i[0].status, Status::Completed | Status::Failed)).await;
    assert_eq!((items.len(), items[0].id, items[0].status), (1, id, Status::Completed), "{:?}", items[0].error);
    assert!(
        log.lock().unwrap().iter().any(|l| l.starts_with("PUT")) && !log.lock().unwrap().iter().any(|l| l.contains("/file/"))
    );
    assert!(!d.path().join("dl").join("Set").exists());

    // Protected routes hold for providers as well.
    let mut s = e.settings();
    (s.route, s.vpn_interface, s.retries) = (Route::Vpn, "does not exist".into(), 0);
    e.set_settings(s).unwrap();
    let before = log.lock().unwrap().len();
    assert_eq!(e.library("t").await.unwrap_err().code(), "unprotected");
    let id = e.add(vec![new], true).unwrap()[0];
    let items = until(&e, "the failure", |i| i.iter().any(|x| x.id == id && x.status == Status::Failed)).await;
    assert_eq!(items.last().unwrap().error.as_ref().unwrap().code, "unprotected");
    assert_eq!(log.lock().unwrap().len(), before, "leaked");
}

#[tokio::test(flavor = "multi_thread")]
async fn file_hosts_are_opened_through_an_account() {
    let own = Arc::new(Mutex::new(String::new()));
    let base = own.clone();
    let (url, log) = serve(Box::new(move |r| match r.line.as_str() {
        "GET /rest/1.0/hosts/domains" => Some(json!(["host.example"])),
        "POST /rest/1.0/unrestrict/link" => {
            assert!(r.body.contains("password=pw"));
            Some(json!({"filename": "Real Name.bin", "download": format!("{}/file/x", base.lock().unwrap())}))
        }
        _ => None,
    }))
    .await;
    *own.lock().unwrap() = url.clone();
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), &url);
    let mut s = e.settings();
    s.accounts[0] = crate::Account { id: "t".into(), provider: "realdebrid".into(), links: true, ..Default::default() };
    e.set_settings(s).unwrap();
    let mut new = NewDownload { url: "https://www.host.example/abc".into(), ..Default::default() };
    new.secrets.password = "pw".into();
    new.secrets.cookie = "session=private".into();
    let id = e.add(vec![new], true).unwrap()[0];
    let items = until(&e, "the end", |i| matches!(i[0].status, Status::Completed | Status::Failed)).await;
    assert_eq!((items[0].id, items[0].status), (id, Status::Completed), "{:?}", items[0].error);
    assert_eq!(items[0].file_name, "Real Name.bin");
    // Cookies of the original page stay with that page.
    assert!(!log.lock().unwrap().iter().any(|l| l.contains("private")));
}

#[tokio::test]
async fn only_documented_cache_checks_are_trusted() {
    let magnet = || Order::Magnet(MAGNET.into());
    let cases = [
        ("torbox", json!({"success": true, "data": {"h": {"name": "x"}}}), CacheState::Cached),
        ("torbox", json!({"success": true, "data": {}}), CacheState::Missing),
        ("premiumize", json!({"status": "success", "response": [true]}), CacheState::Cached),
        ("premiumize", json!({"status": "success", "response": [false]}), CacheState::Missing),
        ("premiumize", json!({"status": "success"}), CacheState::Unknown),
        ("offcloud", json!({"cachedItems": [crate::torrent::info_hash(MAGNET).unwrap().to_uppercase()]}), CacheState::Cached),
        ("offcloud", json!({"cachedItems": []}), CacheState::Missing),
        ("offcloud", json!({"surprise": true}), CacheState::Unknown),
        // An answer that does not say it worked says nothing.
        ("torbox", json!({"data": {"h": {}}}), CacheState::Unknown),
        ("premiumize", json!({"status": "success", "response": ["true"]}), CacheState::Unknown),
        ("offcloud", json!({"cachedItems": "all"}), CacheState::Unknown),
        ("realdebrid", json!({}), CacheState::Unknown),
        ("alldebrid", json!({}), CacheState::Unknown),
    ];
    for (id, answer, want) in cases {
        let (base, log) = serve(Box::new(move |_| Some(answer.clone()))).await;
        assert_eq!(api(id, &base).availability(&magnet()).await.unwrap(), want, "{id}");
        // Where there is no such call, nothing is sent at all.
        assert_eq!(log.lock().unwrap().is_empty(), ["realdebrid", "alldebrid"].contains(&id), "{id}");
    }
}

/// An account that answers cache checks with `cached` and takes any order.
async fn picky(cached: bool) -> (String, Arc<Mutex<Vec<String>>>) {
    serve(Box::new(move |r| {
        let data = if r.line.contains("checkcached") {
            if cached {
                json!({"h": {"name": "x"}})
            } else {
                json!({})
            }
        } else if r.line.contains("createtorrent") {
            assert!(r.body.contains("add_only_if_cached=true"), "{}", r.body);
            json!({"torrent_id": 7})
        } else {
            json!({"id": 7, "name": "Set", "size": 1, "download_present": true, "files": [{"id": 0, "name": "a", "size": 1}]})
        };
        Some(json!({"success": true, "detail": "", "data": data}))
    }))
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn cached_only_never_hands_over_what_is_not_cached() {
    for (cached, per_download, account) in
        [(false, None, "t"), (false, Some(true), "t"), (false, None, AUTO_ACCOUNT), (true, None, "t"), (true, None, AUTO_ACCOUNT)]
    {
        let (base, log) = picky(cached).await;
        let d = tempfile::tempdir().unwrap();
        let e = engine(d.path(), &base);
        let mut s = e.settings();
        s.cached_only = per_download.is_none();
        e.set_settings(s).unwrap();
        let new = NewDownload {
            url: MAGNET.into(),
            account: Some(account.into()),
            cached_only: per_download,
            keep: true,
            ..Default::default()
        };
        let id = e.add(vec![new], true).unwrap()[0];
        let items = until(&e, "the end", |i| matches!(i[0].status, Status::Completed | Status::Failed)).await;
        let submitted = log.lock().unwrap().iter().any(|l| l.contains("createtorrent"));
        assert_eq!((items[0].id, submitted), (id, cached), "{account} {:?}", items[0].error);
        if cached {
            assert_eq!(items[0].status, Status::Completed, "{:?}", items[0].error);
        } else {
            assert_eq!(items[0].error.as_ref().unwrap().code, "uncached");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cached_only_refuses_services_that_cannot_say() {
    let (base, log) = serve(Box::new(|_| Some(json!({})))).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), &base);
    let mut s = e.settings();
    s.cached_only = true;
    s.accounts[0].provider = "realdebrid".into();
    e.set_settings(s).unwrap();
    for account in ["t", AUTO_ACCOUNT] {
        let new = NewDownload { url: MAGNET.into(), account: Some(account.into()), ..Default::default() };
        let id = e.add(vec![new], true).unwrap()[0];
        let items = until(&e, "the failure", |i| i.iter().any(|x| x.id == id && x.status == Status::Failed)).await;
        assert_eq!(items.iter().find(|x| x.id == id).unwrap().error.as_ref().unwrap().code, "cacheUnknown");
    }
    assert!(log.lock().unwrap().is_empty());
    assert_eq!(
        e.availability(MAGNET, None).await.unwrap(),
        [Availability { account: "t".into(), state: CacheState::Unknown, ..Default::default() }]
    );
}

#[tokio::test]
async fn a_failing_cache_check_is_never_a_yes() {
    for id in ["torbox", "premiumize", "offcloud"] {
        // Not found, an answer that is no answer, and reported failures that
        // carry something that looks like a yes.
        for answer in [
            None,
            Some(json!("<html>maintenance</html>")),
            Some(json!({"success": false, "error": "BAD_TOKEN", "data": {"h": {}}})),
            Some(json!({"status": "error", "message": "x", "response": [true], "cachedItems": "x"})),
        ] {
            let (base, _) = serve(Box::new(move |_| answer.clone())).await;
            let state = api(id, &base).availability(&Order::Magnet(MAGNET.into())).await;
            assert!(!matches!(state, Ok(CacheState::Cached)), "{id}: {state:?}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cached_only_stops_when_the_check_fails() {
    for account in ["t", AUTO_ACCOUNT] {
        let (base, log) = serve(Box::new(|_| None)).await;
        let d = tempfile::tempdir().unwrap();
        let e = engine(d.path(), &base);
        let mut s = e.settings();
        (s.cached_only, s.retries) = (true, 0);
        e.set_settings(s).unwrap();
        let new = NewDownload { url: MAGNET.into(), account: Some(account.into()), keep: true, ..Default::default() };
        e.add(vec![new], true).unwrap();
        until(&e, "the failure", |i| i[0].status == Status::Failed).await;
        let log = log.lock().unwrap();
        assert!(!log.is_empty() && log.iter().all(|l| l.contains("checkcached")), "{account}: {log:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn services_are_not_contacted_past_a_missing_route() {
    let (base, log) = picky(true).await;
    let d = tempfile::tempdir().unwrap();
    let e = engine(d.path(), &base);
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut s = e.settings();
    s.proxy_url = format!("socks5://127.0.0.1:{dead}");
    s.vpn_interface = "does not exist".into();
    s.retries = 0;
    for route in [Route::Proxy, Route::Vpn, Route::Tor] {
        (s.route, s.p2p_route) = (route, route);
        e.set_settings(s.clone()).unwrap();
        // The mock is reachable directly, so a fallback would show in its log.
        let checked = e.availability(MAGNET, None).await;
        assert!(!matches!(&checked, Ok(l) if l.iter().any(|a| a.state == CacheState::Cached)), "{route:?}");
        let new = NewDownload { url: MAGNET.into(), account: Some("t".into()), keep: true, ..Default::default() };
        let id = e.add(vec![new], true).unwrap()[0];
        until(&e, "the failure", |i| i.iter().any(|x| x.id == id && x.status == Status::Failed)).await;
    }
    assert!(log.lock().unwrap().is_empty(), "{:?}", log.lock().unwrap());
}
