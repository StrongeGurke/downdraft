//! A minimal resolver whose queries leave through one interface only. The
//! system resolver may ask servers of the normal connection as well.

use super::Interface;
use crate::{Error, Result};
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    time::Duration,
};
use tokio::net::UdpSocket;

/// Used through the tunnel if the adapter has no server of its own (Quad9).
const FALLBACK: Ipv4Addr = Ipv4Addr::new(9, 9, 9, 9);

pub async fn resolve(via: &Interface, host: &str) -> Result<Vec<Ipv4Addr>> {
    if let Ok(ip) = host.parse() {
        return Ok(vec![ip]);
    }
    if host.contains(':') {
        return Err(Error::Network("IPv6 is not used with VPN binding".into()));
    }
    let own = via.dns.iter().copied().filter(|a| !a.is_loopback());
    let mut last = None;
    for server in own.chain([FALLBACK]).take(3) {
        match ask(via, server, host).await {
            Ok(list) if !list.is_empty() => return Ok(list),
            Ok(_) => last = Some(Error::Network("no IPv4 address found, and the VPN route only uses IPv4".into())),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or(Error::InvalidUrl))
}

async fn ask(via: &Interface, server: Ipv4Addr, host: &str) -> Result<Vec<Ipv4Addr>> {
    let mut id = [0u8; 2];
    getrandom::fill(&mut id).map_err(std::io::Error::other)?;
    let query = encode(id, host).ok_or(Error::InvalidUrl)?;
    let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
    via.pin(&socket)?;
    socket.set_nonblocking(true)?;
    let socket = UdpSocket::from_std(socket.into())?;
    // Connected, so answers from anyone else are dropped.
    socket.connect(SocketAddrV4::new(server, 53)).await?;
    let mut buf = [0u8; 1500];
    for _ in 0..2 {
        socket.send(&query).await?;
        if let Ok(n) = tokio::time::timeout(Duration::from_secs(3), socket.recv(&mut buf)).await {
            return decode(&query, &buf[..n?]).ok_or(Error::Network("invalid DNS answer".into()));
        }
    }
    Err(Error::Network("the DNS server did not answer".into()))
}

fn encode(id: [u8; 2], host: &str) -> Option<Vec<u8>> {
    let mut q = vec![id[0], id[1], 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in host.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 || !label.is_ascii() {
            return None;
        }
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.extend([0, 0, 1, 0, 1]);
    (q.len() < 300).then_some(q)
}

/// Reads the A records of an answer to `query`.
fn decode(query: &[u8], a: &[u8]) -> Option<Vec<Ipv4Addr>> {
    let word = |i: usize| Some(u16::from_be_bytes([*a.get(i)?, *a.get(i + 1)?]));
    // Same id, a response, and the question repeated.
    let question = a.get(12..query.len())?;
    if a[..2] != query[..2] || a[2] & 0x80 == 0 || !question.eq_ignore_ascii_case(&query[12..]) {
        return None;
    }
    match a[3] & 0x0f {
        0 => {}
        3 => return Some(Vec::new()),
        _ => return None,
    }
    let (mut at, mut out) = (query.len(), Vec::new());
    for _ in 0..word(6)? {
        // Skip the name: labels, ended by zero or a pointer.
        loop {
            match *a.get(at)? {
                0 => break at += 1,
                n if n & 0xc0 == 0xc0 => break at += 2,
                n => at += 1 + n as usize,
            }
        }
        let (kind, len) = (word(at)?, word(at + 8)? as usize);
        let data = a.get(at + 10..at + 10 + len)?;
        if kind == 1 && len == 4 {
            out.push(Ipv4Addr::new(data[0], data[1], data[2], data[3]));
        }
        at += 10 + len;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(q: &[u8]) -> Vec<u8> {
        let mut a = q.to_vec();
        a[2] = 0x81;
        a[3] = 0x80;
        a[7] = 2;
        // CNAME, then A, both with a compressed name
        a.extend([0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 9, 0, 2, 0xc0, 12]);
        a.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 1, 2, 3, 4]);
        a
    }

    #[test]
    fn round_trip() {
        let q = encode([7, 8], "www.example.org").unwrap();
        assert_eq!(decode(&q, &answer(&q)), Some(vec![Ipv4Addr::new(1, 2, 3, 4)]));
    }

    #[test]
    fn rejects_forged_and_broken_answers() {
        let q = encode([7, 8], "www.example.org").unwrap();
        let good = answer(&q);
        let mut other_id = good.clone();
        other_id[0] = 9;
        assert_eq!(decode(&q, &other_id), None);
        let mut other_name = good.clone();
        other_name[14] = b'x';
        assert_eq!(decode(&q, &other_name), None);
        for n in 0..good.len() {
            let _ = decode(&q, &good[..n]); // must not panic
        }
        assert!(encode([0, 0], "a..b").is_none() && encode([0, 0], &"a".repeat(64)).is_none());
    }
}

#[cfg(test)]
mod hostile {
    use super::*;

    #[test]
    fn damaged_input_never_panics() {
        let q = encode([7, 8], "www.example.org").unwrap();
        let mut a = q.clone();
        a[2] = 0x81;
        a[7] = 1;
        a.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 1, 2, 3, 4]);
        crate::mangle::mangle(&a, |x| {
            let _ = decode(&q, x);
        });
    }
}
