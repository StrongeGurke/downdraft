//! Plays videos in a small web window, because the web view brings decoders for
//! the usual formats. It only exists while something is playing and only ever
//! sees addresses on this computer.

use crate::App;
use downdraft_engine::{Error, Id, Result, StreamInfo, StreamWish, PROVIDERS};
use downdraft_ui::text::t;
use serde::Serialize;
use std::{path::Path, sync::Mutex};
use tauri::{ipc::Invoke, AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

const LABEL: &str = "player";

/// What is playing.
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playing {
    name: String,
    /// Address of a download, empty for files in the cloud.
    url: String,
    account: String,
    reference: String,
    /// The service converts and offers other qualities.
    converts: bool,
    language: String,
    light: bool,
    /// Subtitle files found beside the video, by language and as WebVTT.
    tracks: Vec<(String, String)>,
    /// Under which key the position is remembered, empty to forget it.
    memory: String,
    texts: Vec<(&'static str, &'static str)>,
}

pub type Slot = Mutex<Playing>;

pub async fn download(app: &AppHandle, id: Id, file: Option<usize>) -> Result<()> {
    let engine = &app.state::<App>().engine;
    let url = engine.play(id, file).await?;
    let item = engine.item(id)?;
    let name = file.and_then(|n| item.files.get(n)).map(|f| f.path.rsplit(['/', '\\']).next().unwrap_or("").to_owned());
    let tracks = subtitles(&file.and_then(|n| item.files.get(n)).map_or_else(|| item.path(), |f| item.path().join(&f.path)));
    // Ids can be used again, the time of adding cannot.
    let private = item.incognito || !engine.settings().keep_history;
    // Entries from before the time was kept share it, so their name has to do.
    let added = match item.added_at {
        0 => format!("{}:{}", item.id, item.file_name),
        at => at.to_string(),
    };
    let memory = if private { String::new() } else { format!("{added}-{}", file.map_or(0, |n| n + 1)) };
    open(app, Playing { name: name.unwrap_or(item.file_name), url, memory, tracks, ..Playing::default() })
}

pub fn cloud(app: &AppHandle, account: String, reference: String, name: String) -> Result<()> {
    let settings = app.state::<App>().engine.settings();
    let provider = settings.accounts.iter().find(|a| a.id == account).map(|a| a.provider.clone());
    let converts = PROVIDERS.iter().any(|p| Some(p.id) == provider.as_deref() && p.manage);
    // The reference can be an address with a key, so it is not used.
    let memory = if settings.keep_history { format!("cloud-{name}") } else { String::new() };
    open(app, Playing { name, account, reference, converts, memory, ..Playing::default() })
}

/// `movie.vtt` and `movie.de.srt` beside `movie.mp4`.
fn subtitles(video: &Path) -> Vec<(String, String)> {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem().and_then(|s| s.to_str())) else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(String, String)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (rest, ending) = name.strip_prefix(stem)?.rsplit_once('.')?;
            // Nothing, or a language such as `.de`.
            let language = match rest.strip_prefix('.') {
                Some(l) if l.len() <= 8 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => l,
                None if rest.is_empty() => "",
                _ => return None,
            };
            let srt = ending.eq_ignore_ascii_case("srt");
            if !srt && !ending.eq_ignore_ascii_case("vtt") || e.metadata().ok()?.len() > 2 << 20 {
                return None;
            }
            let text = std::fs::read_to_string(e.path()).ok()?;
            Some((language.to_owned(), if srt { vtt(&text) } else { text }))
        })
        .collect();
    found.sort();
    found.truncate(10);
    found
}

/// SubRip differs from WebVTT in the header and the decimal comma of times.
fn vtt(srt: &str) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for line in srt.trim_start_matches('\u{feff}').lines() {
        match line.contains(" --> ") {
            true => out += &line.replace(',', "."),
            false => out += line,
        }
        out.push('\n');
    }
    out
}

fn open(app: &AppHandle, mut p: Playing) -> Result<()> {
    let state = app.state::<App>();
    let settings = state.engine.settings();
    (p.language, p.light) = (settings.language, settings.theme == "light");
    p.texts = [
        "cannotPlay",
        "quality",
        "original",
        "audioTrack",
        "subtitles",
        "no",
        "otherPlayer",
        "loading",
        "speed",
        "pip",
        "buffering",
        "subSize",
        "subSmall",
        "subMedium",
        "subLarge",
        "subBack",
        "subLoad",
    ]
    .map(|k| (k, t(k)))
    .to_vec();
    let title = format!("{} – Downdraft", p.name);
    *state.playing.lock().unwrap() = p;
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = (w.set_title(&title), w.eval("location.reload()"), w.unminimize(), w.set_focus());
        return Ok(());
    }
    let mut b = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(1040.0, 660.0)
        .min_inner_size(480.0, 340.0)
        .center()
        .on_navigation(|u| u.host_str() == Some("tauri.localhost") || u.scheme() == "tauri")
        // The usual arguments of the web view, plus the choice between the
        // sound tracks of a file.
        .additional_browser_args(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required \
             --enable-blink-features=AudioVideoTracks",
        );
    if std::env::var_os("DOWNDRAFT_DATA").is_some() {
        b = b.data_directory(state.data.join("webview"));
    }
    b.build().map(drop).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))
}

pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![playing, stream, play_external]
}

#[tauri::command]
fn playing(s: State<'_, App>) -> Playing {
    s.playing.lock().unwrap().clone()
}

/// Address of the file in the cloud in the wanted quality.
#[tauri::command]
async fn stream(s: State<'_, App>, wish: StreamWish) -> Result<StreamInfo> {
    let p = s.playing.lock().unwrap().clone();
    s.engine.stream(&p.account, &p.reference, wish).await
}

/// Hands a stream to the player the user has chosen in Windows.
#[tauri::command]
fn play_external(app: AppHandle, s: State<'_, App>, url: String) -> Result<()> {
    if !is_ours(&url) {
        return Err(Error::InvalidUrl);
    }
    let file = s.data.join("play.m3u");
    std::fs::write(&file, format!("#EXTM3U\r\n{url}\r\n"))?;
    app.opener().open_path(file.to_string_lossy(), None::<&str>).map_err(|_| Error::NotFound)
}

/// Only our own addresses, which never contain line breaks.
fn is_ours(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:").is_some_and(|r| r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/'))
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_and_converts_subtitles_beside_a_video() {
        let d = tempfile::tempdir().unwrap();
        let put = |n: &str, t: &str| std::fs::write(d.path().join(n), t).unwrap();
        put("a.mp4", "");
        put("a.de.srt", "1\n00:00:01,500 --> 00:00:02,000\nJa, gut\n");
        put("a.vtt", "WEBVTT\n");
        put("ab.vtt", "WEBVTT\n");
        put("a.notes.about.vtt", "WEBVTT\n");
        let found = super::subtitles(&d.path().join("a.mp4"));
        assert_eq!(found.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["", "de"]);
        assert!(found[1].1.starts_with("WEBVTT\n\n") && found[1].1.contains("00:00:01.500 --> 00:00:02.000\nJa, gut"));
    }

    #[test]
    fn only_own_addresses_leave_the_player() {
        assert!(super::is_ours("http://127.0.0.1:50123/ab12"));
        assert!(!super::is_ours("http://127.0.0.1.evil.example/a"));
        assert!(!super::is_ours("http://127.0.0.1:1/a\r\nfile:///c:/x"));
        assert!(!super::is_ours("https://example.org/a"));
    }
}
