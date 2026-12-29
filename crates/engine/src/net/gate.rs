//! A SOCKS5 server on the loopback interface. The user name carries the route,
//! the password is random so other programs cannot use it.

use super::Router;
use crate::{model::Route, Result};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::{
    io::{copy_bidirectional_with_sizes, AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_util::sync::{CancellationToken, DropGuard};

pub struct Gate {
    port: u16,
    password: Arc<str>,
    _stop: DropGuard,
}

impl Gate {
    pub async fn start(router: Weak<Router>) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let password: Arc<str> = crate::random_hex(16).into();
        let stop = CancellationToken::new();
        let (token, secret) = (stop.clone(), password.clone());
        tokio::spawn(async move {
            loop {
                let stream = tokio::select! {
                    _ = token.cancelled() => return,
                    s = listener.accept() => match s {
                        Ok((s, _)) => s,
                        // Out of sockets; give the system a moment.
                        Err(_) => { tokio::time::sleep(Duration::from_millis(50)).await; continue }
                    },
                };
                let (router, secret, token) = (router.clone(), secret.clone(), token.clone());
                tokio::spawn(async move {
                    tokio::select! {
                        _ = token.cancelled() => {}
                        _ = serve(stream, router, &secret) => {}
                    }
                });
            }
        });
        Ok(Self { port, password, _stop: stop.drop_guard() })
    }

    pub fn url(&self, route: Route, isolate: &str) -> String {
        let isolate: String = isolate.chars().filter(char::is_ascii_alphanumeric).take(40).collect();
        format!("socks5h://{}-{isolate}:{}@127.0.0.1:{}", route.as_str(), self.password, self.port)
    }
}

async fn serve(mut s: TcpStream, router: Weak<Router>, secret: &str) -> Option<()> {
    let _ = s.set_nodelay(true);
    let hello = tokio::time::timeout(Duration::from_secs(10), handshake(&mut s, secret)).await.ok()?.ok()?;
    let (route, isolate, host, port) = hello?;
    let router = router.upgrade()?;
    let target = router.connect(route, &host, port, &isolate).await;
    drop(router);
    // 5: connection refused
    let code = if target.is_ok() { 0 } else { 5 };
    s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await.ok()?;
    let mut target = target.ok()?;
    copy_bidirectional_with_sizes(&mut s, &mut target, 32 * 1024, 128 * 1024).await.ok()?;
    Some(())
}

type Request = (Route, String, String, u16);

async fn handshake(s: &mut TcpStream, secret: &str) -> std::io::Result<Option<Request>> {
    let mut two = [0u8; 2];
    s.read_exact(&mut two).await?;
    let mut methods = vec![0; two[1] as usize];
    s.read_exact(&mut methods).await?;
    if two[0] != 5 || !methods.contains(&2) {
        s.write_all(&[5, 0xff]).await?;
        return Ok(None);
    }
    s.write_all(&[5, 2]).await?;
    s.read_exact(&mut two).await?;
    let mut user = vec![0; two[1] as usize];
    s.read_exact(&mut user).await?;
    let mut password = vec![0; s.read_u8().await? as usize];
    s.read_exact(&mut password).await?;
    let user = String::from_utf8_lossy(&user);
    let (route, isolate) = user.split_once('-').unwrap_or((&user, ""));
    let route = Route::parse(route).filter(|_| crate::same_secret(&password, secret.as_bytes()));
    let Some(route) = route else {
        s.write_all(&[1, 1]).await?;
        return Ok(None);
    };
    s.write_all(&[1, 0]).await?;

    let mut head = [0u8; 4];
    s.read_exact(&mut head).await?;
    let host = match head[3] {
        1 => {
            let mut b = [0u8; 4];
            s.read_exact(&mut b).await?;
            IpAddr::from(Ipv4Addr::from(b)).to_string()
        }
        4 => {
            let mut b = [0u8; 16];
            s.read_exact(&mut b).await?;
            IpAddr::from(Ipv6Addr::from(b)).to_canonical().to_string()
        }
        3 => {
            let mut b = vec![0; s.read_u8().await? as usize];
            s.read_exact(&mut b).await?;
            String::from_utf8_lossy(&b).into_owned()
        }
        _ => return Ok(None),
    };
    let port = s.read_u16().await?;
    // Only CONNECT: relaying UDP would open a way around the route.
    if head[0] != 5 || head[1] != 1 {
        s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(None);
    }
    Ok(Some((route, isolate.to_owned(), host, port)))
}

#[cfg(test)]
mod tests {
    use super::super::{tor::Tor, RouteConfig, Upstream};
    use super::*;

    async fn echo() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = s.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn relays_and_checks_the_password() {
        let router = Router::new(RouteConfig::default(), Tor::new("x".into()));
        let url = router.socks_url(Route::Direct, "job").await.unwrap();
        let port = echo().await;
        let mut s = Upstream::parse(&url).unwrap().connect("127.0.0.1", port).await.unwrap();
        s.write_all(b"hello").await.unwrap();
        let mut b = [0; 5];
        s.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"hello");

        let wrong = url.replace('@', "0@");
        assert!(Upstream::parse(&wrong).unwrap().connect("127.0.0.1", port).await.is_err());
        let mut open = Upstream::parse(&url).unwrap();
        open.login = None;
        assert!(open.connect("127.0.0.1", port).await.is_err());
    }

    #[tokio::test]
    async fn never_falls_back_to_a_direct_connection() {
        let config = RouteConfig { vpn_interface: "no such adapter".into(), proxy_url: "socks5://127.0.0.1:1".into() };
        let router = Router::new(config, Tor::new("no such folder".into()));
        let port = echo().await;
        for route in [Route::Vpn, Route::Proxy, Route::Tor] {
            assert!(router.ready(route).await.is_err() || route == Route::Proxy);
            assert!(router.connect(route, "127.0.0.1", port, "").await.is_err(), "{route:?}");
            let url = router.socks_url(route, "").await.unwrap();
            assert!(Upstream::parse(&url).unwrap().connect("127.0.0.1", port).await.is_err(), "{route:?}");
        }
    }
}
