//! Trackers added by the user. They can contain personal passkeys, so they are
//! kept with the passwords and never written in plain text.

use crate::{Error, Result};
use url::Url;

/// More would only slow down the start of a torrent.
pub const MAX: usize = 200;

/// Checks one address and returns it in its normal form.
pub fn check(text: &str) -> Result<String> {
    let bad = Error::Invalid("a tracker address starts with udp://, http:// or https://");
    let text = text.trim();
    if text.len() > 2000 || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad);
    }
    let Ok(url) = Url::parse(text) else { return Err(bad) };
    if !url.has_host() || url.host_str().is_none_or(str::is_empty) || !url.username().is_empty() || url.password().is_some() {
        return Err(bad);
    }
    match url.scheme() {
        "http" | "https" => {}
        "udp" if url.port().is_some() => {}
        "udp" => return Err(Error::Invalid("a UDP tracker needs a port, for example udp://tracker.example:1337")),
        _ => return Err(bad),
    }
    Ok(url.into())
}

/// Checks a list and leaves out what occurs twice.
pub fn check_all(list: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for t in list.iter().filter(|t| !t.trim().is_empty()) {
        let t = check(t)?;
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if out.len() > MAX {
        return Err(Error::Invalid("these are too many trackers"));
    }
    Ok(out)
}

/// Host only: the rest of an address can identify its user.
pub fn shown(tracker: &str) -> String {
    match Url::parse(tracker) {
        Ok(u) => format!("{}://{}", u.scheme(), u.host_str().unwrap_or("?")),
        Err(_) => "?".into(),
    }
}

/// All trackers for a torrent. Private torrents forbid others than their own,
/// and telling strangers about them could cost the user the account there.
pub fn join(torrent: &[String], private: bool, own: &[String], general: &[String]) -> Vec<String> {
    let mut out = torrent.to_vec();
    out.extend(own.iter().cloned());
    if !private {
        out.extend(general.iter().cloned());
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|t| seen.insert(t.trim_end_matches('/').to_owned()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accepts_tracker_addresses() {
        assert_eq!(check(" udp://Tracker.Example:1337/announce ").unwrap(), "udp://Tracker.Example:1337/announce");
        assert_eq!(check("https://t.example/abc/announce").unwrap(), "https://t.example/abc/announce");
        assert_eq!(check("udp://[2001:db8::1]:80").unwrap(), "udp://[2001:db8::1]:80");
        for bad in [
            "",
            "tracker.example",
            "udp://tracker.example",
            "ftp://t.example/",
            "file:///c:/x",
            "javascript:alert(1)",
            "http://",
            "http://me:pw@t.example/",
            "http://t.example/a b",
            "http://t.example/\nHost: x",
            "wss://t.example:1/",
        ] {
            assert!(check(bad).is_err(), "{bad:?}");
        }
        assert!(check(&format!("http://t.example/{}", "a".repeat(3000))).is_err());
    }

    #[test]
    fn lists_have_no_doubles_and_one_mistake_stops_all() {
        let l = |v: &[&str]| check_all(&v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(l(&["http://a.example/x", "", "http://a.example/x"]).unwrap().len(), 1);
        assert!(l(&["http://a.example/x", "nonsense"]).is_err());
    }

    #[test]
    fn private_torrents_get_no_strangers() {
        let v = |s: &str| vec![s.to_owned()];
        assert_eq!(join(&v("http://a/"), false, &v("http://b/"), &v("http://a")), ["http://a/", "http://b/"]);
        assert_eq!(join(&v("http://a/"), true, &v("http://b/"), &v("http://c/")), ["http://a/", "http://b/"]);
        assert_eq!(shown("https://t.example/SECRET/announce"), "https://t.example");
    }
}
