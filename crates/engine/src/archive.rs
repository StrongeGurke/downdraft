//! Unpacks archives with 7-Zip.

use crate::{job::Live, process, Error, Result};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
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

pub async fn extract(tool: &Path, archive: &Path, into: &Path, password: Option<&str>, live: &Arc<Live>) -> Result<()> {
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
    let answer = format!("{}\n", password.unwrap_or("").replace(['\r', '\n'], ""));
    let _ = input.write_all(answer.as_bytes()).await;
    drop(input);
    let mut out = child.stdout.take().expect("stdout is piped");
    let mut buf = [0u8; 512];
    // Progress looks like " 42% 3 - name" and is rewritten in place.
    while let Ok(n @ 1..) = out.read(&mut buf).await {
        let text = String::from_utf8_lossy(&buf[..n]);
        let percent = text.rsplit('%').nth(1).and_then(|t| t.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse::<u8>().ok());
        if let Some(p) = percent.filter(|&p| p <= 100) {
            live.set_percent(Some(p));
        }
    }
    live.set_percent(None);
    match child.wait().await?.code() {
        // 1: warnings, for example locked files
        Some(0 | 1) => Ok(()),
        Some(8) => Err(Error::Invalid("not enough memory to unpack the archive")),
        _ => Err(Error::Invalid("the archive could not be unpacked, it is damaged or needs a password")),
    }
}

#[cfg(test)]
mod tests {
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

    #[tokio::test]
    async fn unpacks_with_password() {
        let Some(tool) = find(Path::new("")) else { return eprintln!("7-Zip is not installed, skipped") };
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
        assert!(extract(&tool, &archive, &out, Some("wrong"), &live).await.is_err());
        assert!(extract(&tool, &archive, &out, None, &live).await.is_err());
        extract(&tool, &archive, &out, Some("se cret"), &live).await.unwrap();
        assert_eq!(std::fs::read_to_string(out.join("in.txt")).unwrap(), "contents");
    }
}
