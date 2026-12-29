//! Local endpoint for the browser extension.
//!
//! Listens on the loopback interface only. Every request needs the pairing
//! token, and requests from web pages are rejected by their `Origin` and
//! `Host` headers (DNS rebinding). No CORS headers are ever sent.

use downdraft_engine::NewDownload;
use serde::Deserialize;
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 2 * 1024 * 1024;

#[derive(Deserialize)]
struct AddRequest {
    downloads: Vec<NewDownload>,
}

pub type OnAdd = Arc<dyn Fn(Vec<NewDownload>) + Send + Sync>;

pub fn new_token() -> String {
    let mut b = [0u8; 24];
    getrandom::fill(&mut b).expect("system random generator");
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn serve(port: u16, token: String, on_add: OnAdd) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    run(listener, token, on_add).await
}

async fn run(listener: TcpListener, token: String, on_add: OnAdd) -> std::io::Result<()> {
    let port = listener.local_addr()?.port();
    let token: Arc<str> = token.into();
    loop {
        let (stream, _) = listener.accept().await?;
        let (token, on_add) = (token.clone(), on_add.clone());
        tokio::spawn(tokio::time::timeout(Duration::from_secs(10), async move { handle(stream, port, &token, on_add).await }));
    }
}

async fn handle(mut s: TcpStream, port: u16, token: &str, on_add: OnAdd) -> std::io::Result<()> {
    let (status, body) = match read_request(&mut s).await? {
        Some((head, body)) => respond(&head, &body, port, token, &on_add),
        None => (400, "{}".into()),
    };
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        _ => "Not Found",
    };
    let len = body.len();
    let out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {len}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}"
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

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn respond(head: &str, body: &[u8], port: u16, token: &str, on_add: &OnAdd) -> (u16, String) {
    let local = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host_ok = header(head, "host").is_some_and(|h| local.iter().any(|l| l == h));
    let origin_ok =
        header(head, "origin").is_none_or(|o| o.starts_with("chrome-extension://") || o.starts_with("moz-extension://"));
    if !host_ok || !origin_ok {
        return (403, "{}".into());
    }
    let given = header(head, "authorization").and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    if token.is_empty() || !same(given, token) {
        return (401, "{}".into());
    }
    let mut line = head.split(' ');
    match (line.next(), line.next()) {
        (Some("GET"), Some("/v1/ping")) => {
            (200, format!("{{\"app\":\"downdraft\",\"version\":\"{}\"}}", env!("CARGO_PKG_VERSION")))
        }
        (Some("POST"), Some("/v1/add")) => match serde_json::from_slice::<AddRequest>(body) {
            Ok(r) if (1..=5000).contains(&r.downloads.len()) => {
                on_add(r.downloads);
                (200, "{\"ok\":true}".into())
            }
            _ => (400, "{}".into()),
        },
        _ => (404, "{}".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn call(extra: &str, line: &str, body: &str) -> (u16, usize) {
        let got = Arc::new(Mutex::new(0));
        let sink = got.clone();
        let on_add: OnAdd = Arc::new(move |d| *sink.lock().unwrap() += d.len());
        let head = format!("{line} HTTP/1.1\r\n{extra}");
        let (status, _) = respond(&head, body.as_bytes(), 5, "tok", &on_add);
        let n = *got.lock().unwrap();
        (status, n)
    }

    const ADD: &str = "POST /v1/add";
    const BODY: &str = r#"{"downloads":[{"url":"https://x.example/a","cookie":"a=b"}]}"#;

    #[test]
    fn accepts_paired_extension() {
        let h = "Host: 127.0.0.1:5\r\nOrigin: chrome-extension://abc\r\nAuthorization: Bearer tok";
        assert_eq!(call(h, ADD, BODY), (200, 1));
        assert_eq!(call(h, "GET /v1/ping", "").0, 200);
        assert_eq!(call(h, ADD, "{}").0, 400);
        assert_eq!(call(h, "GET /", "").0, 404);
    }

    #[test]
    fn rejects_everyone_else() {
        let auth = "Authorization: Bearer tok";
        assert_eq!(call("Host: 127.0.0.1:5\r\nAuthorization: Bearer nop", ADD, BODY), (401, 0));
        assert_eq!(call("Host: 127.0.0.1:5", ADD, BODY), (401, 0));
        assert_eq!(call(&format!("Host: evil.example:5\r\n{auth}"), ADD, BODY), (403, 0));
        assert_eq!(call(&format!("Host: 127.0.0.1:5\r\nOrigin: https://evil.example\r\n{auth}"), ADD, BODY), (403, 0));
    }

    #[test]
    fn tokens_are_random() {
        assert_eq!(new_token().len(), 48);
        assert_ne!(new_token(), new_token());
    }
}
