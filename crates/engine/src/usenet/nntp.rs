//! The small part of NNTP (RFC 3977, RFC 4643) that downloading needs.

use crate::{
    model::{NewsServer, Route},
    net::Router,
    Error, Result,
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    time::timeout,
};

const PATIENCE: Duration = Duration::from_secs(40);
/// Real articles stay below 1 MB.
const MAX_ARTICLE: usize = 16 * 1024 * 1024;

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

pub struct Connection {
    io: BufReader<Box<dyn Stream>>,
}

impl Connection {
    pub async fn open(router: &Arc<Router>, route: Route, server: &NewsServer, password: &str, isolate: &str) -> Result<Self> {
        let host = server.host.trim();
        let tcp = router.connect(route, host, server.port, isolate).await?;
        let stream: Box<dyn Stream> = if server.tls {
            let tls = native_tls::TlsConnector::new().map_err(|e| Error::Network(e.to_string()))?;
            let connector = tokio_native_tls::TlsConnector::from(tls);
            let tls = timeout(PATIENCE, connector.connect(host, tcp)).await.map_err(|_| silent())?;
            Box::new(tls.map_err(|e| Error::Network(e.to_string()))?)
        } else {
            Box::new(tcp)
        };
        let mut c = Self { io: BufReader::with_capacity(128 * 1024, stream) };
        match c.answer().await?.0 {
            200 | 201 => {}
            400 | 502 => return Err(Error::Status(503)),
            code => return Err(refused(code)),
        }
        if !server.username.is_empty() {
            let mut code = c.command("AUTHINFO USER", &server.username).await?.0;
            if code == 381 {
                code = c.command("AUTHINFO PASS", password).await?.0;
            }
            match code {
                281 => {}
                // Usually too many connections, which passes.
                400 | 502 => return Err(Error::Status(503)),
                _ => return Err(Error::Status(401)),
            }
        }
        Ok(c)
    }

    async fn command(&mut self, verb: &str, arg: &str) -> Result<(u16, String)> {
        if arg.contains(['\r', '\n', '\0']) {
            return Err(Error::Invalid("invalid character in the news server login"));
        }
        self.io.get_mut().write_all(format!("{verb} {arg}\r\n").as_bytes()).await?;
        self.answer().await
    }

    async fn answer(&mut self) -> Result<(u16, String)> {
        let mut line = Vec::new();
        let mut limited = (&mut self.io).take(4096);
        timeout(PATIENCE, limited.read_until(b'\n', &mut line)).await.map_err(|_| silent())??;
        let line = String::from_utf8_lossy(&line).trim_end().to_owned();
        let code = line.get(..3).and_then(|c| c.parse().ok()).ok_or(Error::Incomplete)?;
        Ok((code, line))
    }

    /// Sends several requests at once; answers arrive in the same order.
    pub async fn request(&mut self, ids: &[&str]) -> Result<()> {
        let batch: String = ids.iter().map(|id| format!("BODY <{id}>\r\n")).collect();
        self.io.get_mut().write_all(batch.as_bytes()).await?;
        Ok(self.io.get_mut().flush().await?)
    }

    /// Reads the body for one request, or `None` if the server lacks it. The
    /// data is still dot-stuffed and includes the final line.
    pub async fn body(&mut self, out: &mut Vec<u8>) -> Result<bool> {
        out.clear();
        match self.answer().await?.0 {
            222 => {}
            420 | 423 | 430 | 451 => return Ok(false),
            code => return Err(refused(code)),
        }
        loop {
            let chunk = timeout(PATIENCE, self.io.fill_buf()).await.map_err(|_| silent())??;
            if chunk.is_empty() {
                return Err(Error::Incomplete);
            }
            // The end mark can be split between two reads.
            let from = out.len().saturating_sub(4);
            let had = out.len();
            out.extend_from_slice(chunk);
            let read = chunk.len();
            let end = if had == 0 && out.starts_with(b".\r\n") {
                Some(3)
            } else {
                find(&out[from..], b"\r\n.\r\n").map(|i| from + i + 5)
            };
            match end {
                Some(end) => {
                    self.io.consume(end - had);
                    out.truncate(end);
                    return Ok(true);
                }
                None => self.io.consume(read),
            }
            if out.len() > MAX_ARTICLE {
                return Err(Error::Incomplete);
            }
        }
    }

    pub async fn quit(mut self) {
        let _ = timeout(Duration::from_secs(1), self.io.get_mut().write_all(b"QUIT\r\n")).await;
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn silent() -> Error {
    Error::Network("the news server did not answer".into())
}

fn refused(code: u16) -> Error {
    match code {
        480..=482 => Error::Status(401),
        400 | 500..=599 => Error::Status(503),
        _ => Error::Network(format!("the news server answered with code {code}")),
    }
}
