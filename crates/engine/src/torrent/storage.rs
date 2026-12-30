//! Writes torrent data under names chosen by us. Pieces do not end where files
//! end, so some data of skipped files is necessary. It goes to a folder that
//! is deleted in the end.

use crate::{bundle, file, model::FileEntry};
use anyhow::Context;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

/// Name of that folder.
pub const SCRAPS: &str = ".ddscraps";

#[derive(Clone)]
struct Factory {
    root: PathBuf,
    names: Arc<[String]>,
    read_only: bool,
}

pub fn factory(root: PathBuf, files: &[FileEntry]) -> BoxStorageFactory {
    let name = |(i, f): (usize, &FileEntry)| if f.selected { f.path.clone() } else { format!("{SCRAPS}/{i}") };
    Factory { root, names: files.iter().enumerate().map(name).collect(), read_only: false }.boxed()
}

/// For finished files, which must never be changed again.
pub fn read_only(root: PathBuf, names: Vec<String>) -> BoxStorageFactory {
    Factory { root, names: names.into(), read_only: true }.boxed()
}

impl StorageFactory for Factory {
    type Storage = Storage;

    fn create(&self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<Storage> {
        let paths = self.names.iter().map(|n| bundle::inside(&self.root, n)).collect::<Result<Vec<_>, _>>()?;
        Ok(Storage { files: paths.iter().map(|_| RwLock::new(None)).collect(), paths: paths.into(), read_only: self.read_only })
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

struct Storage {
    paths: Arc<[PathBuf]>,
    files: Vec<RwLock<Option<Arc<File>>>>,
    read_only: bool,
}

impl Storage {
    fn open(&self, id: usize, create: bool) -> anyhow::Result<Arc<File>> {
        let slot = self.files.get(id).context("no such file")?;
        if let Some(f) = &*slot.read().unwrap() {
            return Ok(f.clone());
        }
        let mut slot = slot.write().unwrap();
        if slot.is_none() {
            let path = &self.paths[id];
            if create {
                std::fs::create_dir_all(path.parent().context("no parent folder")?)?;
            }
            let f = File::options().read(true).write(!self.read_only).create(create).truncate(false).open(path)?;
            if create {
                file::mark_sparse(&f);
            }
            *slot = Some(Arc::new(f));
        }
        slot.clone().context("file was closed")
    }
}

impl TorrentStorage for Storage {
    fn init(&mut self, _: &ManagedTorrentShared, meta: &TorrentMetadata) -> anyhow::Result<()> {
        anyhow::ensure!(meta.file_infos.len() == self.paths.len(), "file list does not match");
        Ok(())
    }

    fn pread_exact(&self, id: usize, mut offset: u64, mut buf: &mut [u8]) -> anyhow::Result<()> {
        let f = self.open(id, false)?;
        while !buf.is_empty() {
            #[cfg(windows)]
            let n = std::os::windows::fs::FileExt::seek_read(&*f, buf, offset)?;
            #[cfg(not(windows))]
            let n = std::os::unix::fs::FileExt::read_at(&*f, buf, offset)?;
            anyhow::ensure!(n > 0, "unexpected end of file");
            buf = &mut buf[n..];
            offset += n as u64;
        }
        Ok(())
    }

    fn pwrite_all(&self, id: usize, offset: u64, buf: &[u8]) -> anyhow::Result<()> {
        anyhow::ensure!(!self.read_only, "finished files are not changed");
        Ok(file::write_all_at(&*self.open(id, true)?, buf, offset)?)
    }

    fn remove_file(&self, id: usize, _: &Path) -> anyhow::Result<()> {
        anyhow::ensure!(!self.read_only, "finished files are not changed");
        Ok(std::fs::remove_file(self.paths.get(id).context("no such file")?)?)
    }

    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    fn ensure_file_length(&self, id: usize, length: u64) -> anyhow::Result<()> {
        if self.read_only {
            return Ok(());
        }
        // Empty files have no pieces and would never be created otherwise. The
        // others grow as they are written.
        if length > 0 && !self.paths.get(id).context("no such file")?.exists() {
            return Ok(());
        }
        let f = self.open(id, true)?;
        if f.metadata()?.len() != length {
            f.set_len(length)?;
        }
        Ok(())
    }

    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        let files = self.files.iter().map(|f| RwLock::new(f.write().unwrap().take())).collect();
        Ok(Box::new(Storage { paths: self.paths.clone(), files, read_only: self.read_only }))
    }
}
