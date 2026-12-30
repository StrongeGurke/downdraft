//! Logos of websites that are not part of the program.
//!
//! They are only fetched if the user has turned that on, always from the site
//! itself and never from a service that collects them, and along the route of
//! the download. Everything is kept, also that a site has none.

use crate::{http, model::Logos, Error, Result};
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use url::Url;

const MAX_BYTES: usize = 512 << 10;
const KEEP: Duration = Duration::from_secs(60 * 86_400);
/// Side of the stored picture.
const SIDE: u32 = 64;

fn file(cache: &Path, host: &str) -> PathBuf {
    let hash = Sha256::digest(host.as_bytes());
    // The names of the files do not tell which sites were visited.
    cache.join(hash.iter().take(16).map(|b| format!("{b:02x}")).collect::<String>())
}

/// What is stored: `Some(None)` means the site has no logo.
pub fn stored(cache: &Path, host: &str) -> Option<Option<Vec<u8>>> {
    let path = file(cache, host);
    let age = SystemTime::now().duration_since(path.metadata().ok()?.modified().ok()?).unwrap_or_default();
    if age > KEEP {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some((!bytes.is_empty()).then_some(bytes))
}

/// Whether a site may be asked. `contacted` is true if the download itself
/// comes from there, so it learns nothing new.
pub fn allowed(mode: Logos, contacted: bool, private: bool) -> bool {
    !private && (mode == Logos::All || mode == Logos::Contacted && contacted)
}

pub fn clear(cache: &Path) {
    for f in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
}

/// Fetches the logo of a site and stores the result.
pub async fn fetch(client: &Client, agent: &str, cache: &Path, host: &str) -> Result<Option<Vec<u8>>> {
    let found = ask(client, agent, &format!("https://{host}")).await;
    // Without an answer it is tried again next time.
    let found = match found {
        Ok(f) => f,
        Err(Error::Status(_)) => None,
        Err(e) => return Err(e),
    };
    std::fs::create_dir_all(cache)?;
    std::fs::write(file(cache, host), found.as_deref().unwrap_or_default())?;
    Ok(found)
}

async fn ask(client: &Client, agent: &str, base: &str) -> Result<Option<Vec<u8>>> {
    let url = http::parse_url(&format!("{base}/favicon.ico"))?;
    let home = url.host_str().map(str::to_owned);
    let mut r = client.get(url).header("User-Agent", agent).timeout(Duration::from_secs(20)).send().await?;
    // Another site would learn about the visit.
    if r.url().host_str().map(site) != home.as_deref().map(site) {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(Error::Status(r.status().as_u16()));
    }
    let mut bytes = Vec::new();
    while let Some(c) = r.chunk().await? {
        bytes.extend_from_slice(&c);
        if bytes.len() > MAX_BYTES {
            return Ok(None);
        }
    }
    Ok(tokio::task::spawn_blocking(move || shrink(&bytes)).await.unwrap_or(None))
}

/// Any picture becomes a small PNG, so nothing foreign is ever stored.
fn shrink(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(2048), Some(2048), Some(32 << 20));
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width().max(picture.height()) > SIDE { picture.thumbnail(SIDE, SIDE) } else { picture };
    let mut out = std::io::Cursor::new(Vec::new());
    picture.to_rgba8().write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// `cdn.example.org` belongs to `example.org`. Good enough for grouping, with
/// the common second levels such as `co.uk`.
pub fn site(host: &str) -> String {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return host;
    }
    let parts: Vec<&str> = host.split('.').collect();
    let second = parts.len() > 2 && ["co", "com", "org", "net", "ac", "gov", "edu", "or", "ne"].contains(&parts[parts.len() - 2]);
    let keep = if second && parts[parts.len() - 1].len() == 2 { 3 } else { 2 };
    parts[parts.len().saturating_sub(keep)..].join(".")
}

/// The host whose logo stands for an address.
pub fn host_of(address: &str) -> Option<String> {
    let host = Url::parse(address).ok()?.host_str()?.trim_start_matches("www.").to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[test]
    fn asks_nobody_unless_told_to() {
        for contacted in [false, true] {
            assert!(!allowed(Logos::Offline, contacted, false));
            assert!(!allowed(Logos::All, contacted, true), "private downloads");
        }
        assert!(allowed(Logos::Contacted, true, false) && !allowed(Logos::Contacted, false, false));
        assert!(allowed(Logos::All, false, false));
    }

    #[test]
    fn groups_hosts() {
        assert_eq!(
            [site("a.b.example.org"), site("news.bbc.co.uk"), site("localhost")],
            ["example.org", "bbc.co.uk", "localhost"]
        );
        assert_eq!(site("192.168.1.10"), "192.168.1.10");
        assert_eq!(host_of("https://www.Example.org/x?y"), Some("example.org".into()));
        assert_eq!(host_of("magnet:?xt=urn:btih:x"), None);
    }

    #[tokio::test]
    async fn converts_and_remembers() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(300, 300, image::Rgba([1, 2, 3, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let answers = [png.into_inner(), b"<html>no picture</html>".to_vec()];
        tokio::spawn(async move {
            for body in answers {
                let (mut s, _) = l.accept().await.unwrap();
                let mut b = [0u8; 2048];
                let n = s.read(&mut b).await.unwrap();
                assert!(!String::from_utf8_lossy(&b[..n]).to_lowercase().contains("cookie"));
                let _ = s
                    .write_all(
                        format!("HTTP/1.1 200 x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(),
                    )
                    .await;
                let _ = s.write_all(&body).await;
            }
        });
        let small = ask(&Client::new(), "x", &base).await.unwrap().unwrap();
        assert_eq!(image::load_from_memory(&small).unwrap().width(), SIDE);
        assert_eq!(ask(&Client::new(), "x", &base).await.unwrap(), None);

        let d = tempfile::tempdir().unwrap();
        assert_eq!(stored(d.path(), "a.example"), None);
        std::fs::write(file(d.path(), "a.example"), &small).unwrap();
        std::fs::write(file(d.path(), "b.example"), "").unwrap();
        assert_eq!(stored(d.path(), "a.example"), Some(Some(small)));
        assert_eq!(stored(d.path(), "b.example"), Some(None), "remembers that there is none");
        clear(d.path());
        assert_eq!(stored(d.path(), "a.example"), None);
    }
}
