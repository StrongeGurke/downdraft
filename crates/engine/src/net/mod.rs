//! Decides which way traffic takes: directly, through one network interface
//! (VPN), through a proxy or through Tor.
//!
//! Everything but [`Route::Direct`] fails closed. If the chosen way is not
//! available, connections are refused instead of falling back to another one.

mod dns;
mod gate;
mod interface;
pub mod tor;

pub use interface::{list as interfaces, Interface};

use crate::{
    model::{Route, Settings},
    Error, Result,
};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddrV4},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::AsyncWriteExt, net::TcpStream, sync::OnceCell};
use url::Url;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Building a circuit takes longer than a plain connection.
const TOR_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteConfig {
    /// Empty: the only active VPN adapter.
    pub vpn_interface: String,
    pub proxy_url: String,
}

impl From<&Settings> for RouteConfig {
    fn from(s: &Settings) -> Self {
        Self { vpn_interface: s.vpn_interface.clone(), proxy_url: s.proxy_url.clone() }
    }
}

pub struct Router {
    config: Mutex<RouteConfig>,
    pub tor: Arc<tor::Tor>,
    gate: OnceCell<gate::Gate>,
}

impl Router {
    pub fn new(config: RouteConfig, tor: Arc<tor::Tor>) -> Arc<Self> {
        Arc::new(Self { config: Mutex::new(config), tor, gate: OnceCell::new() })
    }

    pub fn configure(&self, config: RouteConfig) {
        *self.config.lock().unwrap() = config;
    }

    fn config(&self) -> RouteConfig {
        self.config.lock().unwrap().clone()
    }

    /// The interface VPN traffic is bound to right now.
    pub fn vpn(&self) -> Result<Interface> {
        interface::pick(&interfaces(), &self.config().vpn_interface).ok_or(Error::Unprotected)
    }

    /// Makes sure a route can be used, starting Tor if necessary.
    pub async fn ready(&self, route: Route) -> Result<()> {
        match route {
            Route::Direct => Ok(()),
            Route::Vpn => self.vpn().map(drop),
            Route::Proxy => Upstream::parse(&self.config().proxy_url).map(drop),
            Route::Tor => self.tor.port().await.map(drop),
        }
    }

    /// Opens a connection. `isolate` keeps unrelated Tor traffic on separate
    /// circuits.
    pub async fn connect(&self, route: Route, host: &str, port: u16, isolate: &str) -> Result<TcpStream> {
        let limit = if route == Route::Tor { TOR_TIMEOUT } else { CONNECT_TIMEOUT };
        let attempt = async {
            match route {
                Route::Direct => Ok(TcpStream::connect((host, port)).await?),
                Route::Vpn => {
                    let via = self.vpn()?;
                    let mut last = Error::Network("the host name could not be resolved".into());
                    for ip in dns::resolve(&via, host).await? {
                        match via.connect(SocketAddrV4::new(ip, port)).await {
                            Ok(s) => return Ok(s),
                            Err(e) => last = e.into(),
                        }
                    }
                    Err(last)
                }
                Route::Proxy => Upstream::parse(&self.config().proxy_url)?.connect(host, port).await,
                Route::Tor => {
                    let up = Upstream {
                        http: false,
                        address: ("127.0.0.1".into(), self.tor.port().await?),
                        login: Some(("downdraft".into(), isolate.into())),
                    };
                    up.connect(host, port).await
                }
            }
        };
        let stream = tokio::time::timeout(limit, attempt).await.map_err(|_| Error::Network("connection timed out".into()))??;
        let _ = stream.set_nodelay(true);
        Ok(stream)
    }

    /// Resolves a name without asking the system resolver.
    pub async fn resolve_vpn(&self, host: &str) -> Result<Ipv4Addr> {
        dns::resolve(&self.vpn()?, host).await?.first().copied().ok_or(Error::InvalidUrl)
    }

    /// Address of a local SOCKS5 proxy that sends everything along `route`,
    /// for libraries that cannot be given a connection.
    pub async fn socks_url(self: &Arc<Self>, route: Route, isolate: &str) -> Result<String> {
        let gate = self.gate.get_or_try_init(|| gate::Gate::start(Arc::downgrade(self))).await?;
        Ok(gate.url(route, isolate))
    }
}

/// A proxy the user has configured.
struct Upstream {
    http: bool,
    address: (String, u16),
    login: Option<(String, String)>,
}

impl Upstream {
    fn parse(url: &str) -> Result<Self> {
        let bad = || Error::Invalid("the proxy address is missing or invalid");
        let url = Url::parse(url.trim()).map_err(|_| bad())?;
        let http = match url.scheme() {
            "http" => true,
            "socks5" | "socks5h" => false,
            _ => return Err(bad()),
        };
        let decode = |s: &str| percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned();
        let port = url.port().unwrap_or(if http { 80 } else { 1080 });
        let host = url.host_str().ok_or_else(bad)?.trim_matches(['[', ']']).to_owned();
        let login = (!url.username().is_empty()).then(|| (decode(url.username()), decode(url.password().unwrap_or(""))));
        Ok(Self { http, address: (host, port), login })
    }

    /// The target name is always resolved by the proxy.
    async fn connect(&self, host: &str, port: u16) -> Result<TcpStream> {
        let mut s = TcpStream::connect((self.address.0.as_str(), self.address.1)).await?;
        if self.http {
            self.http_connect(&mut s, host, port).await?;
        } else {
            self.socks_connect(&mut s, host, port).await?;
        }
        Ok(s)
    }

    async fn http_connect(&self, s: &mut TcpStream, host: &str, port: u16) -> Result<()> {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        use tokio::io::AsyncReadExt;
        let target = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
        let auth = match &self.login {
            Some((u, p)) => format!("Proxy-Authorization: Basic {}\r\n", STANDARD.encode(format!("{u}:{p}"))),
            None => String::new(),
        };
        s.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n{auth}\r\n").as_bytes()).await?;
        // Byte by byte, so nothing that belongs to the tunnel is swallowed.
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 16 * 1024 {
                return Err(Error::Network("the proxy sent an invalid answer".into()));
            }
            head.push(s.read_u8().await?);
        }
        let status = String::from_utf8_lossy(&head).split(' ').nth(1).and_then(|c| c.parse::<u16>().ok());
        match status {
            Some(200..=299) => Ok(()),
            Some(407) => Err(Error::Status(407)),
            _ => Err(Error::Network("the proxy refused the connection".into())),
        }
    }

    async fn socks_connect(&self, s: &mut TcpStream, host: &str, port: u16) -> Result<()> {
        use tokio::io::AsyncReadExt;
        s.write_all(if self.login.is_some() { &[5, 2, 0, 2] } else { &[5, 1, 0] }).await?;
        let mut choice = [0u8; 2];
        s.read_exact(&mut choice).await?;
        match (choice, &self.login) {
            ([5, 0], _) => {}
            ([5, 2], Some((u, p))) => {
                let (u, p) = (&u.as_bytes()[..u.len().min(255)], &p.as_bytes()[..p.len().min(255)]);
                let mut msg = vec![1, u.len() as u8];
                msg.extend_from_slice(u);
                msg.push(p.len() as u8);
                msg.extend_from_slice(p);
                s.write_all(&msg).await?;
                s.read_exact(&mut choice).await?;
                if choice[1] != 0 {
                    return Err(Error::Status(407));
                }
            }
            _ => return Err(Error::Status(407)),
        }
        let mut msg = vec![5, 1, 0];
        match host.parse::<IpAddr>() {
            Ok(IpAddr::V4(ip)) => {
                msg.push(1);
                msg.extend(ip.octets());
            }
            Ok(IpAddr::V6(ip)) => {
                msg.push(4);
                msg.extend(ip.octets());
            }
            Err(_) => {
                let name = host.as_bytes();
                msg.extend([3, u8::try_from(name.len()).map_err(|_| Error::InvalidUrl)?]);
                msg.extend_from_slice(name);
            }
        }
        msg.extend(port.to_be_bytes());
        s.write_all(&msg).await?;
        let mut head = [0u8; 4];
        s.read_exact(&mut head).await?;
        if head[1] != 0 {
            return Err(Error::Network(format!("the proxy could not reach the server (code {})", head[1])));
        }
        let rest = match head[3] {
            1 => 4,
            4 => 16,
            3 => s.read_u8().await? as usize,
            _ => return Err(Error::Network("the proxy sent an invalid answer".into())),
        };
        let mut skip = vec![0; rest + 2];
        s.read_exact(&mut skip).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_addresses() {
        let p = Upstream::parse("socks5://us%40er:p%3Aw@10.0.0.1:9000").unwrap();
        assert_eq!((p.http, p.address, p.login), (false, ("10.0.0.1".into(), 9000), Some(("us@er".into(), "p:w".into()))));
        assert!(Upstream::parse("http://proxy.example").unwrap().http);
        for bad in ["", "10.0.0.1:80", "ftp://x"] {
            assert!(Upstream::parse(bad).is_err(), "{bad}");
        }
    }
}
