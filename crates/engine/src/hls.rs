//! HTTP Live Streaming (RFC 8216): on-demand playlists, plain or AES-128.

use crate::{
    file,
    http::{self, Meta, Range},
    job::Ctx,
    model::Item,
    Error, Result,
};
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use futures_util::{stream, StreamExt};
use reqwest::Response;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{atomic::Ordering::Relaxed, Arc},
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
}

#[derive(Debug)]
enum Playlist {
    Master(Url),
    Media { parts: Vec<Part>, fragmented: bool },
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

    // Audio groups with their own playlist would have to be muxed separately.
    let external_audio: Vec<&str> = lines
        .iter()
        .filter_map(|l| l.strip_prefix("#EXT-X-MEDIA:"))
        .map(attributes)
        .filter(|a| a.get("TYPE") == Some(&"AUDIO") && a.contains_key("URI"))
        .filter_map(|a| a.get("GROUP-ID").copied())
        .collect();
    let mut variants = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(a) = l.strip_prefix("#EXT-X-STREAM-INF:").map(attributes) else { continue };
        let Some(uri) = lines[i + 1..].iter().find(|l| !l.starts_with('#')) else { continue };
        let split_audio = a.get("AUDIO").is_some_and(|g| external_audio.contains(g));
        let bandwidth: u64 = a.get("BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0);
        variants.push((split_audio, bandwidth, *uri));
    }
    if !variants.is_empty() {
        let best = variants.iter().filter(|v| !v.0).max_by_key(|v| v.1);
        return Ok(Playlist::Master(join(best.ok_or(Error::Unsupported("separate audio tracks"))?.2)?));
    }

    let (mut parts, mut key, mut range, mut next_offset) = (Vec::<Part>::new(), None::<Key>, None, 0u64);
    let (mut sequence, mut ended, mut fragmented, mut map) = (0u64, false, false, None);
    for l in lines {
        if let Some(v) = l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            sequence = v.trim().parse().map_err(|_| BROKEN)?;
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
                parts.push(Part { url, range, key: key.clone(), sequence });
                fragmented = true;
            }
        } else if l.starts_with("#EXT-X-ENDLIST") {
            ended = true;
        } else if !l.starts_with('#') {
            next_offset = range.map_or(0, |(o, n)| o + n);
            parts.push(Part { url: join(l)?, range: range.take(), key: key.clone(), sequence });
            sequence += 1;
        }
    }
    if !ended {
        return Err(Error::Unsupported("live streams"));
    }
    if parts.is_empty() {
        return Err(BROKEN);
    }
    Ok(Playlist::Media { parts, fragmented })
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
    let mut base = resp.url().clone();
    let mut text = ctx.cancellable(read_text(resp)).await??;
    let mut depth = 0;
    let (parts, fragmented) = loop {
        match parse(&text, &base)? {
            Playlist::Media { parts, fragmented } => break (parts, fragmented),
            Playlist::Master(url) if depth < 3 => {
                depth += 1;
                let resp = ctx.retry(|| http::get(&ctx.client, &ctx.spec, &url, None)).await?;
                base = resp.url().clone();
                text = ctx.cancellable(read_text(resp)).await??;
            }
            Playlist::Master(_) => return Err(Error::Unsupported("invalid playlist")),
        }
    };

    let path = match known_part {
        Some(p) => p,
        None if resume => item.part_path(),
        None => {
            let name = if fragmented { name.trim_end_matches(".ts").to_owned() + ".mp4" } else { name };
            ctx.reserve(&Meta { name: name.replace(".mp4.mp4", ".mp4"), hls: true, resumable: true, ..Meta::default() }).await?
        }
    };
    let (skip, mut offset) = if resume { (item.hls_done.min(parts.len()), item.downloaded) } else { (0, 0) };
    let file = Arc::new(file::open_part(&path, None, !resume)?);
    file.set_len(offset)?;
    let live = &ctx.live;
    live.written.store(offset, Relaxed);
    live.hls_done.store(skip, Relaxed);
    let connections = ctx.fixed_connections();
    live.connections.store(connections, Relaxed);

    let keys = Keys::default();
    let (keys, count) = (&keys, parts.len());
    let mut fetched = stream::iter(parts.into_iter().skip(skip))
        .map(|p| async move { fetch_part(ctx, keys, &p).await })
        .buffered(connections as usize);
    let mut done = skip;
    while let Some(data) = fetched.next().await {
        let data = data?;
        let (f, len, at) = (file.clone(), data.len() as u64, offset);
        tokio::task::spawn_blocking(move || file::write_all_at(&f, &data, at)).await.map_err(std::io::Error::other)??;
        offset += len;
        done += 1;
        live.written.store(offset, Relaxed);
        live.hls_done.store(done, Relaxed);
        live.estimate.store((offset as f64 / done as f64 * count as f64) as u64, Relaxed);
    }
    live.connections.store(0, Relaxed);
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://cdn.example/v/index.m3u8").unwrap()
    }

    #[test]
    fn picks_best_variant_with_audio() {
        let text = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",URI=\"a.m3u8\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9000,AUDIO=\"a\"\nbest.m3u8\n\
            #EXT-X-STREAM-INF:CODECS=\"avc1,mp4a\",BANDWIDTH=800\nmid.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=100\nlow.m3u8\n";
        let Playlist::Master(u) = parse(text, &base()).unwrap() else { panic!() };
        assert_eq!(u.as_str(), "https://cdn.example/v/mid.m3u8");
    }

    #[test]
    fn parses_media_playlist() {
        let text = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-KEY:METHOD=AES-128,URI=\"k?a=1,2\",IV=0x01\n#EXTINF:4,\na.ts\n\
            #EXT-X-KEY:METHOD=NONE\n#EXTINF:4,\n#EXT-X-BYTERANGE:10@5\nb.ts\n#EXT-X-BYTERANGE:20\nb.ts\n#EXT-X-ENDLIST";
        let Playlist::Media { parts, fragmented } = parse(text, &base()).unwrap() else { panic!() };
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
        assert!(err("#EXTM3U\n#EXTINF:1,\na.ts").contains("live"));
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
