//! Videos from a page on this computer, loaded with the real helper programs.

mod common;

use common::{Page, Server};
use downdraft_engine::*;
use std::time::{Duration, Instant};

async fn finished(e: &Engine, id: Id) -> Item {
    let start = Instant::now();
    loop {
        let item = e.item(id).unwrap();
        if matches!(item.status, Status::Completed | Status::Failed) {
            return item;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "timeout: {item:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads yt-dlp and FFmpeg"]
async fn loads_the_video_of_a_page() {
    let d = tempfile::tempdir().unwrap();
    let e = Engine::start(d.path().join("state.json"), d.path().join("dl")).unwrap();
    let mut s = e.settings();
    s.use_system_proxy = false;
    s.scan = ScanMode::Off;
    s.retries = 1;
    e.set_settings(s).unwrap();
    let server = Server::start().await;
    let mut html = Page::new(b"<html><title>A page</title><video src=\"/clip.mp4\"></video></html>".to_vec());
    html.headers = "Content-Type: text/html\r\n".into();
    let page = server.put("/watch", html);
    let new = NewDownload { url: page.clone(), video: Some(VideoOptions::default()), ..Default::default() };

    // Without the programs it is recognized as a page and says what is missing.
    assert!(e.probe(&NewDownload { url: page.clone(), ..Default::default() }).await.unwrap().page);
    assert_eq!(e.probe(&new).await.unwrap_err().code(), "missing");
    let (a, b) = tokio::join!(e.install_component("yt-dlp"), e.install_component("ffmpeg"));
    a.and(b).unwrap();

    let clip = d.path().join("clip.mp4");
    let made = std::process::Command::new(d.path().join("components/ffmpeg/bin/ffmpeg.exe"))
        .args(["-f", "lavfi", "-i", "testsrc=d=3:s=320x240", "-f", "lavfi", "-i", "sine=d=3", "-shortest"])
        .arg(&clip)
        .output()
        .unwrap();
    assert!(made.status.success());
    let mut video = Page::new(std::fs::read(&clip).unwrap());
    video.headers = "Content-Type: video/mp4\r\n".into();
    server.put("/clip.mp4", video);

    // Found without being asked for, because the address is a page.
    let probe = e.probe(&NewDownload { url: page.clone(), ..Default::default() }).await.unwrap();
    assert_eq!((probe.kind, probe.category.as_str()), (Kind::Video, "video"), "{probe:?}");
    let id = e.add(vec![new.clone()], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert!(item.path().extension().is_some_and(|x| x == "mp4") && item.path().is_file(), "{item:?}");
    assert!(item.total.unwrap() > 1000);

    // Only the sound.
    let sound = VideoOptions { quality: "audio".into(), audio: "mp3".into(), ..Default::default() };
    let id = e.add(vec![NewDownload { video: Some(sound), ..new.clone() }], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert!(item.path().extension().is_some_and(|x| x == "mp3"), "{item:?}");

    // A dead proxy, a missing VPN and no Tor: the page never hears from us.
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut s = e.settings();
    s.proxy_url = format!("socks5://127.0.0.1:{dead}");
    s.vpn_interface = "does not exist".into();
    e.set_settings(s).unwrap();
    server.requests.lock().unwrap().clear();
    for route in [Route::Proxy, Route::Vpn, Route::Tor] {
        let with = NewDownload { route: Some(route), ..new.clone() };
        assert!(e.probe(&with).await.is_err());
        let id = e.add(vec![with], true).unwrap()[0];
        assert_eq!(finished(&e, id).await.status, Status::Failed, "{route:?}");
    }
    assert!(server.requests.lock().unwrap().is_empty(), "leaked");
}
