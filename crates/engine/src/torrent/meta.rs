//! Reading and rewriting torrent files and magnet links.

use crate::{
    bundle,
    model::{FileEntry, SourceKind},
    Error, Result,
};
use librqbit_core::{
    magnet::Magnet,
    torrent_metainfo::{torrent_from_bytes, TorrentMetaV1Borrowed},
};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};

const MAX_FILES: usize = 100_000;

#[derive(Debug, Clone)]
pub struct Torrent {
    pub name: String,
    pub hash: String,
    /// All files are selected; padding is not.
    pub files: Vec<FileEntry>,
    pub trackers: Vec<String>,
    pub private: bool,
    pub pieces: u32,
    pub piece_size: u32,
    pub comment: String,
    pub created_by: String,
    pub created: Option<i64>,
    /// The bencoded `info` dictionary, byte for byte.
    info: Vec<u8>,
}

impl Torrent {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let bad = || Error::Invalid("this is not a valid torrent file");
        if !numbers_fit(bytes) {
            return Err(bad());
        }
        let meta: TorrentMetaV1Borrowed = torrent_from_bytes(bytes).map_err(|_| bad())?;
        let info = meta.info.raw_bytes.as_ref().to_vec();
        let hash = meta.info_hash.as_string();
        let trackers = meta.iter_announce().filter_map(|t| std::str::from_utf8(t.as_ref()).ok()).map(str::to_owned).collect();
        let text = |t: Option<&[u8]>| -> String {
            String::from_utf8_lossy(t.unwrap_or_default()).chars().filter(|c| !c.is_control()).take(500).collect()
        };
        let (comment, created_by) =
            (text(meta.comment.as_ref().map(|c| c.as_ref())), text(meta.created_by.as_ref().map(|c| c.as_ref())));
        let created = meta.creation_date.and_then(|d| i64::try_from(d).ok());
        let (private, piece_size) = (meta.info.data.private, meta.info.data.piece_length);
        let pieces = (meta.info.data.pieces.as_ref().len() / 20) as u32;
        let valid = meta.info.data.validate().map_err(|_| bad())?;
        let name = crate::file::sanitize(&valid.name_or_else(|| hash.clone()));
        let mut files: Vec<FileEntry> = valid
            .iter_file_details()
            .take(MAX_FILES + 1)
            .map(|f| FileEntry {
                path: bundle::safe_path(f.filename.iter_components()),
                size: f.len,
                done: 0,
                selected: !f.attrs().padding,
            })
            .collect();
        if files.len() > MAX_FILES {
            return Err(Error::Invalid("the torrent contains too many files"));
        }
        bundle::unique_paths(&mut files);
        Ok(Self { name, hash, files, trackers, private, pieces, piece_size, comment, created_by, created, info })
    }

    /// The same torrent with other trackers. The info hash does not change.
    pub fn with_trackers(&self, trackers: &[String]) -> Result<Vec<u8>> {
        let text = |out: &mut Vec<u8>, s: &str| {
            out.extend(format!("{}:", s.len()).bytes());
            out.extend(s.bytes());
        };
        let mut out = vec![b'd'];
        if let Some(first) = trackers.first() {
            text(&mut out, "announce");
            text(&mut out, first);
            text(&mut out, "announce-list");
            out.push(b'l');
            for t in trackers {
                out.push(b'l');
                text(&mut out, t);
                out.push(b'e');
            }
            out.push(b'e');
        }
        text(&mut out, "info");
        out.extend_from_slice(&self.info);
        out.push(b'e');
        Ok(out)
    }
}

/// Whether every number in the bencoded data fits 64 bits. The decoder does not
/// check that and silently wraps around.
fn numbers_fit(mut b: &[u8]) -> bool {
    let until = |b: &[u8], end: u8| b.iter().take(22).position(|&c| c == end);
    let number = |b: &[u8]| std::str::from_utf8(b).ok()?.parse::<i64>().ok();
    while let Some(&first) = b.first() {
        let skip = match first {
            b'd' | b'l' | b'e' => Some(1),
            b'i' => until(b, b'e').and_then(|end| number(&b[1..end]).map(|_| end + 1)),
            b'0'..=b'9' => until(b, b':').and_then(|end| usize::try_from(number(&b[..end])?).ok()?.checked_add(end + 1)),
            _ => None,
        };
        match skip.and_then(|n| b.get(n..)) {
            Some(rest) => b = rest,
            None => return false,
        }
    }
    true
}

pub fn magnet(link: &str) -> Result<Magnet> {
    let m = Magnet::parse(link.trim()).map_err(|_| Error::Invalid("this is not a valid magnet link"))?;
    m.as_id20().ok_or(Error::Invalid("torrents of version 2 only are not supported"))?;
    Ok(m)
}

pub fn info_hash(link: &str) -> Result<String> {
    Ok(magnet(link)?.as_id20().map(|h| h.as_string()).unwrap_or_default())
}

pub fn magnet_name(link: &str) -> Result<String> {
    let m = magnet(link)?;
    Ok(m.name.clone().filter(|n| !n.trim().is_empty()).map(|n| crate::file::sanitize(&n)).unwrap_or(info_hash(link)?))
}

pub fn rebuild_magnet(link: &Magnet, trackers: &[String]) -> String {
    let mut out = format!("magnet:?xt=urn:btih:{}", link.as_id20().map(|h| h.as_string()).unwrap_or_default());
    for t in trackers {
        out.push_str("&tr=");
        out.extend(utf8_percent_encode(t, NON_ALPHANUMERIC));
    }
    out
}

/// Tells torrent files and NZBs from their contents, not their name.
pub fn inspect(bytes: &[u8]) -> Option<SourceKind> {
    if bytes.starts_with(b"d") && Torrent::parse(bytes).is_ok() {
        return Some(SourceKind::Torrent);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    head.to_ascii_lowercase().contains("<nzb").then_some(SourceKind::Nzb)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Builds a torrent file for `files` (path components and contents).
    pub fn build(name: &str, files: &[(&[&str], &[u8])], trackers: &[String]) -> Vec<u8> {
        use sha1::{Digest, Sha1};
        const PIECE: usize = 16 * 1024;
        let all: Vec<u8> = files.iter().flat_map(|f| f.1).copied().collect();
        let pieces: Vec<u8> = all.chunks(PIECE).flat_map(|c| Sha1::digest(c).to_vec()).collect();
        let s = |v: &[u8]| [format!("{}:", v.len()).as_bytes(), v].concat();
        let mut info = b"d5:filesl".to_vec();
        for (path, data) in files {
            info.extend(format!("d6:lengthi{}e4:pathl", data.len()).bytes());
            path.iter().for_each(|p| info.extend(s(p.as_bytes())));
            info.extend(b"ee");
        }
        info.extend(b"e4:name");
        info.extend(s(name.as_bytes()));
        info.extend(format!("12:piece lengthi{PIECE}e6:pieces").bytes());
        info.extend(s(&pieces));
        info.push(b'e');
        let mut out = b"d8:announce".to_vec();
        out.extend(s(trackers.first().map_or("", String::as_str).as_bytes()));
        out.extend(b"13:announce-listl");
        trackers.iter().for_each(|t| out.extend([b"l".to_vec(), s(t.as_bytes()), b"e".to_vec()].concat()));
        out.extend(b"e7:comment");
        out.extend(s(b"See https://www.example.org/t/1"));
        out.extend(b"4:info");
        out.extend(info);
        out.push(b'e');
        out
    }

    #[test]
    fn rewrites_trackers_without_touching_the_hash() {
        let old = ["udp://a.example:1/announce".to_owned(), "https://b.example/announce".to_owned()];
        let bytes = build("Name", &[(&["a.txt"], b"hello"), (&["d", "b.txt"], b"world")], &old);
        let t = Torrent::parse(&bytes).unwrap();
        assert_eq!((t.name.as_str(), t.trackers.as_slice()), ("Name", &old[..]));
        assert_eq!(t.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt", "d/b.txt"]);
        assert_eq!((t.comment.as_str(), t.private, t.pieces), ("See https://www.example.org/t/1", false, 1));
        let bare = Torrent::parse(&t.with_trackers(&[]).unwrap()).unwrap();
        assert!(bare.trackers.is_empty());
        assert_eq!(bare.hash, t.hash);
        assert_eq!(inspect(&bytes), Some(SourceKind::Torrent));
    }

    #[test]
    fn hostile_names_are_tamed() {
        let files: &[(&[&str], &[u8])] =
            &[(&["C:evil.exe"], b"1"), (&["a.txt:hidden"], b"2"), (&["CON"], b"3"), (&["con"], b"4")];
        let t = Torrent::parse(&build("..", files, &[])).unwrap();
        assert_eq!(t.name, "download");
        let paths: Vec<_> = t.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["C_evil.exe", "a.txt_hidden", "_CON", "_con (1)"]);
        assert!(Torrent::parse(&build("x", &[(&["..", "up"], b"1")], &[])).is_err());
        assert!(Torrent::parse(b"d4:infod").is_err() && Torrent::parse(b"").is_err());
    }

    #[test]
    fn magnets() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let link = format!("magnet:?xt=urn:btih:{hash}&dn=My%20File&tr=udp%3A%2F%2Ft.example%3A1&tr=https%3A%2F%2Fu.example%2Fa");
        assert_eq!(info_hash(&link).unwrap(), hash);
        assert_eq!(magnet_name(&link).unwrap(), "My File");
        let m = magnet(&link).unwrap();
        let only = rebuild_magnet(&m, &["https://u.example/a?x=1&y".into()]);
        assert_eq!(magnet(&only).unwrap().trackers, ["https://u.example/a?x=1&y"]);
        assert!(magnet("magnet:?dn=x").is_err() && magnet("https://x.example").is_err());
    }
}

#[cfg(test)]
mod hostile {
    use super::*;

    #[test]
    fn damaged_input_never_panics() {
        let sample = b"d8:announce20:http://t.example/ann4:infod6:lengthi5e4:name5:a.bin12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";
        crate::mangle::mangle(sample, |x| {
            let _ = Torrent::parse(x);
            let _ = inspect(x);
        });
    }
}
