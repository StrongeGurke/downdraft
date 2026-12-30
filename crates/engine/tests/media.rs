//! HLS with the real FFmpeg: joining picture and sound, and recording.

mod common;

use common::{Page, Server};
use downdraft_engine::*;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

async fn wait(e: &Engine, id: Id, what: &str, ok: impl Fn(&Item) -> bool) -> Item {
    let start = Instant::now();
    loop {
        let item = e.item(id).unwrap();
        if ok(&item) {
            return item;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "timeout waiting for {what}: {item:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn finished(e: &Engine, id: Id) -> Item {
    wait(e, id, "end", |i| matches!(i.status, Status::Completed | Status::Failed)).await
}

/// An engine with FFmpeg installed, and where the program is.
async fn setup(dir: &Path) -> (Arc<Engine>, PathBuf) {
    let e = Engine::start(dir.join("state.json"), dir.join("dl")).unwrap();
    let mut s = e.settings();
    s.use_system_proxy = false;
    s.scan = ScanMode::Off;
    s.retries = 1;
    e.set_settings(s).unwrap();
    e.install_component("ffmpeg").await.unwrap();
    let ffmpeg = find(&dir.join("components"), "ffmpeg.exe").expect("FFmpeg was installed");
    (e, ffmpeg)
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let path = e.path();
        match path.is_dir() {
            true => find(&path, name),
            false => (e.file_name() == name).then_some(path),
        }
    })
}

/// Lets FFmpeg cut a test signal into a playlist and returns the segment names.
fn cut(ffmpeg: &Path, dir: &Path, name: &str, input: &str, codec: &[&str]) -> Vec<String> {
    let done = Command::new(ffmpeg)
        .args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", input])
        .args(codec)
        .args(["-f", "hls", "-hls_time", "1", "-hls_list_size", "0", "-hls_segment_filename"])
        .arg(dir.join(format!("{name}%d.ts")))
        .arg(dir.join(format!("{name}.m3u8")))
        .status()
        .unwrap();
    assert!(done.success());
    (0..).map(|n| format!("{name}{n}.ts")).take_while(|f| dir.join(f).is_file()).collect()
}

const PICTURE: (&str, [&str; 4]) = ("testsrc=size=160x120:rate=25:duration=4", ["-c:v", "mpeg2video", "-g", "25"]);
const SOUND: (&str, [&str; 2]) = ("sine=frequency=440:duration=4", ["-c:a", "aac"]);

fn serve(s: &Server, dir: &Path, names: &[String]) {
    for name in names {
        s.put(&format!("/v/{name}"), Page::new(std::fs::read(dir.join(name)).unwrap()));
    }
}

fn list(names: &[String], ended: bool) -> Page {
    let mut text = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n");
    for name in names {
        text += &format!("#EXTINF:1,\n{name}\n");
    }
    if ended {
        text += "#EXT-X-ENDLIST\n";
    }
    Page::new(text.into_bytes())
}

const MASTER: &str = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"en\",DEFAULT=YES,URI=\"sound.m3u8\"\n\
    #EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\npicture.m3u8\n";

/// What FFmpeg says about a file.
fn streams(ffmpeg: &Path, file: &Path) -> String {
    let out = Command::new(ffmpeg).args(["-nostdin", "-hide_banner", "-i"]).arg(file).output().unwrap();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Whether the file can be played to its end without complaints.
fn decodes(ffmpeg: &Path, file: &Path) {
    let out = Command::new(ffmpeg).args(["-nostdin", "-v", "error", "-i"]).arg(file).args(["-f", "null", "-"]).output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads FFmpeg"]
async fn joins_and_records_with_the_real_ffmpeg() {
    let d = tempfile::tempdir().unwrap();
    let (e, ffmpeg) = setup(d.path()).await;
    let s = Server::start().await;
    let made = d.path().join("made");
    std::fs::create_dir(&made).unwrap();
    let picture = cut(&ffmpeg, &made, "picture", PICTURE.0, &PICTURE.1);
    let sound = cut(&ffmpeg, &made, "sound", SOUND.0, &SOUND.1);
    assert!(picture.len() >= 3 && sound.len() >= 3);
    serve(&s, &made, &picture);
    serve(&s, &made, &sound);
    s.put("/v/picture.m3u8", list(&picture, true));
    s.put("/v/sound.m3u8", list(&sound, true));
    let master = s.put("/v/movie.m3u8", Page::new(MASTER.into()));
    let new = NewDownload { url: master.clone(), ..Default::default() };

    let id = e.add(vec![new.clone()], true).unwrap()[0];
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert_eq!(item.file_name, "movie.mp4");
    let found = streams(&ffmpeg, &item.path());
    assert!(found.contains("Video:") && found.contains("Audio:"), "{found}");
    decodes(&ffmpeg, &item.path());
    assert!(!item.part_path().exists());

    // A playlist instead of sound must not make FFmpeg fetch anything.
    let trap = format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\nhttp://127.0.0.1:{}/leak.ts\n#EXT-X-ENDLIST\n", s.port);
    s.put("/v/trap.ts", Page::new(trap.into_bytes()));
    s.put("/v/sound.m3u8", list(&["trap.ts".into()], true));
    let id = e.add(vec![new], true).unwrap()[0];
    assert_eq!(finished(&e, id).await.status, Status::Failed);
    assert!(!s.requests.lock().unwrap().iter().any(|r| r.contains("leak.ts")));

    // A live stream that grows and ends.
    let live = s.put("/v/live.m3u8", list(&picture[..2], false));
    let id = e.add(vec![NewDownload { url: live, record: true, ..Default::default() }], true).unwrap()[0];
    let size = |names: &[String]| names.iter().map(|n| made.join(n).metadata().unwrap().len()).sum::<u64>();
    wait(&e, id, "the first pieces", |i| i.downloaded == size(&picture[..2])).await;
    s.put("/v/live.m3u8", list(&picture, true));
    let item = finished(&e, id).await;
    assert_eq!(item.status, Status::Completed, "{:?}", item.error);
    assert_eq!(item.downloaded, size(&picture));
    decodes(&ffmpeg, &item.path());
}
