//! HTTP Live Streaming (RFC 8216): plain or AES-128, finished playlists and
//! recordings of live ones. Separate sound is joined with FFmpeg, subtitles are
//! saved beside the video.

use crate::{
    components, file,
    http::{self, Meta, Range},
    job::Ctx,
    model::{Item, Stage},
    process, Error, Result,
};
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use futures_util::{stream, StreamExt};
use reqwest::Response;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{atomic::Ordering::Relaxed, Arc},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use url::Url;

const MAX_PLAYLIST: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
struct Key {
    url: Url,
    iv: Option<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq)]
struct Part {
    url: Url,
    /// `(offset, length)`
    range: Option<(u64, u64)>,
    key: Option<Key>,
    sequence: u64,
    /// Initialization of fragmented streams, not a piece of the media.
    header: bool,
}

/// A track of its own, beside the picture.
#[derive(Debug, Clone, PartialEq)]
struct Rendition {
    url: Url,
    language: String,
    default: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Variant {
    url: Url,
    bandwidth: u64,
    /// Sound that has to be loaded separately.
    audio: Vec<Rendition>,
    subtitles: Vec<Rendition>,
}

#[derive(Debug)]
struct Media {
    parts: Vec<Part>,
    fragmented: bool,
    /// Without an end mark the stream is still running.
    ended: bool,
    /// Longest segment in seconds.
    target: u64,
}

#[derive(Debug)]
enum Playlist {
    Master(Vec<Variant>),
    Media(Media),
}

fn attributes(s: &str) -> HashMap<&str, &str> {
    let (mut out, mut rest) = (HashMap::new(), s);
    while let Some((key, tail)) = rest.split_once('=') {
        let (value, next) = match tail.strip_prefix('"') {
            Some(q) => {
                let (v, n) = q.split_once('"').unwrap_or((q, ""));
                (v, n.strip_prefix(',').unwrap_or(n))
            }
            None => tail.split_once(',').unwrap_or((tail, "")),
        };
        out.insert(key.trim(), value);
        rest = next;
    }
    out
}

fn parse_iv(s: &str) -> Option<[u8; 16]> {
    let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    u128::from_str_radix(hex, 16).ok().map(u128::to_be_bytes)
}

fn byte_range(s: &str, next: u64) -> Option<(u64, u64)> {
    let (len, offset) = s.trim().split_once('@').map_or((s.trim(), None), |(l, o)| (l, Some(o)));
    Some((offset.map_or(Some(next), |o| o.parse().ok())?, len.parse().ok()?))
}

fn parse(text: &str, base: &Url) -> Result<Playlist> {
    const BROKEN: Error = Error::Unsupported("invalid playlist");
    if !text.trim_start_matches('\u{feff}').starts_with("#EXTM3U") {
        return Err(BROKEN);
    }
    let join = |u: &str| base.join(u.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https")).ok_or(BROKEN);
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();

    // Tracks with a playlist of their own, by group.
    let renditions = |kind: &str, group: Option<&&str>| -> Result<Vec<Rendition>> {
        let Some(group) = group else { return Ok(Vec::new()) };
        lines
            .iter()
            .filter_map(|l| l.strip_prefix("#EXT-X-MEDIA:"))
            .map(attributes)
            .filter(|a| a.get("TYPE") == Some(&kind) && a.get("GROUP-ID") == Some(group) && a.contains_key("URI"))
            .map(|a| {
                Ok(Rendition {
                    url: join(a["URI"])?,
                    language: a.get("LANGUAGE").unwrap_or(&"").chars().filter(char::is_ascii_alphanumeric).take(8).collect(),
                    default: a.get("DEFAULT") == Some(&"YES"),
                })
            })
            .collect()
    };
    let mut variants = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(a) = l.strip_prefix("#EXT-X-STREAM-INF:").map(attributes) else { continue };
        let Some(uri) = lines[i + 1..].iter().find(|l| !l.starts_with('#')) else { continue };
        variants.push(Variant {
            url: join(uri)?,
            bandwidth: a.get("BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0),
            audio: renditions("AUDIO", a.get("AUDIO"))?,
            subtitles: renditions("SUBTITLES", a.get("SUBTITLES"))?,
        });
    }
    if !variants.is_empty() {
        return Ok(Playlist::Master(variants));
    }

    let (mut parts, mut key, mut range, mut next_offset) = (Vec::<Part>::new(), None::<Key>, None, 0u64);
    let (mut sequence, mut ended, mut fragmented, mut map) = (0u64, false, false, None);
    let mut target = 0;
    for l in lines {
        if let Some(v) = l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            sequence = v.trim().parse().map_err(|_| BROKEN)?;
        } else if let Some(v) = l.strip_prefix("#EXT-X-TARGETDURATION:") {
            target = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("#EXT-X-BYTERANGE:") {
            range = Some(byte_range(v, next_offset).ok_or(BROKEN)?);
        } else if let Some(v) = l.strip_prefix("#EXT-X-KEY:") {
            let a = attributes(v);
            key = match a.get("METHOD").copied() {
                Some("NONE") => None,
                Some("AES-128") if a.get("KEYFORMAT").is_none_or(|f| *f == "identity") => {
                    Some(Key { url: join(a.get("URI").ok_or(BROKEN)?)?, iv: a.get("IV").and_then(|s| parse_iv(s)) })
                }
                _ => return Err(Error::Unsupported("protected content")),
            };
        } else if let Some(v) = l.strip_prefix("#EXT-X-MAP:") {
            let a = attributes(v);
            let url = join(a.get("URI").ok_or(BROKEN)?)?;
            let range = a.get("BYTERANGE").map(|r| byte_range(r, 0).ok_or(BROKEN)).transpose()?;
            if map.as_ref() != Some(&(url.clone(), range)) {
                map = Some((url.clone(), range));
                parts.push(Part { url, range, key: key.clone(), sequence, header: true });
                fragmented = true;
            }
        } else if l.starts_with("#EXT-X-ENDLIST") {
            ended = true;
        } else if !l.starts_with('#') {
            next_offset = range.map_or(0, |(o, n)| o + n);
            parts.push(Part { url: join(l)?, range: range.take(), key: key.clone(), sequence, header: false });
            sequence += 1;
        }
    }
    if parts.is_empty() && ended {
        return Err(BROKEN);
    }
    Ok(Playlist::Media(Media { parts, fragmented, ended, target }))
}

/// The best variant. Those with separate sound can only be used if it can be
/// joined with the picture.
fn pick(variants: &[Variant], can_join: bool) -> Result<&Variant> {
    let usable = variants.iter().filter(|v| can_join || v.audio.is_empty());
    usable.max_by_key(|v| v.bandwidth).ok_or(Error::Missing("ffmpeg"))
}

/// The first wish that is there, such as `de.*`, then the track marked as
/// default, then the first.
fn choose<'a>(tracks: &'a [Rendition], wishes: &str) -> Option<&'a Rendition> {
    let wanted = wishes.split(',').map(|w| w.trim().trim_end_matches(".*").to_ascii_lowercase()).filter(|w| !w.is_empty());
    let mut found = wanted.filter_map(|w| tracks.iter().find(|t| t.language.to_ascii_lowercase().starts_with(&w)));
    found.next().or_else(|| tracks.iter().find(|t| t.default)).or_else(|| tracks.first())
}

/// Puts WebVTT pieces into one file with a single header.
fn join_subtitles(pieces: &[String]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for piece in pieces {
        let piece = piece.trim_start_matches('\u{feff}').replace('\r', "");
        // The header ends at the first empty line.
        let body = match piece.starts_with("WEBVTT") {
            true => piece.split_once("\n\n").map_or("", |(_, rest)| rest),
            false => piece.as_str(),
        };
        if !body.trim().is_empty() {
            out += body.trim_end();
            out += "\n\n";
        }
    }
    out
}

/// Whether the address is a live stream. Failures count as "no".
pub(crate) async fn is_live(client: &reqwest::Client, spec: &http::Spec) -> bool {
    let look = async {
        let mut resp = http::get(client, spec, &spec.url, None).await?;
        let mut base = resp.url().clone();
        for _ in 0..3 {
            let text = read_text(resp).await?;
            match parse(&text, &base)? {
                Playlist::Media(m) => return Ok(!m.ended),
                Playlist::Master(v) => {
                    resp = http::get(client, spec, &pick(&v, true)?.url, None).await?;
                    base = resp.url().clone();
                }
            }
        }
        Ok::<_, Error>(false)
    };
    look.await.unwrap_or(false)
}

/// Turns `movie.m3u8` into the name of the resulting media file.
pub fn output_name(name: &str) -> String {
    let stem = name.strip_suffix(".m3u8").or_else(|| name.strip_suffix(".M3U8")).unwrap_or(name);
    if stem.ends_with(".ts") || stem.ends_with(".mp4") {
        stem.into()
    } else {
        format!("{stem}.ts")
    }
}

async fn read_text(mut resp: Response) -> Result<String> {
    let mut out = Vec::new();
    while let Some(c) = resp.chunk().await? {
        out.extend_from_slice(&c);
        if out.len() > MAX_PLAYLIST {
            return Err(Error::Unsupported("invalid playlist"));
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

type Keys = Mutex<HashMap<Url, Arc<[u8; 16]>>>;

async fn fetch_key(ctx: &Ctx, keys: &Keys, url: &Url) -> Result<Arc<[u8; 16]>> {
    let mut keys = keys.lock().await;
    if let Some(k) = keys.get(url) {
        return Ok(k.clone());
    }
    let bytes = ctx.retry(|| async { Ok(http::get(&ctx.client, &ctx.spec, url, None).await?.bytes().await?) }).await?;
    let key = Arc::new(<[u8; 16]>::try_from(&bytes[..]).map_err(|_| Error::Unsupported("invalid key"))?);
    keys.insert(url.clone(), key.clone());
    Ok(key)
}

async fn fetch_part(ctx: &Ctx, keys: &Keys, part: &Part) -> Result<Vec<u8>> {
    let mut data = ctx
        .retry(|| async {
            let range = part.range.map(|(o, n)| Range { start: o, end: Some(o + n), if_range: None });
            let mut resp = http::get(&ctx.client, &ctx.spec, &part.url, range).await?;
            if let Some((offset, _)) = part.range {
                if http::content_range(&resp).map(|r| r.0) != Some(offset) {
                    return Err(Error::Unsupported("server without range support"));
                }
            }
            let mut out = Vec::with_capacity(resp.content_length().unwrap_or(0).min(64 << 20) as usize);
            while let Some(c) = resp.chunk().await? {
                out.extend_from_slice(&c);
                ctx.throttle(c.len()).await?;
            }
            Ok(out)
        })
        .await?;
    if let Some(key) = &part.key {
        let secret = fetch_key(ctx, keys, &key.url).await?;
        let iv = key.iv.unwrap_or_else(|| u128::from(part.sequence).to_be_bytes());
        let n = cbc::Decryptor::<aes::Aes128>::new((&*secret).into(), &iv.into())
            .decrypt_padded_mut::<Pkcs7>(&mut data)
            .map_err(|_| Error::Unsupported("decryption failed"))?
            .len();
        data.truncate(n);
    }
    Ok(data)
}

/// Downloads all media segments in parallel and appends them in order.
/// `opened` carries over a response that turned out to be a playlist.
pub async fn run(ctx: &Ctx, item: &Item, opened: Option<(Response, PathBuf)>) -> Result<PathBuf> {
    let resume = item.hls_done > 0;
    let (resp, known_part) = match opened {
        Some((r, p)) => (r, Some(p)),
        None => (ctx.retry(|| http::get(&ctx.client, &ctx.spec, &ctx.spec.url, None)).await?, None),
    };
    let name = output_name(&Meta::read(&resp, &ctx.spec.url).name);
    let ffmpeg = components::find("ffmpeg").ok().filter(|c| c.installed(&ctx.components)).map(|c| c.path(&ctx.components));
    let mut base = resp.url().clone();
    let mut text = ctx.cancellable(read_text(resp)).await??;
    let (mut audio, mut subtitles) = (None, None);
    let mut depth = 0;
    let (address, media) = loop {
        match parse(&text, &base)? {
            Playlist::Media(media) => break (base.clone(), media),
            Playlist::Master(variants) if depth < 3 => {
                depth += 1;
                let best = pick(&variants, ffmpeg.is_some())?;
                let wishes = &ctx.settings.video.languages;
                // For sound the default is the original, which is what counts.
                audio = choose(&best.audio, "").cloned();
                subtitles = choose(&best.subtitles, wishes).filter(|_| ctx.settings.video.subtitles).cloned();
                let resp = load_playlist(ctx, &best.url).await?;
                base = resp.url().clone();
                text = ctx.cancellable(read_text(resp)).await??;
            }
            Playlist::Master(_) => return Err(Error::Unsupported("invalid playlist")),
        }
    };
    if !media.ended && !item.record {
        return Err(Error::Unsupported("live streams"));
    }
    if !media.ended && audio.is_some() {
        return Err(Error::Unsupported("live streams with separate sound"));
    }
    let fragmented = media.fragmented;
    let path = match known_part {
        Some(p) => p,
        None if resume => item.part_path(),
        None => {
            let joined = fragmented || audio.is_some();
            let name = if joined { name.trim_end_matches(".ts").to_owned() + ".mp4" } else { name };
            ctx.reserve(&Meta { name: name.replace(".mp4.mp4", ".mp4"), hls: true, resumable: true, ..Meta::default() }).await?
        }
    };
    if !media.ended {
        record(ctx, item, &path, address, media, resume).await?;
    } else {
        let audio_parts = match &audio {
            Some(track) => media_of(ctx, &track.url).await?.parts,
            None => Vec::new(),
        };
        let sound = beside(&path, "audio");
        ctx.live.split.store(!audio_parts.is_empty(), Relaxed);
        fetch_all(ctx, item, &path, &sound, media.parts, audio_parts).await?;
        if audio.is_some() {
            let tool = ffmpeg.ok_or(Error::Missing("ffmpeg"))?;
            join(ctx, &tool, &path, &sound).await?;
        }
    }
    if let Some(track) = subtitles {
        // The video is complete, so missing subtitles are no failure.
        if let Err(Error::Cancelled) = save_subtitles(ctx, &path, &track).await {
            return Err(Error::Cancelled);
        }
    }
    Ok(path)
}

/// `movie.mp4.ddpart` to `movie.mp4.ddpart.audio`.
fn beside(path: &Path, what: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(what);
    name.into()
}

async fn load_playlist(ctx: &Ctx, url: &Url) -> Result<Response> {
    ctx.retry(|| http::get(&ctx.client, &ctx.spec, url, None)).await
}

async fn media_of(ctx: &Ctx, url: &Url) -> Result<Media> {
    let resp = load_playlist(ctx, url).await?;
    let base = resp.url().clone();
    let text = ctx.cancellable(read_text(resp)).await??;
    match parse(&text, &base)? {
        Playlist::Media(media) if media.ended => Ok(media),
        _ => Err(Error::Unsupported("invalid playlist")),
    }
}

async fn append(file: &Arc<std::fs::File>, data: Vec<u8>, at: u64) -> Result<u64> {
    let (f, len) = (file.clone(), data.len() as u64);
    tokio::task::spawn_blocking(move || file::write_all_at(&f, &data, at)).await.map_err(std::io::Error::other)??;
    Ok(at + len)
}

/// Loads all segments of a finished playlist, the picture first and then the
/// sound if it comes separately.
async fn fetch_all(ctx: &Ctx, item: &Item, path: &Path, sound: &Path, picture: Vec<Part>, audio: Vec<Part>) -> Result<()> {
    let resume = item.hls_done > 0;
    let count = picture.len() + audio.len();
    let skip = if resume { item.hls_done.min(count) } else { 0 };
    // Whether the interruption came after the picture was complete.
    let in_audio = !audio.is_empty() && skip > picture.len();
    let written = if resume { item.downloaded } else { 0 };
    let picture_len = if in_audio { path.metadata()?.len() } else { written };
    let video = Arc::new(file::open_part(path, None, !resume)?);
    video.set_len(picture_len)?;
    let other = match audio.is_empty() {
        true => None,
        false => {
            let file = Arc::new(file::open_part(sound, None, !resume || !in_audio)?);
            file.set_len(written.saturating_sub(picture_len))?;
            Some(file)
        }
    };

    let live = &ctx.live;
    let mut total = written;
    let (mut video_at, mut audio_at) = (picture_len, written.saturating_sub(picture_len));
    live.written.store(total, Relaxed);
    live.hls_done.store(skip, Relaxed);
    let connections = ctx.fixed_connections();
    live.connections.store(connections, Relaxed);

    let keys = Keys::default();
    let keys = &keys;
    let split = picture.len();
    let mut fetched = stream::iter(picture.into_iter().chain(audio).skip(skip))
        .map(|p| async move { fetch_part(ctx, keys, &p).await })
        .buffered(connections as usize);
    let mut done = skip;
    while let Some(data) = fetched.next().await {
        let data = data?;
        let len = data.len() as u64;
        match &other {
            Some(file) if done >= split => audio_at = append(file, data, audio_at).await?,
            _ => video_at = append(&video, data, video_at).await?,
        }
        total += len;
        done += 1;
        live.written.store(total, Relaxed);
        live.hls_done.store(done, Relaxed);
        live.estimate.store((total as f64 / done as f64 * count as f64) as u64, Relaxed);
    }
    live.connections.store(0, Relaxed);
    Ok(())
}

/// Puts picture and sound into one file without changing either.
async fn join(ctx: &Ctx, tool: &Path, path: &Path, sound: &Path) -> Result<()> {
    ctx.live.set_stage(Stage::Converting);
    let out = beside(path, "joined.mp4");
    let mut cmd = process::command(tool);
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]);
    // Both files hold what a server has sent. Neither may turn out to be a list
    // that makes FFmpeg load something on its own, past the chosen route.
    for input in [path, sound] {
        cmd.args(["-protocol_whitelist", "file", "-format_whitelist", "mov,mpegts,aac,mp3,ac3,eac3,matroska,ogg", "-i"]);
        cmd.arg(input);
    }
    cmd.args(["-map", "0:v?", "-map", "1:a?", "-c", "copy", "-movflags", "+faststart", "-f", "mp4"]).arg(&out);
    let tree = process::Tree::new();
    let mut child = tree.spawn(&mut cmd)?;
    // Dropping the tree on cancel ends the program.
    let status = ctx.cancellable(child.wait()).await??;
    if !status.success() {
        let _ = std::fs::remove_file(&out);
        return Err(Error::Unsupported("picture and sound could not be joined"));
    }
    std::fs::rename(&out, path)?;
    let _ = std::fs::remove_file(sound);
    Ok(())
}

async fn save_subtitles(ctx: &Ctx, path: &Path, track: &Rendition) -> Result<()> {
    let media = media_of(ctx, &track.url).await?;
    let keys = Keys::default();
    let (mut pieces, mut size) = (Vec::new(), 0);
    for part in &media.parts {
        let data = fetch_part(ctx, &keys, part).await?;
        size += data.len();
        if size > MAX_PLAYLIST {
            return Err(Error::Unsupported("invalid playlist"));
        }
        pieces.push(String::from_utf8_lossy(&data).into_owned());
    }
    // `name.mp4.ddpart` becomes `name.de.vtt`.
    let video = Path::new(path.file_stem().unwrap_or_default());
    let language = if track.language.is_empty() { "sub" } else { &track.language };
    let name = format!("{}.{language}.vtt", video.file_stem().unwrap_or_default().to_string_lossy());
    let dir = path.parent().unwrap_or(Path::new(""));
    let target = dir.join(file::unique_name(dir, &name, |_| false));
    std::fs::write(&target, join_subtitles(&pieces))?;
    file::mark_of_the_web(&target);
    Ok(())
}

/// Records a running stream until it ends, the user finishes it or the longest
/// allowed time is over. `hls_done` counts the next sequence number, so that a
/// recording that is continued does not repeat anything.
async fn record(ctx: &Ctx, item: &Item, path: &Path, address: Url, first: Media, resume: bool) -> Result<()> {
    let file = Arc::new(file::open_part(path, None, !resume)?);
    let mut offset = if resume { item.downloaded } else { 0 };
    file.set_len(offset)?;
    let live = &ctx.live;
    let mut next = if resume { item.hls_done as u64 } else { 0 };
    let started = Instant::now();
    let longest = Duration::from_secs(u64::from(ctx.settings.record_hours.max(1)) * 3600);
    live.written.store(offset, Relaxed);
    live.connections.store(1, Relaxed);
    let keys = Keys::default();
    let (mut media, mut quiet, mut with_header) = (first, 0, offset > 0);
    loop {
        let fresh: Vec<Part> = media.parts.iter().filter(|p| p.sequence >= next && !p.header).cloned().collect();
        // The header of a fragmented stream belongs in front once.
        if let Some(header) = media.parts.iter().find(|p| p.header).filter(|_| !with_header && !fresh.is_empty()) {
            let data = fetch_part(ctx, &keys, header).await?;
            offset = append(&file, data, offset).await?;
            with_header = true;
        }
        quiet = if fresh.is_empty() { quiet + 1 } else { 0 };
        for part in fresh {
            if live.finish.load(Relaxed) {
                break;
            }
            // A segment that has already left the server is a gap, not the
            // end of the recording.
            match fetch_part(ctx, &keys, &part).await {
                Ok(data) => offset = append(&file, data, offset).await?,
                Err(e @ (Error::Cancelled | Error::Io(_) | Error::DiskFull)) => return Err(e),
                Err(_) => {}
            }
            next = part.sequence + 1;
            live.written.store(offset, Relaxed);
            live.hls_done.store(next as usize, Relaxed);
        }
        if media.ended || live.finish.load(Relaxed) || started.elapsed() >= longest || quiet >= 12 {
            break;
        }
        let pause = Duration::from_millis((media.target.clamp(1, 20) * 500).max(500));
        ctx.cancellable(tokio::time::sleep(pause)).await?;
        let resp = match load_playlist(ctx, &address).await {
            Ok(r) => r,
            // What has been recorded so far is worth keeping.
            Err(e @ Error::Cancelled) => return Err(e),
            Err(e) if offset == 0 => return Err(e),
            Err(_) => break,
        };
        let base = resp.url().clone();
        match parse(&ctx.cancellable(read_text(resp)).await??, &base)? {
            Playlist::Media(m) => media = m,
            Playlist::Master(_) => return Err(Error::Unsupported("invalid playlist")),
        }
    }
    live.connections.store(0, Relaxed);
    if offset == 0 {
        return Err(Error::Incomplete);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://cdn.example/v/index.m3u8").unwrap()
    }

    #[test]
    fn picks_variants_and_tracks() {
        let text = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",LANGUAGE=\"en\",DEFAULT=YES,URI=\"en.m3u8\"\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",LANGUAGE=\"de-DE\",URI=\"de.m3u8\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9000,AUDIO=\"a\"\nbest.m3u8\n\
            #EXT-X-STREAM-INF:CODECS=\"avc1,mp4a\",BANDWIDTH=800\nmid.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=100\nlow.m3u8\n";
        let Playlist::Master(v) = parse(text, &base()).unwrap() else { panic!() };
        assert_eq!(pick(&v, false).unwrap().url.as_str(), "https://cdn.example/v/mid.m3u8");
        let best = pick(&v, true).unwrap();
        assert_eq!((best.url.path(), best.audio.len()), ("/v/best.m3u8", 2));
        assert_eq!(choose(&best.audio, "").unwrap().language, "en");
        assert_eq!(choose(&best.audio, "fr.*,de.*").unwrap().language, "deDE");
        assert!(matches!(pick(&v[..1], false), Err(Error::Missing("ffmpeg"))));
    }

    #[test]
    fn joins_subtitle_pieces() {
        let pieces = [
            "WEBVTT\r\nX-TIMESTAMP-MAP=LOCAL:0\r\n\r\n00:01.000 --> 00:02.000\r\na\r\n".into(),
            "WEBVTT\n\n00:03.000 --> 00:04.000\nb\n".into(),
        ];
        assert_eq!(join_subtitles(&pieces), "WEBVTT\n\n00:01.000 --> 00:02.000\na\n\n00:03.000 --> 00:04.000\nb\n\n");
    }

    #[test]
    fn parses_media_playlist() {
        let text = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-KEY:METHOD=AES-128,URI=\"k?a=1,2\",IV=0x01\n#EXTINF:4,\na.ts\n\
            #EXT-X-KEY:METHOD=NONE\n#EXTINF:4,\n#EXT-X-BYTERANGE:10@5\nb.ts\n#EXT-X-BYTERANGE:20\nb.ts\n#EXT-X-ENDLIST";
        let Playlist::Media(Media { parts, fragmented, .. }) = parse(text, &base()).unwrap() else { panic!() };
        assert!(!fragmented);
        assert_eq!(parts[0].sequence, 7);
        let key = parts[0].key.as_ref().unwrap();
        assert_eq!((key.url.query(), key.iv.unwrap()[15]), (Some("a=1,2"), 1));
        assert_eq!((parts[1].range, parts[2].range), (Some((5, 10)), Some((15, 20))));
        assert!(parts[1].key.is_none());
    }

    #[test]
    fn rejects_what_it_cannot_do() {
        let err = |t: &str| parse(t, &base()).unwrap_err().to_string();
        let live = parse("#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:1,\na.ts", &base()).unwrap();
        assert!(matches!(live, Playlist::Media(Media { ended: false, target: 6, .. })));
        assert!(err("#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"x\"\na.ts\n#EXT-X-ENDLIST").contains("protected"));
        assert!(err("<html>").contains("invalid"));
        assert!(err("#EXTM3U\nfile:///c:/x\n#EXT-X-ENDLIST").contains("invalid"));
    }

    #[test]
    fn output_names() {
        assert_eq!(output_name("movie.m3u8"), "movie.ts");
        assert_eq!(output_name("movie.mp4.m3u8"), "movie.mp4");
    }
}

#[cfg(test)]
mod hostile {
    use super::*;

    #[test]
    fn damaged_input_never_panics() {
        let base = Url::parse("https://x.example/v/index.m3u8").unwrap();
        for sample in [
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\nlow/index.m3u8\n#EXT-X-MEDIA:TYPE=AUDIO,URI=\"a.m3u8\"\n",
            "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\",IV=0x1234\n#EXT-X-MAP:URI=\"i.mp4\",BYTERANGE=\"10@0\"\n#EXTINF:6,\n#EXT-X-BYTERANGE:100@10\ns1.ts\n#EXT-X-ENDLIST\n",
        ] {
            crate::mangle::mangle(sample.as_bytes(), |x| {
                let _ = parse(&String::from_utf8_lossy(x), &base);
            });
        }
    }
}
