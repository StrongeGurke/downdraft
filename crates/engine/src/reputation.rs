//! A second opinion from VirusTotal, with the user's own free key.
//!
//! Normally only the SHA-256 of a file is sent. Uploading unknown files is a
//! separate choice, because VirusTotal shares them with its partners.

use crate::{model::Report, Error, Result};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

const API: &str = "https://www.virustotal.com/api/v3";
/// Larger files need another way that free keys rarely have.
const MAX_UPLOAD: u64 = 32 << 20;
/// Free keys allow four requests per minute.
const PACE: Duration = Duration::from_millis(15_500);

static NEXT: tokio::sync::Mutex<Option<Instant>> = tokio::sync::Mutex::const_new(None);

async fn turn() {
    let mut next = NEXT.lock().await;
    if let Some(at) = *next {
        tokio::time::sleep_until(at.into()).await;
    }
    *next = Some(Instant::now() + PACE);
}

pub struct Checker {
    pub http: Client,
    pub key: String,
    pub upload: bool,
    pub base: Option<String>,
}

impl Checker {
    fn request(&self, method: reqwest::Method, path: &str) -> Result<reqwest::RequestBuilder> {
        let mut key = reqwest::header::HeaderValue::from_str(self.key.trim())
            .map_err(|_| Error::Invalid("the API key contains invalid characters"))?;
        key.set_sensitive(true);
        let base = self.base.as_deref().unwrap_or(API);
        Ok(self.http.request(method, format!("{base}{path}")).header("x-apikey", key).timeout(Duration::from_secs(90)))
    }

    async fn get(&self, path: &str) -> Result<Option<Value>> {
        if self.base.is_none() {
            turn().await;
        }
        let r = self.request(reqwest::Method::GET, path)?.send().await?;
        match r.status() {
            StatusCode::NOT_FOUND => Ok(None),
            s if s.is_success() => Ok(Some(r.json().await?)),
            s => Err(Error::Status(s.as_u16())),
        }
    }

    /// Whether the key is accepted.
    pub async fn test(&self) -> Result<()> {
        // The hash of an empty file is always known.
        self.get("/files/e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855").await.map(drop)
    }

    /// `None` if nobody has checked this file before.
    pub async fn check(&self, path: &Path) -> Result<Option<Report>> {
        let file = path.to_owned();
        let hash = tokio::task::spawn_blocking(move || sha256(&file)).await.map_err(std::io::Error::other)??;
        if let Some(v) = self.get(&format!("/files/{hash}")).await? {
            return Ok(Some(report(&v["data"]["attributes"]["last_analysis_stats"], hash)));
        }
        let size = path.metadata()?.len();
        if !self.upload || size == 0 || size > MAX_UPLOAD {
            return Ok(None);
        }
        let data = tokio::fs::read(path).await?;
        // The name could say more about the user than the contents.
        let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(data).file_name("file"));
        if self.base.is_none() {
            turn().await;
        }
        let r = self.request(reqwest::Method::POST, "/files")?.multipart(form).send().await?;
        if !r.status().is_success() {
            return Err(Error::Status(r.status().as_u16()));
        }
        let v: Value = r.json().await?;
        let id = v["data"]["id"].as_str().filter(|i| i.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b)));
        let id = id.ok_or_else(|| Error::Provider("VirusTotal sent an unexpected answer".into()))?.to_owned();
        for _ in 0..16 {
            if let Some(v) = self.get(&format!("/analyses/{id}")).await? {
                if v["data"]["attributes"]["status"] == "completed" {
                    return Ok(Some(report(&v["data"]["attributes"]["stats"], hash)));
                }
            }
        }
        Ok(None)
    }
}

fn report(stats: &Value, hash: String) -> Report {
    let n = |k: &str| stats[k].as_u64().unwrap_or(0) as u32;
    let flagged = n("malicious") + n("suspicious");
    Report { flagged, total: flagged + n("harmless") + n("undetected"), hash }
}

fn sha256(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[tokio::test]
    async fn asks_by_hash_and_only_uploads_when_told() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut b = vec![0u8; 8192];
                let n = s.read(&mut b).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&b[..n]).into_owned();
                let line = head.lines().next().unwrap_or("").to_owned();
                assert!(head.to_lowercase().contains("x-apikey: k"));
                let (code, body) = match () {
                    _ if line.contains("/files/2cf24d") => {
                        (200, r#"{"data":{"attributes":{"last_analysis_stats":{"malicious":4,"suspicious":1,"undetected":60}}}}"#)
                    }
                    _ if line.starts_with("GET /files/") => (404, "{}"),
                    _ if line.starts_with("POST") => (200, r#"{"data":{"id":"abc=="}}"#),
                    _ => (200, r#"{"data":{"attributes":{"status":"completed","stats":{"harmless":1,"undetected":69}}}}"#),
                };
                log.lock().unwrap().push(line);
                let _ = s
                    .write_all(
                        format!("HTTP/1.1 {code} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                            .as_bytes(),
                    )
                    .await;
            }
        });
        let d = tempfile::tempdir().unwrap();
        let (bad, new) = (d.path().join("a"), d.path().join("b"));
        std::fs::write(&bad, "hello").unwrap();
        std::fs::write(&new, "unknown").unwrap();
        let mut c = Checker { http: Client::new(), key: "k".into(), upload: false, base: Some(base) };
        let r = c.check(&bad).await.unwrap().unwrap();
        assert_eq!((r.flagged, r.total), (5, 65));
        assert_eq!(c.check(&new).await.unwrap(), None);
        assert!(!seen.lock().unwrap().iter().any(|l| l.starts_with("POST")), "uploaded without permission");
        c.upload = true;
        assert_eq!(c.check(&new).await.unwrap().unwrap().flagged, 0);
    }
}
