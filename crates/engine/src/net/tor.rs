//! Runs the official Tor client on demand and stops it when nobody needs it.

use crate::{process, Error, Result};
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{
        atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Child,
    sync::Mutex,
};

const START_TIMEOUT: Duration = Duration::from_secs(90);
const IDLE: Duration = Duration::from_secs(180);

struct Running {
    child: Child,
    port: u16,
    _data: tempdir::Dir,
}

pub struct Tor {
    /// Folder with `tor.exe`.
    dir: PathBuf,
    running: Mutex<Option<Running>>,
    /// Startup progress in percent.
    progress: AtomicU8,
    users: AtomicUsize,
    last_use: std::sync::Mutex<Instant>,
}

/// Keeps Tor running for as long as it is held.
pub struct Lease(Arc<Tor>);

impl Drop for Lease {
    fn drop(&mut self) {
        *self.0.last_use.lock().unwrap() = Instant::now();
        self.0.users.fetch_sub(1, Relaxed);
    }
}

impl Tor {
    pub fn new(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            dir,
            running: Mutex::new(None),
            progress: AtomicU8::new(0),
            users: AtomicUsize::new(0),
            last_use: std::sync::Mutex::new(Instant::now()),
        })
    }

    fn exe(&self) -> PathBuf {
        self.dir.join("tor").join("tor.exe")
    }

    pub fn installed(&self) -> bool {
        self.exe().is_file()
    }

    pub fn progress(&self) -> u8 {
        self.progress.load(Relaxed)
    }

    pub fn lease(self: &Arc<Self>) -> Lease {
        self.users.fetch_add(1, Relaxed);
        Lease(self.clone())
    }

    /// SOCKS port of the running client; starts it first if necessary.
    pub async fn port(&self) -> Result<u16> {
        *self.last_use.lock().unwrap() = Instant::now();
        let mut slot = self.running.lock().await;
        if let Some(r) = slot.as_mut() {
            if r.child.try_wait()?.is_none() {
                return Ok(r.port);
            }
            *slot = None;
        }
        if !self.installed() {
            return Err(Error::Missing("tor"));
        }
        let started = tokio::time::timeout(START_TIMEOUT, self.launch()).await;
        self.progress.store(0, Relaxed);
        let running = started.map_err(|_| Error::Network("Tor could not connect in time".into()))??;
        let port = running.port;
        *slot = Some(running);
        Ok(port)
    }

    async fn launch(&self) -> Result<Running> {
        // A fresh folder every time: nothing about past use stays on disk.
        let data = tempdir::Dir::new("downdraft-tor")?;
        let mut cmd = process::command(self.exe());
        cmd.args(["--ignore-missing-torrc", "-f"])
            .arg(data.path().join("torrc"))
            .arg("--DataDirectory")
            .arg(data.path().join("data"))
            .args(["--SocksPort", "127.0.0.1:auto IsolateSOCKSAuth", "--ControlPort", "0", "--ClientOnly", "1"])
            .args(["--AvoidDiskWrites", "1", "--SafeLogging", "1", "--Log", "notice stdout"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = process::spawn(&mut cmd)?;
        let mut lines = BufReader::new(child.stdout.take().expect("stdout is piped")).lines();
        let (mut port, mut last) = (None, String::new());
        while let Some(line) = lines.next_line().await? {
            // "Opened Socks listener connection (ready) on 127.0.0.1:50321"
            if line.contains("Opened Socks listener") {
                port = line.rsplit(':').next().and_then(|p| p.trim().parse().ok()).or(port);
            }
            if let Some(p) = line.split("Bootstrapped ").nth(1).and_then(|r| r.split('%').next()?.parse::<u8>().ok()) {
                self.progress.store(p, Relaxed);
                if let (100, Some(port)) = (p, port) {
                    // Keep reading, otherwise Tor blocks on a full pipe.
                    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
                    return Ok(Running { child, port, _data: data });
                }
            }
            last = line;
        }
        Err(Error::Network(format!("Tor has stopped: {}", last.chars().take(200).collect::<String>())))
    }

    /// Ends the client if it has not been used for a while.
    pub async fn stop_if_idle(&self) {
        if self.users.load(Relaxed) > 0 || self.last_use.lock().unwrap().elapsed() < IDLE {
            return;
        }
        if let Ok(mut slot) = self.running.try_lock() {
            stop(slot.take()).await;
        }
    }

    pub async fn stop(&self) {
        stop(self.running.lock().await.take()).await;
    }
}

async fn stop(running: Option<Running>) {
    if let Some(mut r) = running {
        let _ = r.child.kill().await;
        // `r._data` removes the folder once the files are closed.
    }
}

/// A folder in the temp directory that is deleted when dropped.
mod tempdir {
    use std::path::{Path, PathBuf};

    pub struct Dir(PathBuf);

    impl Dir {
        pub fn new(prefix: &str) -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!("{prefix}-{}", crate::random_hex(8)));
            std::fs::create_dir(&path)?;
            Ok(Self(path))
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
