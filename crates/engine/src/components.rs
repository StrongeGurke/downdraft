//! Optional helper programs. They are only fetched when the user asks for
//! them, come from their official source and have to match a pinned hash.

use crate::{bundle, process, Error, Result};
use serde::Serialize;
use sha2::{Digest, Sha256, Sha512};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Package {
    /// Unpacked by the `tar` that comes with Windows.
    Archive,
    Msi,
    Program,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub publisher: &'static str,
    pub license: &'static str,
    pub url: &'static str,
    /// Download size in bytes.
    pub size: u64,
    #[serde(skip)]
    mirror: Option<&'static str>,
    /// SHA-256 or SHA-512, whichever the publisher provides.
    #[serde(skip)]
    hash: &'static str,
    #[serde(skip)]
    package: Package,
    /// The program inside the component's folder.
    #[serde(skip)]
    program: &'static str,
}

pub const COMPONENTS: [Component; 4] = [
    Component {
        id: "tor",
        name: "Tor Expert Bundle",
        version: "16.0.4",
        publisher: "The Tor Project",
        license: "BSD-3-Clause",
        url: "https://dist.torproject.org/torbrowser/16.0.4/tor-expert-bundle-windows-x86_64-16.0.4.tar.gz",
        mirror: Some("https://archive.torproject.org/tor-package-archive/torbrowser/16.0.4/tor-expert-bundle-windows-x86_64-16.0.4.tar.gz"),
        size: 23_887_396,
        hash: "a604c095282582fb7a466a47c945715f0ea148cbe8bbfe71a070970c702dbbd9",
        package: Package::Archive,
        program: "tor/tor.exe",
    },
    Component {
        id: "7zip",
        name: "7-Zip",
        version: "26.06",
        publisher: "Igor Pavlov",
        license: "LGPL-2.1-or-later, unRAR restriction",
        url: "https://github.com/ip7z/7zip/releases/download/26.06/7z2606-x64.msi",
        mirror: None,
        size: 2_003_456,
        hash: "6dc822569e777d9a3ecd5ffcbc22b55600af87e6c5d9810a64e8566cf5a4af9f",
        package: Package::Msi,
        program: "7z.exe",
    },
    Component {
        id: "rclone",
        name: "rclone",
        version: "1.76.1",
        publisher: "Nick Craig-Wood and contributors",
        license: "MIT",
        url: "https://downloads.rclone.org/v1.76.1/rclone-v1.76.1-windows-amd64.zip",
        mirror: Some("https://github.com/rclone/rclone/releases/download/v1.76.1/rclone-v1.76.1-windows-amd64.zip"),
        size: 31_728_496,
        hash: "dd427474e0cdb8bf1461c742340c893f153ec7bede92e5c1c80659248ec1dfa8",
        package: Package::Archive,
        program: "rclone.exe",
    },
    Component {
        id: "proton",
        name: "Proton Drive CLI",
        version: "0.9.0",
        publisher: "Proton AG",
        license: "MIT",
        url: "https://proton.me/download/drive/cli/0.9.0/windows-x64/proton-drive.exe",
        mirror: None,
        size: 101_469_184,
        hash: "c68f2725b21bd8eddf83b816a059beeab4f1d2f0bb459e6bb53d1b1b972ea971e9d9f191d9cb2aa41f6560c04936aa60f28bb6382191cb0e4e51dd41d36c8bed",
        package: Package::Program,
        program: "proton-drive.exe",
    },
];

/// Nothing legitimate comes close to this.
const MAX_SIZE: u64 = 400 << 20;

pub fn find(id: &str) -> Result<&'static Component> {
    COMPONENTS.iter().find(|c| c.id == id).ok_or(Error::Invalid("unknown component"))
}

impl Component {
    pub fn path(&self, root: &Path) -> PathBuf {
        root.join(self.id).join(self.program)
    }

    /// A version file is written last, so it also marks a complete install.
    pub fn installed(&self, root: &Path) -> bool {
        self.path(root).is_file() && std::fs::read_to_string(root.join(self.id).join(".version")).is_ok_and(|v| v == self.version)
    }

    pub async fn install(&self, client: &reqwest::Client, root: &Path, progress: impl Fn(u64)) -> Result<()> {
        std::fs::create_dir_all(root)?;
        let ext = if self.package == Package::Msi { "msi" } else { "bin" };
        let file = root.join(format!("{}-download.{ext}", self.id));
        let unpacked = root.join(format!("{}-new", self.id));
        let clean = || {
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_dir_all(&unpacked);
        };
        clean();
        let mut result = self.fetch(client, self.url, &file, &progress).await;
        if let (Err(_), Some(mirror)) = (&result, self.mirror) {
            result = self.fetch(client, mirror, &file, &progress).await;
        }
        if result.is_ok() {
            result = self.unpack(root, &file, &unpacked).await;
        }
        clean();
        result
    }

    async fn fetch(&self, client: &reqwest::Client, url: &str, to: &Path, progress: &impl Fn(u64)) -> Result<()> {
        let mut resp = client.get(url).send().await?;
        if !resp.status().is_success() {
            return Err(Error::Status(resp.status().as_u16()));
        }
        let mut file = std::fs::File::create(to)?;
        let (mut short, mut long, mut size) = (Sha256::new(), Sha512::new(), 0);
        while let Some(chunk) = resp.chunk().await? {
            size += chunk.len() as u64;
            if size > MAX_SIZE {
                return Err(Error::Checksum);
            }
            short.update(&chunk);
            long.update(&chunk);
            file.write_all(&chunk)?;
            progress(size);
        }
        file.sync_all()?;
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let actual = if self.hash.len() == 64 { hex(&short.finalize()) } else { hex(&long.finalize()) };
        if actual == self.hash {
            Ok(())
        } else {
            Err(Error::Checksum)
        }
    }

    async fn unpack(&self, root: &Path, file: &Path, into: &Path) -> Result<()> {
        std::fs::create_dir_all(into)?;
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32");
        let mut cmd = match self.package {
            Package::Program => {
                std::fs::rename(file, into.join(self.program))?;
                return self.activate(root, into);
            }
            Package::Archive => {
                let mut c = process::command(system.join("tar.exe"));
                c.arg("-xf").arg(file).arg("-C").arg(into);
                c
            }
            Package::Msi => {
                // An administrative install only unpacks the files.
                let mut c = process::command(system.join("msiexec.exe"));
                c.arg("/a").arg(file).arg("/qn");
                #[cfg(windows)]
                c.raw_arg(format!("TARGETDIR=\"{}\"", into.display()));
                c
            }
        };
        if !process::spawn(&mut cmd)?.wait().await?.success() {
            return Err(Error::Invalid("the component could not be unpacked"));
        }
        self.activate(root, into)
    }

    /// Finds the program in the unpacked files and moves its folder into place.
    fn activate(&self, root: &Path, unpacked: &Path) -> Result<()> {
        let mut files = Vec::new();
        bundle::walk(unpacked, &mut files)?;
        let program = files.iter().find(|f| f.ends_with(self.program)).ok_or(Error::Invalid("the component is incomplete"))?;
        let depth = Path::new(self.program).components().count();
        let folder = program.ancestors().nth(depth).ok_or(Error::Invalid("the component is incomplete"))?;
        let target = root.join(self.id);
        if target.exists() {
            std::fs::remove_dir_all(&target)?;
        }
        std::fs::rename(folder, &target)?;
        Ok(std::fs::write(target.join(".version"), self.version)?)
    }

    pub fn remove(&self, root: &Path) -> Result<()> {
        let dir = root.join(self.id);
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_data_is_plausible() {
        for c in COMPONENTS {
            assert!(c.url.starts_with("https://") && c.mirror.is_none_or(|m| m.starts_with("https://")));
            assert!([64, 128].contains(&c.hash.len()) && c.hash.bytes().all(|b| b.is_ascii_hexdigit()), "{}", c.id);
        }
    }

    #[test]
    fn activates_the_folder_of_the_program() {
        let d = tempfile::tempdir().unwrap();
        let new = d.path().join("rclone-new");
        std::fs::create_dir_all(new.join("rclone-v1")).unwrap();
        std::fs::write(new.join("rclone-v1/rclone.exe"), "x").unwrap();
        let c = find("rclone").unwrap();
        assert!(!c.installed(d.path()));
        c.activate(d.path(), &new).unwrap();
        assert!(c.installed(d.path()) && c.path(d.path()).is_file());
        c.remove(d.path()).unwrap();
        assert!(!c.installed(d.path()));
    }

    /// Downloads the real packages, so it only runs on the build server.
    #[tokio::test]
    #[ignore = "downloads about 100 MB"]
    async fn installs_everything() {
        let d = tempfile::tempdir().unwrap();
        let client = reqwest::Client::new();
        for c in COMPONENTS {
            c.install(&client, d.path(), |_| {}).await.unwrap_or_else(|e| panic!("{}: {e}", c.id));
            assert!(c.installed(d.path()), "{}", c.id);
        }
    }
}
