//! Downloads that consist of several files: torrents and Usenet posts. They
//! are collected in a `.ddpart` folder and moved into place at the end.

use crate::{file, model::FileEntry, Error, Result};
use std::path::{Component, Path, PathBuf};

/// Turns untrusted path components into a safe relative path.
pub fn safe_path<S: AsRef<str>>(components: impl IntoIterator<Item = S>) -> String {
    let parts: Vec<String> = components.into_iter().map(|c| file::sanitize(c.as_ref())).collect();
    parts.join("/")
}

/// Makes paths unique on a file system that ignores case.
pub fn unique_paths(files: &mut [FileEntry]) {
    let mut seen = std::collections::HashSet::new();
    for f in files {
        let original = f.path.clone();
        let mut n = 1;
        while !seen.insert(f.path.to_lowercase()) {
            f.path = match original.rfind('.').filter(|&i| !original[i..].contains('/') && i > 0) {
                Some(i) => format!("{} ({n}){}", &original[..i], &original[i..]),
                None => format!("{original} ({n})"),
            };
            n += 1;
        }
    }
}

/// Resolves an entry inside `root`. A second line of defence: nothing may
/// ever leave the folder, whatever produced the path.
pub fn inside(root: &Path, relative: &str) -> Result<PathBuf> {
    let rel = Path::new(relative);
    let plain = |c: Component| matches!(c, Component::Normal(n) if !n.to_string_lossy().contains(':'));
    if rel.as_os_str().is_empty() || !rel.components().all(plain) {
        return Err(Error::Invalid("the download contains an unsafe path"));
    }
    Ok(root.join(rel))
}

/// Moves a finished folder to its final place. A single file is taken out of
/// the folder.
pub fn finalize(part: &Path) -> Result<PathBuf> {
    let dir = part.parent().unwrap_or(Path::new("")).to_owned();
    let mut files = Vec::new();
    walk(part, &mut files)?;
    let (from, name) = match files.as_slice() {
        [] => return Err(Error::Invalid("the download contains no files")),
        [one] => (one.clone(), one.file_name().unwrap_or_default().to_string_lossy().into_owned()),
        _ => (part.to_owned(), part.file_stem().unwrap_or_default().to_string_lossy().into_owned()),
    };
    // The own folder blocks the plain name, which is fine for `unique_name`.
    let target = dir.join(if dir.join(&name).exists() { file::unique_name(&dir, &name, |_| false) } else { name });
    std::fs::rename(&from, &target)?;
    if from != part {
        std::fs::remove_dir_all(part)?;
    }
    let mut done = Vec::new();
    walk(&target, &mut done)?;
    done.iter().for_each(|f| file::mark_of_the_web(f));
    Ok(target)
}

/// All files below `path`, or `path` itself. Links are not followed.
pub fn walk(path: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_file() {
        out.push(path.to_owned());
    } else if meta.is_dir() {
        for e in std::fs::read_dir(path)? {
            walk(&e?.path(), out)?;
        }
    }
    Ok(())
}

pub fn size(path: &Path) -> u64 {
    let mut files = Vec::new();
    let _ = walk(path, &mut files);
    files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_escape() {
        assert_eq!(safe_path(["..", "C:", "a\\b", "x:stream"]), "download/C_/a_b/x_stream");
        let root = Path::new("root");
        for bad in ["", "../x", "/x", "C:/x", "a/../../x", "a:b"] {
            assert!(inside(root, bad).is_err(), "{bad}");
        }
        assert!(inside(root, "a/b.txt").is_ok());
        let entry = |p: &str| FileEntry { path: p.into(), ..Default::default() };
        let mut files = [entry("a/X.txt"), entry("a/x.txt"), entry("a/x.TXT"), entry("b")];
        unique_paths(&mut files);
        assert_eq!(files.map(|f| f.path), ["a/X.txt", "a/x (1).txt", "a/x (2).TXT", "b"]);
    }

    #[test]
    fn single_files_leave_their_folder() {
        let d = tempfile::tempdir().unwrap();
        let one = d.path().join("one.ddpart");
        std::fs::create_dir_all(one.join("sub")).unwrap();
        std::fs::write(one.join("sub/film.mkv"), "x").unwrap();
        assert_eq!(finalize(&one).unwrap(), d.path().join("film.mkv"));
        assert!(!one.exists());

        let many = d.path().join("many.ddpart");
        std::fs::create_dir_all(&many).unwrap();
        std::fs::write(many.join("a"), "x").unwrap();
        std::fs::write(many.join("b"), "x").unwrap();
        std::fs::create_dir(d.path().join("many")).unwrap();
        assert_eq!(finalize(&many).unwrap(), d.path().join("many (1)"));
        assert_eq!(size(&d.path().join("many (1)")), 2);
    }
}
