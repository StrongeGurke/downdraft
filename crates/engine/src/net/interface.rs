use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddrV4};
use tokio::net::TcpStream;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Interface {
    pub name: String,
    pub description: String,
    pub index: u32,
    pub address: Option<Ipv4Addr>,
    pub up: bool,
    /// Looks like a VPN adapter.
    pub tunnel: bool,
    #[serde(skip)]
    pub dns: Vec<Ipv4Addr>,
}

impl Interface {
    fn usable(&self) -> bool {
        self.up && self.address.is_some_and(|a| !a.is_unspecified())
    }

    /// Pins a socket to this interface. Unlike binding to its address alone,
    /// this also decides where packets leave.
    pub fn pin(&self, socket: &socket2::Socket) -> std::io::Result<()> {
        pin_index(socket, self.index)?;
        let ip = self.address.ok_or(std::io::ErrorKind::AddrNotAvailable)?;
        socket.bind(&SocketAddrV4::new(ip, 0).into())
    }

    pub async fn connect(&self, to: SocketAddrV4) -> std::io::Result<TcpStream> {
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)?;
        self.pin(&socket)?;
        socket.set_nonblocking(true)?;
        tokio::net::TcpSocket::from_std_stream(socket.into()).connect(to.into()).await
    }
}

/// With no name given there has to be exactly one active tunnel. Guessing
/// between several could pick one the user did not mean.
pub fn pick(all: &[Interface], name: &str) -> Option<Interface> {
    if !name.is_empty() {
        return all.iter().find(|i| i.name == name && i.usable()).cloned();
    }
    let mut tunnels = all.iter().filter(|i| i.tunnel && i.usable());
    let first = tunnels.next()?;
    tunnels.next().is_none().then(|| first.clone())
}

#[cfg(windows)]
fn pin_index(socket: &socket2::Socket, index: u32) -> std::io::Result<()> {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{setsockopt, IPPROTO_IP, IP_UNICAST_IF};
    let value = index.to_be_bytes();
    // SAFETY: the socket is open and `value` is the four byte interface index
    // in network byte order that this option expects.
    let res = unsafe { setsockopt(socket.as_raw_socket() as usize, IPPROTO_IP, IP_UNICAST_IF, value.as_ptr(), 4) };
    if res == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn pin_index(_: &socket2::Socket, _: u32) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn looks_like_tunnel(kind: u32, text: &str) -> bool {
    // PPP, proprietary virtual, tunnel
    const KINDS: [u32; 3] = [23, 53, 131];
    const WORDS: [&str; 14] = [
        "vpn",
        "wireguard",
        "wintun",
        "tap-windows",
        "openvpn",
        "tunnel",
        "nordlynx",
        "mullvad",
        "tailscale",
        "warp",
        "ipsec",
        "l2tp",
        "pptp",
        "zerotier",
    ];
    // Virtual switches of Hyper-V and WSL are not tunnels.
    const NOT: [&str; 6] = ["hyper-v", "vethernet", "loopback", "teredo", "6to4", "isatap"];
    let text = text.to_lowercase();
    !NOT.iter().any(|w| text.contains(w)) && (WORDS.iter().any(|w| text.contains(w)) || KINDS.contains(&kind))
}

#[cfg(not(windows))]
pub fn list() -> Vec<Interface> {
    Vec::new()
}

#[cfg(windows)]
pub fn list() -> Vec<Interface> {
    use windows_sys::Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR},
        NetworkManagement::{
            IpHelper::{GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH},
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS},
    };

    unsafe fn text(mut p: *const u16) -> String {
        let mut out = Vec::new();
        while !p.is_null() && *p != 0 {
            out.push(*p);
            p = p.add(1);
        }
        String::from_utf16_lossy(&out)
    }
    unsafe fn v4(a: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
        let sa = a.lpSockaddr;
        if sa.is_null() || (*sa).sa_family != AF_INET {
            return None;
        }
        let raw = std::ptr::read_unaligned(sa.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
        Some(Ipv4Addr::from(raw.to_ne_bytes()))
    }

    let mut size = 32 * 1024u32;
    let mut buffer: Vec<u64> = Vec::new();
    // The list can grow between two calls, so try a few times.
    for _ in 0..4 {
        buffer.resize(size as usize / 8 + 1, 0);
        // SAFETY: the buffer is aligned and at least `size` bytes long.
        let res = unsafe {
            GetAdaptersAddresses(
                AF_INET.into(),
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST,
                std::ptr::null(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match res {
            NO_ERROR => break,
            ERROR_BUFFER_OVERFLOW => continue,
            _ => return Vec::new(),
        }
    }
    let mut out = Vec::new();
    // SAFETY: on success the buffer holds a linked list whose pointers all
    // point back into it; the buffer lives until the end of this function.
    unsafe {
        let mut p = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while !p.is_null() && (*p).Anonymous1.Anonymous.Length != 0 {
            let a = &*p;
            let (name, description) = (text(a.FriendlyName), text(a.Description));
            let mut address = None;
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() && address.is_none() {
                address = v4(&(*u).Address);
                u = (*u).Next;
            }
            let mut dns = Vec::new();
            let mut d = a.FirstDnsServerAddress;
            while !d.is_null() {
                dns.extend(v4(&(*d).Address));
                d = (*d).Next;
            }
            out.push(Interface {
                tunnel: looks_like_tunnel(a.IfType, &format!("{name} {description}")),
                index: a.Anonymous1.Anonymous.IfIndex,
                up: a.OperStatus == IfOperStatusUp,
                name,
                description,
                address,
                dns,
            });
            p = a.Next;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(name: &str, tunnel: bool, up: bool) -> Interface {
        let address = Some(Ipv4Addr::new(10, 0, 0, 2));
        Interface { name: name.into(), description: String::new(), index: 1, address, up, tunnel, dns: vec![] }
    }

    #[test]
    fn picks_only_unambiguous_tunnels() {
        let all = [iface("Ethernet", false, true), iface("Proton", true, true)];
        assert_eq!(pick(&all, "").unwrap().name, "Proton");
        assert_eq!(pick(&all, "Ethernet").unwrap().name, "Ethernet");
        assert!(pick(&all, "Gone").is_none());
        assert!(pick(&[iface("a", true, true), iface("b", true, true)], "").is_none());
        // A VPN that has dropped must not be replaced by something else.
        let down = [iface("Ethernet", false, true), iface("Proton", true, false)];
        assert!(pick(&down, "").is_none() && pick(&down, "Proton").is_none());
    }

    #[test]
    fn recognizes_tunnels() {
        assert!(looks_like_tunnel(53, "ProtonVPN WireGuard Tunnel"));
        assert!(looks_like_tunnel(6, "Local Area Connection TAP-Windows Adapter V9"));
        assert!(!looks_like_tunnel(6, "Ethernet Realtek Gaming 2.5GbE Family Controller"));
        assert!(!looks_like_tunnel(53, "vEthernet (WSL) Hyper-V Virtual Ethernet Adapter"));
    }

    #[cfg(windows)]
    #[test]
    fn lists_the_loopback_interface() {
        assert!(list().iter().any(|i| i.address == Some(Ipv4Addr::LOCALHOST) && i.up && !i.tunnel));
    }

    /// A socket pinned to the loopback interface must not reach the outside.
    /// This is what keeps traffic inside a VPN.
    #[cfg(windows)]
    #[tokio::test]
    async fn pinning_is_enforced_by_the_system() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let mut lo = list().into_iter().find(|i| i.address == Some(Ipv4Addr::LOCALHOST)).unwrap();
        lo.connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).await.unwrap();
        // Leave the source address open, so only the interface index counts.
        lo.address = Some(Ipv4Addr::UNSPECIFIED);
        let outside = lo.connect(SocketAddrV4::new(Ipv4Addr::new(9, 9, 9, 9), 443));
        let res = tokio::time::timeout(std::time::Duration::from_secs(3), outside).await;
        assert!(!matches!(res, Ok(Ok(_))), "traffic escaped the interface");
    }
}
