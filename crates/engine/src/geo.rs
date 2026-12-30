//! Country of an IP address, looked up on this computer only.
//!
//! The table is part of the program file. Windows reads just the pages a
//! search touches, so it costs no memory while nobody looks at peers.
//! Data: Number Resource Organization (nro.net), CC BY 4.0, through
//! ip-location-db. It is built by `scripts/assets.py`.

use std::net::IpAddr;

static DATA: &[u8] = include_bytes!("../assets/geo.bin");

fn number<const N: usize>(at: usize) -> u64 {
    let mut b = [0u8; 8];
    b[..N].copy_from_slice(&DATA[at..at + N]);
    u64::from_le_bytes(b)
}

/// Two-letter code, or `None` for private and unknown addresses.
pub fn country(ip: IpAddr) -> Option<&'static str> {
    let ip = ip.to_canonical();
    // The registries list some of these under the country that runs them.
    let nowhere = match ip {
        IpAddr::V4(a) => {
            let shared = a.octets()[0] == 100 && a.octets()[1] & 0xc0 == 64;
            shared
                || a.is_private()
                || a.is_loopback()
                || a.is_link_local()
                || a.is_multicast()
                || a.is_broadcast()
                || a.is_unspecified()
        }
        IpAddr::V6(a) => {
            a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local() || a.is_multicast() || a.is_unspecified()
        }
    };
    if nowhere {
        return None;
    }
    let (codes, v4, v6) = (number::<4>(0) as usize, number::<4>(4) as usize, number::<4>(8) as usize);
    let first = 12 + codes * 2;
    let index = match ip {
        IpAddr::V4(a) => find::<4>(first, v4, u32::from(a).into()),
        IpAddr::V6(a) => find::<8>(first + v4 * 5, v6, (u128::from(a) >> 64) as u64),
    }?;
    // The first code stands for "nobody".
    (index > 0).then(|| std::str::from_utf8(&DATA[12 + index * 2..14 + index * 2]).ok())?
}

/// Index of the country whose range contains `key`: `n` sorted starts,
/// followed by one byte for each.
fn find<const N: usize>(table: usize, n: usize, key: u64) -> Option<usize> {
    let (mut low, mut high) = (0, n);
    while low < high {
        let mid = (low + high) / 2;
        if number::<N>(table + mid * N) <= key {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low.checked_sub(1).map(|i| DATA[table + n * N + i].into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_countries_offline() {
        let c = |ip: &str| country(ip.parse().unwrap());
        // Addresses of registries and universities that do not move.
        assert_eq!([c("193.0.6.139"), c("141.20.1.1"), c("133.11.0.1")], [Some("NL"), Some("DE"), Some("JP")]);
        assert_eq!(c("2001:67c:2e8:22::1"), Some("NL"));
        assert_eq!(c("::ffff:141.20.1.1"), Some("DE"), "mapped addresses");
        for private in ["10.0.0.1", "192.168.1.1", "127.0.0.1", "0.0.0.0", "255.255.255.255", "::1", "fe80::1"] {
            assert_eq!(c(private), None, "{private}");
        }
    }

    #[test]
    fn every_entry_is_readable() {
        for i in 0..=255u8 {
            let _ = country([i, 1, 2, 3].into());
            let _ = country(IpAddr::V6((u128::from(i) << 120 | 7).into()));
        }
    }
}
