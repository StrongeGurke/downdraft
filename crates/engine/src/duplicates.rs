//! Whether something has been loaded before. Only the same address, torrent or
//! checksum counts as certain; everything else is a hint. Nothing is ever
//! removed because of it.

use crate::{
    history::{clean_url, Record},
    http,
    model::{Id, Item, Status},
    torrent,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    SameAddress,
    SameTorrent,
    SameChecksum,
    /// The same up to the order of parameters, tracking or `http`/`https`.
    SimilarAddress,
    /// A file of this name and size is in the folder.
    FileExists,
    /// Downloaded before and since removed from the list.
    History,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Duplicate {
    pub reason: Reason,
    /// The entry in the list.
    pub id: Option<Id>,
    /// The file that is there.
    pub path: Option<PathBuf>,
}

impl Duplicate {
    pub fn certain(&self) -> bool {
        matches!(self.reason, Reason::SameAddress | Reason::SameTorrent | Reason::SameChecksum)
    }
}

/// A form in which two addresses of the same file are equal.
pub fn normalize(url: &str) -> String {
    let Ok(mut u) = Url::parse(url) else { return url.into() };
    u.set_fragment(None);
    http::strip_tracking(&mut u);
    if u.scheme() == "http" {
        let _ = u.set_scheme("https");
    }
    let mut pairs: Vec<(String, String)> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    pairs.sort();
    if pairs.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(pairs);
    }
    u.into()
}

/// What a new download is compared with.
pub struct Wanted<'a> {
    pub url: &'a str,
    pub checksum: Option<&'a str>,
    /// Where it would be written, and its size if known.
    pub target: Option<(PathBuf, u64)>,
}

pub fn find(wanted: &Wanted, items: &[Item], history: impl Fn(&dyn Fn(&Record) -> bool) -> Option<Record>) -> Option<Duplicate> {
    let entry = |i: &Item, reason| Duplicate {
        reason,
        id: Some(i.id),
        path: Some(i.path()).filter(|p| i.status == Status::Completed && p.exists()),
    };
    let magnet = wanted.url.starts_with("magnet:");
    let hash = magnet.then(|| torrent::info_hash(wanted.url).ok()).flatten();
    let same_torrent = |u: &str| hash.is_some() && u.starts_with("magnet:") && torrent::info_hash(u).ok() == hash;
    let normal = normalize(wanted.url);
    let web = wanted.url.starts_with("http");

    if let Some(i) = items.iter().find(|i| same_torrent(&i.url)) {
        return Some(entry(i, Reason::SameTorrent));
    }
    if let Some(i) = items.iter().find(|i| !wanted.url.is_empty() && i.url == wanted.url) {
        return Some(entry(i, Reason::SameAddress));
    }
    if wanted.checksum.is_some() {
        if let Some(i) = items.iter().find(|i| i.status == Status::Completed && i.checksum.as_deref() == wanted.checksum) {
            return Some(entry(i, Reason::SameChecksum));
        }
    }
    if let Some(i) = items.iter().find(|i| web && normalize(&i.url) == normal) {
        return Some(entry(i, Reason::SimilarAddress));
    }
    let cleaned = clean_url(wanted.url);
    let before = history(&|r: &Record| {
        r.ok && (wanted.checksum.is_some() && r.checksum.as_deref() == wanted.checksum
            || same_torrent(&r.url)
            || web && !cleaned.is_empty() && normalize(&r.url) == normalize(&cleaned))
    });
    if let Some(r) = before {
        return Some(Duplicate { reason: Reason::History, id: None, path: Some(r.path).filter(|p| p.is_file()) });
    }
    let (path, size) = wanted.target.clone()?;
    let there = path.metadata().is_ok_and(|m| m.is_file() && m.len() == size);
    there.then_some(Duplicate { reason: Reason::FileExists, id: None, path: Some(path) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(url: &str) -> Wanted<'_> {
        Wanted { url, checksum: None, target: None }
    }

    #[test]
    fn tells_certain_from_possible() {
        let item = |id, url: &str| Item { id, url: url.into(), ..Item::default() };
        let items =
            [item(1, "https://x.example/f?b=2&a=1"), item(2, "magnet:?xt=urn:btih:0123456789012345678901234567890123456789")];
        let none = |_: &dyn Fn(&Record) -> bool| None;
        let find = |u: &str| find(&wanted(u), &items, none).map(|d| (d.reason, d.id, d.certain()));
        assert_eq!(find("https://x.example/f?b=2&a=1"), Some((Reason::SameAddress, Some(1), true)));
        assert_eq!(find("http://X.example:80/f?a=1&b=2&utm_source=z#top"), Some((Reason::SimilarAddress, Some(1), false)));
        assert_eq!(
            find("magnet:?dn=x&xt=urn:btih:0123456789012345678901234567890123456789"),
            Some((Reason::SameTorrent, Some(2), true))
        );
        assert_eq!(find("https://x.example/f?a=2"), None);
    }

    #[test]
    fn finds_earlier_downloads_and_existing_files() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("f.bin");
        std::fs::write(&path, b"1234").unwrap();
        let old = Record { url: "https://x.example/f".into(), ok: true, ..Record::default() };
        let history = |which: &dyn Fn(&Record) -> bool| which(&old).then(|| old.clone());
        let found = find(&wanted("https://x.example/f"), &[], history).unwrap();
        assert_eq!(found.reason, Reason::History);
        let target = Wanted { target: Some((path.clone(), 4)), ..wanted("https://y.example/f.bin") };
        assert_eq!(find(&target, &[], history).unwrap().reason, Reason::FileExists);
        let other_size = Wanted { target: Some((path, 5)), ..wanted("https://y.example/f.bin") };
        assert!(find(&other_size, &[], history).is_none());
    }
}
