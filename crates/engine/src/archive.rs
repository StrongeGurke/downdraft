//! Unpacks archives with 7-Zip.

use crate::{bundle, file, job::Live, model::ExtractLimits, process, Error, Result};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// An installed 7-Zip or the one fetched by the app.
pub fn find(components: &Path) -> Option<PathBuf> {
    let installed = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|d| Path::new(&d).join("7-Zip").join("7z.exe"));
    installed.chain([components.join("7zip").join("7z.exe")]).find(|p| p.is_file())
}

/// Number of a volume in a split archive, 1 for ordinary ones.
fn volume(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    let (stem, ext) = name.rsplit_once('.')?;
    let number = |s: &str| if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) { s.parse::<u32>().ok() } else { None };
    match ext {
        "rar" => match stem.rsplit_once(".part").and_then(|(_, n)| number(n)) {
            Some(n) => Some(n),
            None => Some(1),
        },
        "7z" | "zip" => Some(1),
        // name.7z.001, name.zip.001 and plain name.001
        _ if ext.len() == 3 && number(ext).is_some() => number(ext),
        // name.rar, name.r00, name.r01 ...
        _ if ext.len() == 3 && ext.starts_with(['r', 's']) => number(&ext[1..]).map(|n| n + 2),
        _ => None,
    }
}

pub fn is_first_volume(path: &Path) -> bool {
    volume(path) == Some(1)
}

pub fn is_volume(path: &Path) -> bool {
    volume(path).is_some()
}

/// Whether other files belong to the same archive.
pub fn is_split(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let numbered = name.rsplit_once('.').is_some_and(|(_, e)| e.len() == 3 && e.bytes().all(|b| b.is_ascii_digit()));
    let part = name.ends_with(".rar") && name.trim_end_matches(".rar").rsplit_once(".part").is_some();
    numbered || part || path.with_extension("r00").is_file() || path.with_extension("z01").is_file()
}

/// What a listing says an archive holds.
#[derive(Debug, Default, PartialEq)]
struct Contents {
    files: u64,
    bytes: u64,
}

/// Reads the technical listing of 7-Zip and refuses entries that would end up
/// outside of the folder.
fn inspect(listing: &str) -> Result<Contents> {
    let mut out = Contents::default();
    for line in listing.lines() {
        let Some((key, value)) = line.split_once(" = ") else { continue };
        match key {
            "Path" => {
                out.files += 1;
                let outside = value.starts_with(['/', '\\'])
                    || value.as_bytes().get(1) == Some(&b':')
                    || value
                        .split(['/', '\\'])
                        .any(|part| part.trim_end_matches([' ', '.']).is_empty() && part.starts_with(".."));
                if outside {
                    return Err(Error::Archive("it contains a path that leads outside of its folder"));
                }
            }
            "Size" => out.bytes = out.bytes.saturating_add(value.trim().parse().unwrap_or(0)),
            "Symbolic Link" | "Hard Link" if !value.trim().is_empty() => {
                return Err(Error::Archive("it contains links"));
            }
            // Zip files only say so in the permissions they carry.
            "Attributes" if value.split_whitespace().any(|a| a.len() == 10 && a.starts_with('l')) => {
                return Err(Error::Archive("it contains links"));
            }
            _ => {}
        }
    }
    Ok(out)
}

fn within(contents: &Contents, packed: u64, limits: &ExtractLimits) -> Result<()> {
    const GIB: u64 = 1 << 30;
    if contents.files > limits.max_files.into() {
        return Err(Error::Archive("it holds more files than allowed"));
    }
    if contents.bytes > u64::from(limits.max_gib).saturating_mul(GIB) {
        return Err(Error::Archive("its contents are larger than allowed"));
    }
    // Honest archives never come close to this.
    if contents.bytes > 4 * GIB && contents.bytes / packed.max(1) > 500 {
        return Err(Error::Archive("it expands suspiciously far"));
    }
    Ok(())
}

fn password_line(password: Option<&str>) -> String {
    format!("{}\n", password.unwrap_or("").replace(['\r', '\n'], ""))
}

/// Looks at the contents before anything is written.
async fn check(tool: &Path, archive: &Path, password: Option<&str>, limits: &ExtractLimits) -> Result<()> {
    let mut cmd = process::command(tool);
    cmd.args(["l", "-slt", "-ba", "-sccUTF-8", "-spd", "--"])
        .arg(archive)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = process::spawn(&mut cmd)?;
    let mut input = child.stdin.take().expect("stdin is piped");
    let _ = input.write_all(password_line(password).as_bytes()).await;
    drop(input);
    let mut out = child.stdout.take().expect("stdout is piped").take(64 << 20);
    let mut listing = Vec::new();
    out.read_to_end(&mut listing).await?;
    if listing.len() == 64 << 20 {
        return Err(Error::Archive("it holds more files than allowed"));
    }
    if !matches!(child.wait().await?.code(), Some(0 | 1)) {
        return Err(Error::Invalid("the archive could not be unpacked, it is damaged or needs a password"));
    }
    let contents = inspect(&String::from_utf8_lossy(&listing))?;
    within(&contents, packed_size(archive), limits)
}

/// Size of the archive, with all volumes if it has several.
fn packed_size(archive: &Path) -> u64 {
    let own = |p: &Path| p.metadata().map_or(0, |m| m.len());
    if !is_split(archive) {
        return own(archive);
    }
    let Some(entries) = archive.parent().and_then(|d| std::fs::read_dir(d).ok()) else { return own(archive) };
    entries.flatten().map(|e| e.path()).filter(|p| is_volume(p)).map(|p| own(&p)).sum()
}

fn size_of(dir: &Path) -> Contents {
    let mut files = Vec::new();
    let _ = bundle::walk(dir, &mut files);
    Contents { files: files.len() as u64, bytes: files.iter().map(|f| f.metadata().map_or(0, |m| m.len())).sum() }
}

fn mark(dir: &Path) {
    let mut files = Vec::new();
    let _ = bundle::walk(dir, &mut files);
    files.iter().for_each(|f| file::mark_of_the_web(f));
}

pub async fn extract(
    tool: &Path,
    archive: &Path,
    into: &Path,
    password: Option<&str>,
    limits: &ExtractLimits,
    live: &Arc<Live>,
) -> Result<()> {
    check(tool, archive, password, limits).await?;
    let packed = packed_size(archive);
    // The folder may hold other files already, only what is new counts.
    let before = size_of(into);
    let added = || {
        let now = size_of(into);
        Contents { files: now.files.saturating_sub(before.files), bytes: now.bytes.saturating_sub(before.bytes) }
    };
    let mut cmd = process::command(tool);
    // `-snl-` never creates links, `-aoa` replaces what an interrupted
    // attempt has left behind. The
    // password goes through standard input so it is not visible to others.
    cmd.args(["x", "-y", "-aoa", "-bsp1", "-bso0", "-bse0", "-sccUTF-8", "-spd"])
        .arg(format!("-o{}", into.display()))
        .arg("--")
        .arg(archive)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = process::spawn(&mut cmd)?;
    let mut input = child.stdin.take().expect("stdin is piped");
    let _ = input.write_all(password_line(password).as_bytes()).await;
    drop(input);
    let mut out = child.stdout.take().expect("stdout is piped");
    let mut buf = [0u8; 512];
    // Some formats do not say how big their contents are, so the folder is
    // watched as well.
    let mut looked = Instant::now();
    // Progress looks like " 42% 3 - name" and is rewritten in place.
    while let Ok(n @ 1..) = out.read(&mut buf).await {
        let text = String::from_utf8_lossy(&buf[..n]);
        let percent = text.rsplit('%').nth(1).and_then(|t| t.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse::<u8>().ok());
        if let Some(p) = percent.filter(|&p| p <= 100) {
            live.set_percent(Some(p));
        }
        if looked.elapsed() >= Duration::from_secs(3) {
            if let Err(e) = within(&added(), packed, limits) {
                let _ = child.kill().await;
                return Err(e);
            }
            looked = Instant::now();
        }
    }
    live.set_percent(None);
    match child.wait().await?.code() {
        // 1: warnings, for example locked files
        Some(0 | 1) => {
            within(&added(), packed, limits)?;
            // What came out of a download is from the internet as well.
            mark(into);
            Ok(())
        }
        Some(8) => Err(Error::Invalid("not enough memory to unpack the archive")),
        _ => Err(Error::Invalid("the archive could not be unpacked, it is damaged or needs a password")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn recognizes_volumes() {
        let v = |n: &str| volume(Path::new(n));
        assert_eq!(
            [v("a.rar"), v("a.part01.rar"), v("a.part12.rar"), v("a.r00"), v("a.r15")],
            [Some(1), Some(1), Some(12), Some(2), Some(17)]
        );
        assert_eq!([v("a.7z"), v("a.7z.001"), v("a.zip.002"), v("a.mkv"), v("a.srt")], [Some(1), Some(1), Some(2), None, None]);
        assert_eq!([v("a.r1x"), v("noext"), v("a.rs")], [None; 3]);
    }

    #[test]
    fn refuses_dangerous_listings() {
        let good = "Path = a/b.txt\nSize = 10\nSymbolic Link = \n\nPath = c..d\nSize = 5\n";
        assert_eq!(inspect(good).unwrap(), Contents { files: 2, bytes: 15 });
        for bad in ["..\\x", "a/../../x", "C:\\x", "/etc/x", "\\\\server\\x"] {
            assert!(inspect(&format!("Path = {bad}\n")).is_err(), "{bad}");
        }
        assert!(inspect("Path = l\nSymbolic Link = ../x\n").is_err());
        let limits = ExtractLimits { max_gib: 10, max_files: 3 };
        assert!(within(&Contents { files: 3, bytes: 1 << 30 }, 1 << 29, &limits).is_ok());
        assert!(within(&Contents { files: 4, bytes: 1 }, 1, &limits).is_err());
        assert!(within(&Contents { files: 1, bytes: 11 << 30 }, 1 << 30, &limits).is_err());
        assert!(within(&Contents { files: 1, bytes: 5 << 30 }, 1 << 20, &limits).is_err());
    }

    #[test]
    fn knows_split_archives() {
        let s = |n: &str| is_split(Path::new(n));
        assert!(s("a.part1.rar") && s("a.7z.001") && !s("a.zip") && !s("a.rar") && !s("party.rar"));
    }

    /// Tests that need 7-Zip must not pass silently on the build server.
    pub(crate) fn tool() -> Option<PathBuf> {
        let found = find(Path::new(""));
        assert!(found.is_some() || std::env::var_os("CI").is_none(), "the build server needs 7-Zip");
        found
    }

    /// A tar file with entries of `(name, type, link target or contents)`.
    fn tar(entries: &[(&str, u8, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for &(name, kind, value) in entries {
            let data = if kind == b'0' { value.as_bytes() } else { b"" };
            let mut head = [0u8; 512];
            let mut put = |at: usize, v: &[u8]| head[at..at + v.len()].copy_from_slice(v);
            put(0, name.as_bytes());
            put(100, b"0000644\0");
            put(124, format!("{:011o}\0", data.len()).as_bytes());
            put(136, b"00000000000\0");
            put(148, b"        ");
            put(156, &[kind]);
            if kind != b'0' {
                put(157, value.as_bytes());
            }
            put(257, b"ustar\x0000");
            let sum: u32 = head.iter().map(|&b| u32::from(b)).sum();
            head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            out.extend_from_slice(&head);
            out.extend_from_slice(data);
            out.resize(out.len().next_multiple_of(512), 0);
        }
        out.resize(out.len() + 1024, 0);
        out
    }

    /// A zip file without compression, with `(name, unix mode, contents)`.
    pub(crate) fn zip(entries: &[(&str, u32, &str)]) -> Vec<u8> {
        let crc = |d: &[u8]| {
            !d.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())))
        };
        let (mut out, mut index) = (Vec::new(), Vec::new());
        for &(name, mode, data) in entries {
            let mut common = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
            common.extend(crc(data.as_bytes()).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            index.extend(*b"PK\x01\x02");
            // Made on Unix, so the permissions below count.
            index.extend([20, 3]);
            index.extend(&common);
            index.extend([0; 6]);
            index.extend((mode << 16).to_le_bytes());
            index.extend((out.len() as u32).to_le_bytes());
            index.extend(name.as_bytes());
            out.extend(*b"PK\x03\x04");
            out.extend(&common);
            out.extend(name.as_bytes());
            out.extend(data.as_bytes());
        }
        let at = out.len() as u32;
        let count = (entries.len() as u16).to_le_bytes();
        out.extend(&index);
        out.extend(*b"PK\x05\x06\0\0\0\0");
        out.extend(count);
        out.extend(count);
        out.extend((index.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    async fn unpack(name: &str, bytes: &[u8], limits: &ExtractLimits) -> Option<(tempfile::TempDir, Result<()>)> {
        let tool = tool()?;
        let d = tempfile::tempdir().unwrap();
        let archive = d.path().join(name);
        std::fs::write(&archive, bytes).unwrap();
        let live = Arc::new(Live::new(0));
        let done = extract(&tool, &archive, &d.path().join("deep").join("out"), None, limits, &live).await;
        Some((d, done))
    }

    #[tokio::test]
    async fn refuses_hostile_archives_before_writing() {
        let many = [("a", 0o100_644, "1"), ("b", 0o100_644, "2"), ("c", 0o100_644, "3")];
        let cases = [
            ("parent.tar", tar(&[("../evil.txt", b'0', "x")])),
            ("deeper.tar", tar(&[("a/../../evil.txt", b'0', "x")])),
            ("root.tar", tar(&[("/evil.txt", b'0', "x")])),
            ("symlink.tar", tar(&[("l", b'2', "../../target"), ("l/evil.txt", b'0', "x")])),
            ("hardlink.tar", tar(&[("a", b'0', "x"), ("h", b'1', "a")])),
            ("parent.zip", zip(&[("../evil.txt", 0o100_644, "x")])),
            ("symlink.zip", zip(&[("l", 0o120_777, "../../target")])),
            ("many.zip", zip(&many)),
            ("broken.zip", zip(&many)[..40].to_vec()),
            ("garbage.7z", b"7z\xbc\xaf\x27\x1c this is not an archive".to_vec()),
        ];
        let limits = ExtractLimits { max_files: 2, ..ExtractLimits::default() };
        for (name, bytes) in cases {
            let Some((d, done)) = unpack(name, &bytes, &limits).await else { return };
            assert!(done.is_err(), "{name} was unpacked");
            assert!(!d.path().join("deep").exists(), "{name} left something behind");
            assert!(!d.path().join("evil.txt").exists(), "{name} escaped");
        }
    }

    #[tokio::test]
    async fn marks_what_it_unpacks_as_downloaded() {
        let bytes = zip(&[("tool.exe", 0o100_644, "MZ"), ("sub/read.me", 0o100_644, "x")]);
        let Some((d, done)) = unpack("ok.zip", &bytes, &ExtractLimits::default()).await else { return };
        done.unwrap();
        let out = d.path().join("deep").join("out");
        for f in ["tool.exe", "sub/read.me"] {
            assert!(out.join(f).is_file());
            if cfg!(windows) {
                let mark = std::fs::read_to_string(format!("{}:Zone.Identifier", out.join(f).display())).unwrap();
                assert!(mark.contains("ZoneId=3"), "{f}");
            }
        }
    }

    #[tokio::test]
    async fn unpacks_with_password() {
        let Some(tool) = tool() else { return };
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("in.txt"), "contents").unwrap();
        let archive = d.path().join("x.7z");
        let made = std::process::Command::new(&tool)
            .args(["a", "-pse cret", "-mhe=on"])
            .arg(&archive)
            .arg(d.path().join("in.txt"))
            .output();
        assert!(made.unwrap().status.success());
        let live = Arc::new(Live::new(0));
        let out = d.path().join("out");
        let limits = ExtractLimits::default();
        assert!(extract(&tool, &archive, &out, Some("wrong"), &limits, &live).await.is_err());
        assert!(extract(&tool, &archive, &out, None, &limits, &live).await.is_err());
        let none = ExtractLimits { max_files: 0, ..ExtractLimits::default() };
        assert!(extract(&tool, &archive, &out, Some("se cret"), &none, &live).await.is_err() && !out.exists());
        extract(&tool, &archive, &out, Some("se cret"), &limits, &live).await.unwrap();
        assert_eq!(std::fs::read_to_string(out.join("in.txt")).unwrap(), "contents");
    }
}
