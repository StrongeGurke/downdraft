//! What happens after all articles are there: repair and unpacking.

use crate::{
    archive, bundle,
    job::{Ctx, Live},
    model::Stage,
    Error, Result,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

pub enum Repair {
    /// Everything is intact, possibly after a repair.
    Done,
    /// This many more blocks are necessary.
    Needs(u32),
    /// There is no usable repair data at all.
    Impossible,
}

pub async fn repair(root: &Path, live: Arc<Live>) -> Result<Repair> {
    live.set_stage(Stage::Verifying);
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || repair_now(&root, &live)).await.map_err(std::io::Error::other)?
}

fn repair_now(root: &Path, live: &Live) -> Result<Repair> {
    let mut par2 = files_in(root)?;
    par2.retain(|p| extension(p) == "par2");
    // Volumes contain the file list as well, so any of them will do.
    par2.sort_by_key(|p| p.metadata().map_or(u64::MAX, |m| m.len()));
    let Some(set) = par2.iter().find_map(|p| rust_par2::parse(p).ok().filter(|s| !s.files.is_empty())) else {
        return Ok(Repair::Impossible);
    };
    // The library joins these names without checking them.
    if set.files.values().any(|f| bundle::inside(root, &f.filename).is_err()) {
        return Err(Error::Invalid("the repair data contains an unsafe path"));
    }
    restore_names(root, &set)?;
    let checked = rust_par2::verify(&set, root);
    if checked.all_correct() {
        return Ok(Repair::Done);
    }
    live.set_stage(Stage::Repairing);
    match rust_par2::repair_from_verify(&set, root, &checked) {
        Ok(_) => Ok(Repair::Done),
        Err(rust_par2::RepairError::InsufficientRecovery { needed, available }) => {
            Ok(Repair::Needs(needed.saturating_sub(available)))
        }
        Err(rust_par2::RepairError::Io(e)) => Err(e.into()),
        Err(_) => Err(Error::Incomplete),
    }
}

/// Posts often have meaningless names. The repair data knows the real ones
/// and identifies files by a hash of their beginning.
fn restore_names(root: &Path, set: &rust_par2::Par2FileSet) -> Result<()> {
    let absent: HashMap<[u8; 16], &str> =
        set.files.values().filter(|f| !root.join(&f.filename).exists()).map(|f| (f.hash_16k, f.filename.as_str())).collect();
    if absent.is_empty() {
        return Ok(());
    }
    for path in files_in(root)? {
        let known = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| set.files.values().any(|f| f.filename == n));
        if known || extension(&path) == "par2" {
            continue;
        }
        if let Some(name) = rust_par2::compute_hash_16k(&path).ok().and_then(|h| absent.get(&h)) {
            let target = root.join(name);
            if !target.exists() {
                std::fs::rename(&path, target)?;
            }
        }
    }
    Ok(())
}

/// Unpacks every archive and removes it afterwards if that is wanted.
pub async fn extract(ctx: &Ctx, root: &Path, password: Option<&str>) -> Result<()> {
    let all = files_in(root)?;
    let first: Vec<PathBuf> = all.iter().filter(|p| archive::is_first_volume(p)).cloned().collect();
    if first.is_empty() {
        return Ok(());
    }
    let Some(tool) = archive::find(&ctx.components) else { return Err(Error::Missing("7zip")) };
    for path in &first {
        archive::extract(&tool, path, root, password, &ctx.settings.extract_limits, &ctx.live).await?;
    }
    if ctx.settings.usenet.cleanup {
        for path in all.iter().filter(|p| archive::is_volume(p)) {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

/// Repair data is of no use next to intact files, unless there is nothing else.
pub fn remove_repair_data(root: &Path) -> Result<()> {
    let (par2, other): (Vec<_>, Vec<_>) = files_in(root)?.into_iter().partition(|p| extension(p) == "par2");
    for path in par2.iter().filter(|_| !other.is_empty()) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

fn files_in(root: &Path) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(root)?.collect::<std::io::Result<Vec<_>>>()?;
    Ok(entries.into_iter().map(|e| e.path()).filter(|p| p.is_file()).collect())
}

fn extension(p: &Path) -> String {
    p.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}
