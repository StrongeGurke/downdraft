//! Loopback endpoint through which the native messaging host (`native.rs`)
//! reaches the running app.
//!
//! Browsers never connect themselves, so every request with an `Origin` is
//! refused, as is any `Host` other than the exact address (DNS rebinding).
//! Port and token change with every start and are only readable by the user.
//! The host lets the app prove that it knows the token before it sends
//! anything, because the port may belong to someone else after a crash.

use downdraft_engine::{random_hex, same_secret, NewDownload};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const MAX_HEAD: usize = 16 * 1024;
pub const MAX_BODY: usize = 32 * 1024 * 1024;

/// What the browser extension can ask for.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Message {
    Status,
    /// Bring the window to the front.
    Show,
    Add {
        downloads: Vec<NewDownload>,
        /// Taken over from the browser instead of requested by the user.
        #[serde(default)]
        caught: bool,
    },
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub ok: bool,
    /// The browser shall not download it itself.
    pub taken: bool,
    pub version: &'static str,
}

pub type OnMessage = Arc<dyn Fn(Message) -> Reply + Send + Sync>;

#[derive(Serialize, Deserialize)]
pub struct Address {
    pub port: u16,
    pub token: String,
}

pub fn address_file(data: &Path) -> PathBuf {
    data.join("bridge.json")
}

/// Shows that someone knows the token without revealing it.
pub fn proof(token: &str, nonce: &str) -> String {
    let hash = Sha256::digest(format!("downdraft|{token}|{nonce}"));
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn serve(data: &Path, on_message: OnMessage) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = Address { port: listener.local_addr()?.port(), token: random_hex(32) };
    std::fs::write(address_file(data), serde_json::to_vec(&address)?)?;
    let address = Arc::new(address);
    loop {
        let (stream, _) = listener.accept().await?;
        let (address, on_message) = (address.clone(), on_message.clone());
        tokio::spawn(tokio::time::timeout(Duration::from_secs(10), async move { handle(stream, &address, on_message).await }));
    }
}

async fn handle(mut s: TcpStream, address: &Address, on_message: OnMessage) -> std::io::Result<()> {
    let (status, body) = match read_request(&mut s).await? {
        Some((head, body)) => respond(&head, &body, address, &on_message),
        None => (400, "{}".into()),
    };
    let len = body.len();
    let out = format!(
        "HTTP/1.1 {status} -\r\nContent-Type: application/json\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}"
    );
    s.write_all(out.as_bytes()).await?;
    s.shutdown().await
}

async fn read_request(s: &mut TcpStream) -> std::io::Result<Option<(String, Vec<u8>)>> {
    let mut buf = Vec::new();
    let split = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD || s.read_buf(&mut buf).await? == 0 {
            return Ok(None);
        }
    };
    let head = String::from_utf8_lossy(&buf[..split]).into_owned();
    let mut body = buf.split_off(split + 4);
    let len = header(&head, "content-length").and_then(|v| v.parse().ok()).unwrap_or(0usize);
    if len > MAX_BODY {
        return Ok(None);
    }
    while body.len() < len {
        if s.read_buf(&mut body).await? == 0 {
            return Ok(None);
        }
    }
    body.truncate(len);
    Ok(Some((head, body)))
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()))
}

fn respond(head: &str, body: &[u8], address: &Address, on_message: &OnMessage) -> (u16, String) {
    let host = format!("127.0.0.1:{}", address.port);
    if header(head, "origin").is_some() || header(head, "host") != Some(host.as_str()) {
        return (403, "{}".into());
    }
    let mut line = head.split(' ');
    match (line.next(), line.next()) {
        (Some("GET"), Some("/hello")) => match header(head, "x-nonce") {
            Some(n) if n.len() >= 32 => (200, proof(&address.token, n)),
            _ => (400, "{}".into()),
        },
        (Some("POST"), Some("/message")) => {
            let given = header(head, "authorization").and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
            if !same_secret(given.as_bytes(), address.token.as_bytes()) {
                return (401, "{}".into());
            }
            match serde_json::from_slice(body) {
                Ok(Message::Add { downloads, .. }) if downloads.is_empty() || downloads.len() > 5000 => (400, "{}".into()),
                Ok(m) => (200, serde_json::to_string(&on_message(m)).unwrap_or_default()),
                Err(_) => (400, "{}".into()),
            }
        }
        _ => (404, "{}".into()),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Accepts everything and counts the downloads.
    pub fn counter() -> (OnMessage, Arc<Mutex<usize>>) {
        let got = Arc::new(Mutex::new(0));
        let sink = got.clone();
        let on_message: OnMessage = Arc::new(move |m| {
            if let Message::Add { downloads, .. } = m {
                *sink.lock().unwrap() += downloads.len();
            }
            Reply { ok: true, taken: true, version: "1" }
        });
        (on_message, got)
    }

    fn call(extra: &str, line: &str, body: &str) -> (u16, usize) {
        let (on_message, got) = counter();
        let address = Address { port: 5, token: "tok".into() };
        let (status, _) = respond(&format!("{line} HTTP/1.1\r\n{extra}"), body.as_bytes(), &address, &on_message);
        let n = *got.lock().unwrap();
        (status, n)
    }

    const POST: &str = "POST /message";
    const BODY: &str = r#"{"type":"add","downloads":[{"url":"https://x.example/a","cookie":"a=b"}]}"#;

    #[test]
    fn accepts_the_native_host() {
        let h = "Host: 127.0.0.1:5\r\nAuthorization: Bearer tok";
        assert_eq!(call(h, POST, BODY), (200, 1));
        assert_eq!(call(h, POST, r#"{"type":"status"}"#), (200, 0));
        for bad in ["{}", "", r#"{"type":"add","downloads":[]}"#, r#"{"type":"quit"}"#] {
            assert_eq!(call(h, POST, bad).0, 400);
        }
        assert_eq!(call(h, "GET /", "").0, 404);
    }

    #[test]
    fn rejects_everyone_else() {
        let auth = "Authorization: Bearer tok";
        assert_eq!(call("Host: 127.0.0.1:5\r\nAuthorization: Bearer nop", POST, BODY), (401, 0));
        assert_eq!(call("Host: 127.0.0.1:5", POST, BODY), (401, 0));
        assert_eq!(call(&format!("Host: evil.example:5\r\n{auth}"), POST, BODY), (403, 0));
        for origin in ["https://evil.example", "chrome-extension://abc", "null"] {
            assert_eq!(call(&format!("Host: 127.0.0.1:5\r\nOrigin: {origin}\r\n{auth}"), POST, BODY), (403, 0));
        }
        assert_eq!(call("Host: 127.0.0.1:5\r\nX-Nonce: short", "GET /hello", "").0, 400);
    }
}
