use super::*;
use crate::model::WebRules;
use std::sync::{Arc, Mutex};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

/// Answers by path and remembers the requests.
async fn server(pages: Vec<(&'static str, u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let mut b = vec![0u8; 8192];
            let n = s.read(&mut b).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&b[..n]).into_owned();
            let path = head.split(' ').nth(1).unwrap_or("").to_owned();
            log.lock().unwrap().push(head);
            let (code, body) = pages.iter().find(|p| path.starts_with(p.0)).map_or((404, String::new()), |p| (p.1, p.2.clone()));
            let extra = if code == 302 { format!("Location: {body}\r\n") } else { String::new() };
            let _ = s
                .write_all(
                    format!("HTTP/1.1 {code} x\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                        .as_bytes(),
                )
                .await;
        }
    });
    (base, seen)
}

fn clients() -> Clients {
    let direct = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    Clients { direct, routed: None, agent: "test".into() }
}

fn indexer(kind: IndexerKind, url: &str) -> Indexer {
    Indexer { id: "i".into(), name: "I".into(), kind, url: url.into(), enabled: true, web: WebRules::default() }
}

const FEED: &str = r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel><title>x</title>
<item><title>Example &amp; Linux
 12</title><guid>1</guid><link>https://site.example/1</link><pubDate>Sat, 14 Mar 2026 10:00:00 +0000</pubDate>
<enclosure url="https://site.example/dl/1.torrent?key=SECRET" length="1000" type="application/x-bittorrent"/>
<torznab:attr name="seeders" value="12"/><torznab:attr name="peers" value="15"/><torznab:attr name="size" value="2000"/></item>
<item><title>Magnet only</title><torznab:attr name="magneturl" value="magnet:?xt=urn:btih:aa"/></item>
<item><title>Bad link</title><enclosure url="file:///c:/windows/win.ini" length="1" type="x"/></item></channel></rss>"#;

#[tokio::test]
async fn torznab_results_are_read_and_checked() {
    let (base, seen) = server(vec![("/api", 200, FEED.into())]).await;
    let i = indexer(IndexerKind::Torznab, &format!("{base}/api"));
    let r = search(&clients(), &i, "k&y", "a b&c", Topic::Audio).await.unwrap();
    assert_eq!(r.len(), 2, "a file address must never get through");
    assert_eq!(
        (r[0].title.as_str(), r[0].size, r[0].seeders, r[0].leechers),
        ("Example & Linux 12", Some(2000), Some(12), Some(3))
    );
    assert_eq!((r[0].published.as_str(), r[0].page.as_str()), ("2026-03-14", "https://site.example/1"));
    assert!(r[1].link.starts_with("magnet:?"));
    let asked = seen.lock().unwrap()[0].clone();
    assert!(asked.contains("q=a+b%26c") && asked.contains("cat=3000") && asked.contains("apikey=k%26y"), "{asked}");
}

#[tokio::test]
async fn refused_keys_and_wrong_addresses_are_told_apart() {
    let (base, _) = server(vec![
        ("/key", 200, r#"<error code="100" description="Invalid API Key"/>"#.into()),
        ("/html", 200, "<html><body>hello</body></html>".into()),
        ("/limit", 200, r#"<error code="500" description="Request limit reached"/>"#.into()),
    ])
    .await;
    let code = |p: &str| {
        let i = indexer(IndexerKind::Newznab, &format!("{base}{p}"));
        async move { test(&clients(), &i, "k").await.unwrap_err() }
    };
    assert_eq!(code("/key").await.code(), "auth");
    assert_eq!(code("/html").await.code(), "provider");
    assert!(code("/limit").await.to_string().contains("limit reached"));
}

#[tokio::test]
async fn prowlarr_answers_for_all_its_indexers() {
    let found = r#"[{"title":"A","size":5,"seeders":3,"leechers":1,"protocol":"torrent","downloadUrl":"http://127.0.0.1:9/1/download?apikey=S","indexer":"One","publishDate":"2026-01-02T03:04:05Z"},
        {"title":"B","protocol":"usenet","downloadUrl":"","guid":"magnet:?xt=urn:btih:bb","indexer":"Two"}]"#;
    let list = r#"[{"name":"One","enable":true},{"name":"Off","enable":false}]"#;
    let (base, seen) = server(vec![("/sub/api/v1/search", 200, found.into()), ("/sub/api/v1/indexer", 200, list.into())]).await;
    let i = indexer(IndexerKind::Prowlarr, &format!("{base}/sub/"));
    assert_eq!(test(&clients(), &i, "key").await.unwrap(), ["One"]);
    let r = search(&clients(), &i, "key", "x", Topic::All).await.unwrap();
    assert_eq!((r[0].source.as_str(), r[0].published.as_str(), r[0].seeders), ("One", "2026-01-02", Some(3)));
    assert!(r[1].usenet && r[1].link.starts_with("magnet:"));
    // The key travels in a header and not in the address.
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .all(|h| h.to_lowercase().contains("x-api-key: key") && !h.lines().next().unwrap().contains("key=")));
}

#[tokio::test]
async fn own_sites_are_read_with_selectors() {
    let html = r#"<table><tr class="r"><td><a class="t" href="/view/1">One <b>two</b></a></td><td><a href="magnet:?xt=urn:btih:cc" title="m">m</a></td><td>1.5 GiB</td><td>1,204</td></tr>
        <tr class="r"><td><a class="t" href="/view/2">No link</a></td></tr></table>"#;
    let (base, seen) = server(vec![("/s/", 200, html.into())]).await;
    let mut i = indexer(IndexerKind::Web, &format!("{base}/s/{{query}}/0"));
    i.web = WebRules {
        rows: "tr.r".into(),
        title: "a.t".into(),
        link: r#"a[href^="magnet:"]@href"#.into(),
        size: "td:nth-child(3)".into(),
        seeders: "td:nth-child(4)".into(),
        ..WebRules::default()
    };
    let r = search(&clients(), &i, "", "ä/b", Topic::All).await.unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].title.as_str(), r[0].size, r[0].seeders), ("One two", Some(1_610_612_736), Some(1204)));
    assert!(seen.lock().unwrap()[0].starts_with("GET /s/%C3%A4%2Fb/0 "));
    for (url, rows, title) in
        [("http://x.example/", "tr", "a"), ("http://x.example/{query}", "tr[", "a"), ("http://x.example/{query}", "tr", "")]
    {
        assert!(check_rules(
            url,
            &WebRules { rows: rows.into(), title: title.into(), link: "a@href".into(), ..WebRules::default() }
        )
        .is_err());
    }
}

#[test]
fn keys_stay_encrypted_outside_of_the_home_network() {
    assert!(check_address("http://localhost:9696", true).is_ok());
    assert!(check_address("http://192.168.0.4:9117/api", true).is_ok());
    assert!(check_address("http://nas:9696", true).is_ok());
    assert!(check_address("https://indexer.example/api", true).is_ok());
    assert!(check_address("http://indexer.example/api", false).is_ok());
    assert_eq!(check_address("http://indexer.example/api", true).unwrap_err().code(), "insecure");
    assert!(check_address("https://me:pw@indexer.example/", true).is_err());
    assert!(check_address("file:///etc/passwd", false).is_err());
    // Looks local but is not.
    for far in ["http://localhost.example.com/", "http://8.8.8.8/", "http://10.0.0.1.example/"] {
        assert!(!is_local(&Url::parse(far).unwrap()), "{far}");
    }
}

#[tokio::test]
async fn nothing_leaves_without_the_chosen_route() {
    // No routed client stands for a missing VPN.
    let i = indexer(IndexerKind::Torznab, "https://indexer.example/api");
    assert_eq!(search(&clients(), &i, "k", "x", Topic::All).await.unwrap_err().code(), "unprotected");
    // A server at home must not lead past it either.
    let (base, _) = server(vec![
        ("/dl", 302, "https://tracker.example/1.torrent".into()),
        ("/m", 302, "magnet:?xt=urn:btih:dd".into()),
        ("/f", 200, "d4:infoe".into()),
    ])
    .await;
    assert_eq!(clients().load(&format!("{base}/dl")).await.err().unwrap().code(), "unprotected");
    assert!(matches!(clients().load(&format!("{base}/m")).await.unwrap(), Loaded::Magnet(m) if m.ends_with("dd")));
    assert!(matches!(clients().load(&format!("{base}/f")).await.unwrap(), Loaded::File(f) if f == b"d4:infoe"));
}

#[test]
fn reads_sizes() {
    assert_eq!(
        [size("1.5 GiB"), size("700 MB"), size("1,024 KB"), size("12"), size("?")],
        [Some(1_610_612_736), Some(734_003_200), Some(1048), Some(12), None]
    );
    assert_eq!(size("1,234.5 MB"), Some(1_294_467_072));
}
