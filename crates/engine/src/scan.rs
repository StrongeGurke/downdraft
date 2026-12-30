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
    if let Some(state) = tests::stand_in(path) {
        return state;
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
    verdict(out.status.code(), &text)
}

fn verdict(code: Option<i32>, output: &str) -> ScanState {
    match code {
        Some(0) => ScanState::Clean,
        // 2 stands for a threat as well as for a failed scan. Files are
        // deleted after a threat, so only an explicit detection counts.
        Some(2) if names_a_threat(output) => ScanState::Threat,
        _ => ScanState::Unknown,
    }
}

fn names_a_threat(output: &str) -> bool {
    let counted = |line: &str| {
        let Some((_, found)) = line.rsplit_once(" found ") else { return false };
        let mut words = found.split_whitespace();
        words.next().and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n > 0)
            // The tool has both wordings.
            && words.next().is_some_and(|w| w.starts_with("threat") || w.starts_with("detection"))
    };
    output.contains("LIST OF DETECTED THREATS") || output.lines().any(counted)
}

#[cfg(all(test, windows))]
pub(crate) mod tests {
    use super::*;
    use std::{os::windows::fs::OpenOptionsExt, sync::Mutex};

    /// Files the stand-in holds open, as a scanner may do.
    pub(crate) static HELD: Mutex<Vec<std::fs::File>> = Mutex::new(Vec::new());

    /// Verdicts for tests of what follows them, chosen by the name.
    pub(crate) fn stand_in(path: &Path) -> Option<ScanState> {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let kind = name.strip_prefix("dd-test-")?;
        if path.is_dir() {
            return match kind {
                k if k.starts_with("infected") => Some(ScanState::Threat),
                k if k.starts_with("opaque") => Some(ScanState::Unknown),
                _ => None,
            };
        }
        if kind.starts_with("virus") {
            Some(ScanState::Threat)
        } else if kind.starts_with("quarantine") {
            std::fs::remove_file(path).unwrap();
            Some(ScanState::Threat)
        } else if kind.starts_with("locked") {
            HELD.lock().unwrap().push(std::fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap());
            Some(ScanState::Threat)
        } else if kind.starts_with("unscannable") {
            Some(ScanState::Unknown)
        } else if kind.starts_with("vanished") {
            std::fs::remove_file(path).unwrap();
            Some(ScanState::Unknown)
        } else {
            None
        }
    }

    #[test]
    fn only_a_named_detection_is_a_threat() {
        let found = "Scan starting...\r\nScan finished.\r\nScanning C:\\a.exe found 1 threats.\r\n";
        let listed = "<====LIST OF DETECTED THREATS====>\r\nThreat : Virus:DOS/EICAR_Test_File\r\n";
        assert_eq!(verdict(Some(2), found), ScanState::Threat);
        assert_eq!(verdict(Some(2), listed), ScanState::Threat);
        assert_eq!(verdict(Some(2), "Scanning C:\\a.exe found 1 detections."), ScanState::Threat);
        // Letters the console cannot show arrive as question marks.
        assert_eq!(verdict(Some(2), "Scanning C:\\??????.exe found 3 threats."), ScanState::Threat);
        // A name that looks like an error code does not hide a detection.
        assert_eq!(verdict(Some(2), "Scanning C:\\0x8.exe found 2 threats."), ScanState::Threat);
        for failed in [
            "CmdTool: Failed with hr = 0x80070002. Check MpCmdRun.log for more information",
            "Scan starting...\r\n",
            "Scanning C:\\a.exe found no threats.",
            "",
        ] {
            assert_eq!(verdict(Some(2), failed), ScanState::Unknown, "{failed}");
        }
        assert_eq!(verdict(Some(0), "Scanning C:\\a found no threats."), ScanState::Clean);
        assert_eq!(verdict(None, found), ScanState::Unknown);
    }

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
