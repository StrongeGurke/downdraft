//! Videos and music from web pages, loaded with yt-dlp.

use crate::{
    components, http,
    job::{Ctx, Light},
    model::{FileEntry, Item, Route, Settings, Stage, VideoOptions},
    net::Router,
    process, Error, Result,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{atomic::Ordering::Relaxed, Arc},
    time::{Duration, SystemTime},
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use url::Url;

/// Sites change all the time, so an old version soon stops working.
const UPDATE_EVERY: Duration = Duration::from_secs(4 * 86_400);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Found {
    pub title: String,
    pub size: Option<u64>,
    /// Available heights in pixels, best first.
    pub heights: Vec<u32>,
    pub author: String,
    pub duration: Option<u64>,
    pub published: String,
    pub description: String,
    /// Videos of a playlist instead of a single one.
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

pub fn installed(root: &Path) -> bool {
    components::find("yt-dlp").is_ok_and(|c| c.installed(root))
}

/// A command with everything that must hold for each call.
async fn command(
    root: &Path,
    net: &Arc<Router>,
    route: Route,
    settings: &Settings,
    url: &Url,
) -> Result<tokio::process::Command> {
    let program = |id: &'static str| {
        let c = components::find(id)?;
        if c.installed(root) {
            Ok(c.path(root))
        } else {
            Err(Error::Missing(id))
        }
    };
    if settings.privacy.https_only && url.scheme() != "https" {
        return Err(Error::Insecure);
    }
    let tool = program("yt-dlp")?;
    let ffmpeg = program("ffmpeg")?;
    // Only YouTube needs to run scripts, in the sandbox of Deno.
    let host = url.host_str().unwrap_or("");
    let deno = program("deno");
    if host.ends_with("youtube.com") || host.ends_with("youtu.be") {
        deno.as_ref().map_err(|_| Error::Missing("deno"))?;
    }
    let mut c = process::command(tool);
    c.args(["--ignore-config", "--no-plugin-dirs", "--no-remote-components", "--no-cookies", "--color", "never"]);
    c.args(["--encoding", "utf-8", "--socket-timeout", "30", "--no-warnings"]);
    c.arg("--ffmpeg-location").arg(ffmpeg);
    if let Ok(deno) = deno {
        let mut a = std::ffi::OsString::from("deno:");
        a.push(deno);
        c.arg("--js-runtimes").arg(a);
    }
    if route == Route::Direct {
        if !settings.use_system_proxy {
            c.args(["--proxy", ""]);
        }
    } else {
        net.ready(route).await?;
        c.args(["--proxy", &net.socks_url(route, "video").await?]);
        // ffmpeg cannot use this proxy, so it must never load anything.
        c.args(["--downloader", "native"]);
    }
    Ok(c)
}

/// The last line that says what went wrong.
fn problem(text: &str) -> Error {
    let line = text.lines().rev().find(|l| l.contains("ERROR")).or(text.lines().last()).unwrap_or("");
    let line = line.trim().trim_start_matches("ERROR:").trim();
    if line.contains("Unsupported URL") {
        return Error::Unsupported("no video was found on this page");
    }
    Error::Provider(line.chars().filter(|c| !c.is_control()).take(300).collect())
}

pub async fn probe(root: &Path, net: &Arc<Router>, route: Route, settings: &Settings, url: &Url) -> Result<Found> {
    let mut c = command(root, net, route, settings, url).await?;
    c.args(["-J", "--flat-playlist", "--no-playlist", "--playlist-end", "500", "--"]).arg(url.as_str());
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let tree = process::Tree::new();
    let child = tree.spawn(&mut c)?;
    let out = tokio::time::timeout(Duration::from_secs(90), child.wait_with_output())
        .await
        .map_err(|_| Error::Network("the page did not answer in time".into()))??;
    if !out.status.success() {
        return Err(problem(&String::from_utf8_lossy(&out.stderr)));
    }
    parse(&serde_json::from_slice(&out.stdout).map_err(|_| Error::Unsupported("no video was found on this page"))?)
}

fn parse(v: &Value) -> Result<Found> {
    let title = |v: &Value| crate::file::sanitize(v["title"].as_str().unwrap_or("Video"));
    if v["_type"] == "playlist" {
        let entries: Vec<Entry> = v["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let url = e["webpage_url"].as_str().or(e["url"].as_str())?;
                Some(Entry { url: http::parse_url(url).ok()?.into(), title: title(e) })
            })
            .collect();
        if entries.is_empty() {
            return Err(Error::Unsupported("no video was found on this page"));
        }
        return Ok(Found { title: title(v), entries, ..Found::default() });
    }
    let mut heights: Vec<u32> =
        v["formats"].as_array().into_iter().flatten().filter_map(|f| f["height"].as_u64()).map(|h| h as u32).collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();
    let size = |f: &Value| f["filesize"].as_u64().or(f["filesize_approx"].as_f64().map(|n| n as u64));
    let parts = v["requested_formats"].as_array().map(|l| l.iter().filter_map(size).sum::<u64>());
    Ok(Found {
        title: title(v),
        size: parts.filter(|&s| s > 0).or(size(v)),
        heights,
        author: short(v["uploader"].as_str().or(v["channel"].as_str()), 120),
        duration: v["duration"].as_f64().map(|d| d as u64),
        published: short(v["upload_date"].as_str(), 8),
        description: short(v["description"].as_str(), 600),
        entries: Vec::new(),
    })
}

fn short(text: Option<&str>, n: usize) -> String {
    text.unwrap_or("").chars().filter(|c| !c.is_control() || *c == '\n').take(n).collect()
}

/// Which streams to load and what to make of them.
fn choice(o: &VideoOptions) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut add = |l: &[&str]| a.extend(l.iter().map(|s| (*s).to_owned()));
    if o.quality == "audio" {
        add(&["-f", "ba/b", "-x"]);
        if ["mp3", "m4a", "opus", "flac"].contains(&o.audio.as_str()) {
            add(&["--audio-format", &o.audio]);
        }
    } else {
        match o.quality.parse::<u32>() {
            Ok(h) => add(&["-f", &format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")]),
            Err(_) => add(&["-f", "bv*+ba/b"]),
        }
        match o.container.as_str() {
            // Plays everywhere, also in programs that know neither AV1 nor VP9.
            "mp4" => add(&["-S", "res,vcodec:h264,acodec:aac", "--merge-output-format", "mp4"]),
            "mkv" => add(&["--merge-output-format", "mkv"]),
            _ => {}
        }
        if o.subtitles {
            let clean: String = o.languages.chars().filter(|c| c.is_ascii_alphanumeric() || ".*,-".contains(*c)).collect();
            add(&["--embed-subs", "--sub-langs", if clean.is_empty() { "en.*,de.*" } else { &clean }]);
        }
    }
    if o.metadata {
        add(&["--embed-metadata"]);
    }
    if o.chapters {
        add(&["--embed-chapters"]);
    }
    a
}

/// Updates yt-dlp now, along the chosen route, and returns its version.
pub async fn update(root: &Path, net: &Arc<Router>, route: Route, settings: &Settings) -> Result<String> {
    // The address only says that this call is not about a particular site.
    let run = |args: &'static [&'static str]| async move {
        let mut c = command(root, net, route, settings, &http::parse_url("https://github.com/")?).await?;
        c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        let tree = process::Tree::new();
        let child = tree.spawn(&mut c)?;
        let out = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output())
            .await
            .map_err(|_| Error::Network("the update did not finish in time".into()))??;
        if !out.status.success() {
            return Err(problem(&String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    run(&["--update-to", "stable"]).await?;
    Ok(run(&["--version"]).await?.chars().take(40).collect())
}

/// yt-dlp replaces itself and checks the checksum of its publisher.
async fn refresh(ctx: &Ctx, url: &Url) {
    let Ok(tool) = components::find("yt-dlp") else { return };
    let stamp = ctx.components.join("yt-dlp").join(".updated");
    let last = [stamp.clone(), tool.path(&ctx.components)].iter().filter_map(|p| p.metadata().ok()?.modified().ok()).max();
    if last.and_then(|t| SystemTime::now().duration_since(t).ok()).is_none_or(|age| age < UPDATE_EVERY) {
        return;
    }
    let Ok(mut c) = command(&ctx.components, &ctx.net, ctx.route, &ctx.settings, url).await else { return };
    c.args(["--update-to", "stable"]).stdout(Stdio::null()).stderr(Stdio::null());
    let tree = process::Tree::new();
    if let Ok(mut child) = tree.spawn(&mut c) {
        let _ = tokio::time::timeout(Duration::from_secs(60), child.wait()).await;
    }
    let _ = std::fs::write(stamp, "");
}

pub async fn run(ctx: &Ctx, item: &Item) -> Result<PathBuf> {
    ctx.live.set_stage(Stage::Connecting);
    let _tor = (ctx.route == Route::Tor).then(|| ctx.net.tor.lease());
    let url = http::parse_url(&item.url)?;
    let options = item.video.clone().unwrap_or_else(|| ctx.settings.video.clone());
    ctx.cancellable(refresh(ctx, &url)).await?;
    let entry = FileEntry { path: item.file_name.clone(), size: item.total.unwrap_or(0), done: 0, selected: true };
    let (root, _) = ctx.engine()?.apply_bundle(item.id, &item.file_name, vec![entry])?;
    let _ = ctx.engine()?.save(false).await;
    std::fs::create_dir_all(&root)?;

    let mut c = ctx.retry(|| command(&ctx.components, &ctx.net, ctx.route, &ctx.settings, &url)).await?;
    c.args(["--no-playlist", "--newline", "--progress", "--progress-delta", "0.25", "--windows-filenames"]);
    c.args([
        "--progress-template",
        "download:DD|%(info.format_id)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s",
    ]);
    c.args(["--progress-template", "postprocess:DP|"]);
    // The page is read anyway, so its details cost no further request.
    c.args(["--print", "before_dl:DI|%(.{uploader,channel,duration,upload_date,description})j", "--no-simulate"]);
    c.args(["--concurrent-fragments", &ctx.fixed_connections().min(16).to_string(), "--retries", &ctx.retries.to_string()]);
    let limit = ctx.live.allowance();
    if limit > 0 {
        c.args(["--limit-rate", &limit.to_string()]);
    }
    c.args(choice(&options)).arg("-P").arg(&root).args(["-o", "%(title).150B.%(ext)s", "--"]).arg(url.as_str());
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let tree = process::Tree::new();
    let mut child = tree.spawn(&mut c)?;
    let mut lines = BufReader::new(child.stdout.take().expect("stdout is piped")).lines();
    let mut err = child.stderr.take().expect("stderr is piped");
    let errors = tokio::spawn(async move {
        let mut text = Vec::new();
        let _ = (&mut err).take(1 << 20).read_to_end(&mut text).await;
        String::from_utf8_lossy(&text).into_owned()
    });
    let mut meter = Meter::default();
    let light = ctx.clone_light();
    while let Ok(Some(line)) = ctx.cancellable(lines.next_line()).await? {
        if let Some(info) = line.strip_prefix("DI|") {
            if let Ok(f) = serde_json::from_str::<Value>(info).map_err(drop).and_then(|v| parse(&v).map_err(drop)) {
                ctx.engine()?.update_item(item.id, |i| {
                    (i.info.author, i.info.duration, i.info.published, i.info.description) =
                        (f.author, f.duration, f.published, f.description);
                });
            }
        } else if line.starts_with("DP|") {
            ctx.live.set_stage(Stage::Converting);
        } else if let Some(rest) = line.strip_prefix("DD|") {
            ctx.live.set_stage(Stage::Transfer);
            meter.read(rest, &light);
        }
    }
    let status = ctx.cancellable(child.wait()).await??;
    if !status.success() {
        return Err(problem(&errors.await.unwrap_or_default()));
    }
    Ok(root)
}

/// Picture and sound are loaded one after the other.
#[derive(Default)]
struct Meter {
    format: String,
    before: u64,
    now: u64,
}

impl Meter {
    fn read(&mut self, line: &str, ctx: &Light) {
        let mut f = line.split('|');
        let format = f.next().unwrap_or("").to_owned();
        let mut number = || f.next().and_then(|n| n.trim().parse::<f64>().ok()).map(|n| n as u64);
        let (done, exact, about) = (number().unwrap_or(0), number(), number());
        if format != self.format || done < self.now {
            self.before += self.now;
            self.now = 0;
            self.format = format;
        }
        ctx.live.received.fetch_add(done - self.now, Relaxed);
        self.now = done;
        ctx.live.written.store(self.before + done, Relaxed);
        ctx.live.estimate.fetch_max(self.before + exact.or(about).unwrap_or(done), Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_videos_and_playlists() {
        let v = json!({ "title": "A: b?", "formats": [{ "height": 720 }, { "height": 1080 }, { "height": 720 }, {}],
            "requested_formats": [{ "filesize": 100 }, { "filesize_approx": 20.5 }] });
        let f = parse(&v).unwrap();
        assert_eq!((f.title.as_str(), f.size, f.heights), ("A_ b_", Some(120), vec![1080, 720]));
        let l = json!({ "_type": "playlist", "title": "L", "entries": [{ "url": "https://x.example/1", "title": "one" }, { "url": "file:///c:/x" }] });
        assert_eq!(parse(&l).unwrap().entries, [Entry { url: "https://x.example/1".into(), title: "one".into() }]);
        assert!(matches!(problem("x\nERROR: Unsupported URL: y"), Error::Unsupported(_)));
    }

    #[test]
    fn options_cannot_smuggle_arguments() {
        let o = VideoOptions { quality: "720".into(), subtitles: true, languages: "en --exec calc".into(), ..Default::default() };
        let a = choice(&o);
        assert!(a.contains(&"bv*[height<=720]+ba/b[height<=720]/bv*+ba/b".to_owned()));
        assert!(a.contains(&"en--execcalc".to_owned()));
        assert!(a.contains(&"--embed-chapters".to_owned()));
        assert!(!choice(&VideoOptions { chapters: false, ..o.clone() }).contains(&"--embed-chapters".to_owned()));
        let o = VideoOptions { quality: "audio".into(), audio: "--exec".into(), ..Default::default() };
        assert!(!choice(&o).contains(&"--exec".to_owned()));
    }
}
