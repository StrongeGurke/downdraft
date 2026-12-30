//! Virus scans with Microsoft Defender, which is part of Windows.

use crate::{model::ScanState, process};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

pub fn scanner() -> Option<PathBuf> {
    // Platform updates live below ProgramData and are newer.
    let platform = std::env::var_os("ProgramData").map(|d| Path::new(&d).join("Microsoft/Windows Defender/Platform"));
    let mut versions: Vec<PathBuf> = platform
        .and_then(|p| std::fs::read_dir(p).ok())
        .map(|d| d.flatten().map(|e| e.path().join("MpCmdRun.exe")).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    versions.sort();
    let builtin = std::env::var_os("ProgramFiles").map(|d| Path::new(&d).join("Windows Defender").join("MpCmdRun.exe"));
    versions.pop().or(builtin).filter(|p| p.is_file())
}

pub async fn scan(path: &Path) -> ScanState {
    // Tests of what happens after a detection cannot use a real sample.
    #[cfg(test)]
    if path.is_dir() && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("dd-test-infected")) {
        return ScanState::Threat;
    }
    let Some(tool) = scanner() else { return ScanState::Unknown };
    let state = run(&tool, path, true).await;
    if state == ScanState::Threat {
        // The second run lets Defender move it to its quarantine, where the
        // user can still get at it if this was a mistake.
        run(&tool, path, false).await;
    }
    state
}

async fn run(tool: &Path, path: &Path, look_only: bool) -> ScanState {
    let mut cmd = process::command(tool);
    cmd.args(["-Scan", "-ScanType", "3", "-File"]).arg(path).stdout(Stdio::piped()).stderr(Stdio::null());
    if look_only {
        // Otherwise a threat that was removed successfully counts as clean.
        cmd.arg("-DisableRemediation");
    }
    let Ok(child) = process::spawn(&mut cmd) else { return ScanState::Unknown };
    let limit = Duration::from_secs(30 * 60);
    let Ok(Ok(out)) = tokio::time::timeout(limit, child.wait_with_output()).await else { return ScanState::Unknown };
    let text = String::from_utf8_lossy(&out.stdout);
    match out.status.code() {
        Some(0) => ScanState::Clean,
        // 2 stands for a threat as well as for a failed scan. Only errors
        // print a code such as "0x80508023".
        Some(2) if !text.contains("0x8") => ScanState::Threat,
        _ => ScanState::Unknown,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn clean_files_pass() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("harmless.txt");
        std::fs::write(&f, "nothing to see here").unwrap();
        // Another virus scanner may have turned Defender off.
        assert_ne!(scan(&f).await, ScanState::Threat);
        assert_eq!(run(Path::new("missing.exe"), &f, true).await, ScanState::Unknown);
    }
}
