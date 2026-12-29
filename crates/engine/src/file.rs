use crate::Result;
use percent_encoding::percent_decode_str;
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

/// Opens the partial file for writing and reserves its final size.
pub fn open_part(path: &Path, total: Option<u64>, fresh: bool) -> Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = OpenOptions::new().write(true).create(true).truncate(fresh).open(path)?;
    if let Some(total) = total {
        if file.metadata()?.len() != total {
            mark_sparse(&file);
            file.set_len(total)?;
        }
    }
    Ok(file)
}

/// Without this NTFS zero-fills everything in front of the first write to the
/// end of a file, which stalls segmented downloads of large files.
#[cfg(windows)]
pub fn mark_sparse(file: &File) {
    use std::{
        os::windows::io::AsRawHandle,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::System::{Ioctl::FSCTL_SET_SPARSE, IO::DeviceIoControl};
    let mut returned = 0u32;
    // SAFETY: the handle is valid for the duration of the call and this control
    // code needs neither input nor output buffers. Failure is harmless (FAT32).
    unsafe {
        DeviceIoControl(file.as_raw_handle(), FSCTL_SET_SPARSE, null(), 0, null_mut(), 0, &mut returned, null_mut());
    }
}

#[cfg(not(windows))]
pub fn mark_sparse(_: &File) {}

pub fn write_all_at(file: &File, mut buf: &[u8], mut offset: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_write(file, buf, offset)?;
        #[cfg(not(windows))]
        let n = std::os::unix::fs::FileExt::write_at(file, buf, offset)?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

/// Tags the file as coming from the internet so SmartScreen and Office
/// treat it like any browser download.
pub fn mark_of_the_web(path: &Path) {
    if cfg!(windows) {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

/// Finds a name that collides neither with a file, a partial file nor `taken`.
pub fn unique_name(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> String {
    let free = |n: &str| {
        let p = dir.join(n);
        !p.exists() && !dir.join(format!("{n}.ddpart")).exists() && !taken(&p)
    };
    if free(name) {
        return name.to_owned();
    }
    let (stem, ext) = split_ext(name);
    (1..).map(|i| format!("{stem} ({i}){ext}")).find(|n| free(n)).unwrap()
}

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => {
            let i = if name[..i].ends_with(".tar") && i > 4 { i - 4 } else { i };
            name.split_at(i)
        }
        _ => (name, ""),
    }
}

/// Turns untrusted text into a single safe Windows file name.
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        // Bidi controls can disguise an extension ("gpj.exe").
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_owned();
    if s.chars().count() > 180 {
        let (stem, ext) = split_ext(&s);
        let ext: String = ext.chars().take(20).collect();
        s = stem.chars().take(180 - ext.chars().count()).collect::<String>() + &ext;
    }
    let base = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |p: &str| base.strip_prefix(p).is_some_and(|r| r.len() == 1 && r.as_bytes()[0].is_ascii_digit());
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
        s.insert(0, '_');
    }
    if s.is_empty() {
        "download".into()
    } else {
        s
    }
}

/// Reads the name from a `Content-Disposition` header (RFC 6266).
pub fn name_from_disposition(value: &[u8]) -> Option<String> {
    let text = String::from_utf8(value.to_vec()).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
    let mut plain = None;
    for param in split_params(&text).into_iter().skip(1) {
        let Some((key, val)) = param.split_once('=') else { continue };
        let val = val.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "filename*" => {
                let mut it = val.trim_matches('"').splitn(3, '\'');
                if let (Some(_), Some(_), Some(enc)) = (it.next(), it.next(), it.next()) {
                    let name = percent_decode_str(enc).decode_utf8_lossy().into_owned();
                    if !name.is_empty() {
                        return Some(name);
                    }
                }
            }
            "filename" => {
                let v = val.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(val);
                let v = v.replace("\\\"", "\"");
                let decoded = percent_decode_str(&v).decode_utf8().map(|s| s.into_owned()).unwrap_or(v.clone());
                plain = Some(decoded).filter(|s| !s.is_empty());
            }
            _ => {}
        }
    }
    plain
}

/// Splits on `;` outside of quotes.
fn split_params(s: &str) -> Vec<&str> {
    let (mut out, mut from, mut quoted, mut escaped) = (Vec::new(), 0, false, false);
    for (i, c) in s.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

pub fn name_from_url(url: &url::Url) -> Option<String> {
    let last = url.path_segments()?.rfind(|s| !s.is_empty())?;
    Some(percent_decode_str(last).decode_utf8_lossy().into_owned())
}

pub fn extension_for(content_type: &str) -> Option<&'static str> {
    Some(match content_type.split(';').next()?.trim().to_ascii_lowercase().as_str() {
        "application/pdf" => "pdf",
        "application/zip" | "application/x-zip-compressed" => "zip",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/x-7z-compressed" => "7z",
        "application/vnd.rar" | "application/x-rar-compressed" => "rar",
        "application/json" => "json",
        "application/x-msdownload" => "exe",
        "application/x-msi" => "msi",
        "application/vnd.apple.mpegurl" | "application/x-mpegurl" | "audio/mpegurl" => "m3u8",
        "text/html" => "html",
        "text/plain" => "txt",
        "text/csv" => "csv",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "video/mp2t" => "ts",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        _ => return None,
    })
}

pub async fn verify_checksum(path: PathBuf, expected: String) -> Result<()> {
    use md5::Md5;
    use sha2::{Digest, Sha256};
    fn hash<D: Digest>(path: &Path) -> std::io::Result<String> {
        use std::io::Read;
        let (mut f, mut h, mut buf) = (File::open(path)?, D::new(), vec![0u8; 1 << 20]);
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect());
            }
            h.update(&buf[..n]);
        }
    }
    let ok = tokio::task::spawn_blocking(move || -> std::io::Result<bool> {
        let (algo, want) = expected.split_once(':').unwrap_or(("", &expected));
        let got = if algo == "md5" { hash::<Md5>(&path)? } else { hash::<Sha256>(&path)? };
        Ok(got.eq_ignore_ascii_case(want))
    })
    .await
    .map_err(std::io::Error::other)??;
    if ok {
        Ok(())
    } else {
        Err(crate::Error::Checksum)
    }
}

/// Accepts a bare or prefixed MD5/SHA-256 value.
pub fn normalize_checksum(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_lowercase();
    let hex = s.rsplit(':').next()?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        32 => Some(format!("md5:{hex}")),
        64 => Some(format!("sha256:{hex}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_hostile_names() {
        assert_eq!(sanitize("../../evil.exe"), ".._.._evil.exe");
        assert_eq!(sanitize("a:b?.txt. . "), "a_b_.txt");
        assert_eq!(sanitize("con.txt"), "_con.txt");
        assert_eq!(sanitize("COM1"), "_COM1");
        assert_eq!(sanitize("common.txt"), "common.txt");
        assert_eq!(sanitize("photo\u{202e}gpj.exe"), "photogpj.exe");
        assert_eq!(sanitize("  "), "download");
        let long = sanitize(&("ü".repeat(400) + ".zip"));
        assert!(long.chars().count() == 180 && long.ends_with(".zip"));
    }

    #[test]
    fn parses_content_disposition() {
        let p = |s: &str| name_from_disposition(s.as_bytes());
        assert_eq!(p("attachment; filename=\"a; b.zip\"").as_deref(), Some("a; b.zip"));
        assert_eq!(p("attachment; filename=x.zip; filename*=UTF-8''%C3%BCber.zip").as_deref(), Some("über.zip"));
        assert_eq!(p("attachment; filename=plain.bin").as_deref(), Some("plain.bin"));
        assert_eq!(p("inline"), None);
        assert_eq!(name_from_disposition(b"attachment; filename=\"\xfcber.zip\"").as_deref(), Some("über.zip"));
    }

    #[test]
    fn names_from_urls() {
        let n = |s: &str| name_from_url(&url::Url::parse(s).unwrap());
        assert_eq!(n("https://x.example/a/My%20File.zip?sig=1").as_deref(), Some("My File.zip"));
        assert_eq!(n("https://x.example/"), None);
    }

    #[test]
    fn picks_unique_names() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.tar.gz"), "").unwrap();
        std::fs::write(d.path().join("b.zip.ddpart"), "").unwrap();
        assert_eq!(unique_name(d.path(), "a.tar.gz", |_| false), "a (1).tar.gz");
        assert_eq!(unique_name(d.path(), "b.zip", |_| false), "b (1).zip");
        assert_eq!(unique_name(d.path(), "c.zip", |_| false), "c.zip");
    }

    #[test]
    fn checksum_formats() {
        assert_eq!(normalize_checksum(&"A".repeat(32)), Some(format!("md5:{}", "a".repeat(32))));
        assert_eq!(normalize_checksum(&format!("SHA256:{}", "0".repeat(64))), Some(format!("sha256:{}", "0".repeat(64))));
        assert_eq!(normalize_checksum("xyz"), None);
    }
}
