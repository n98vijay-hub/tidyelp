//! Finds space that can be freed: duplicate files, old installers and very
//! large files. Removal always goes to the system Trash, so it can be undone.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FileItem {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DuplicateGroup {
    /// The copy to keep: the oldest one.
    pub keep: PathBuf,
    /// Exact copies that can go to the Trash.
    pub extra: Vec<FileItem>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Report {
    pub duplicates: Vec<DuplicateGroup>,
    pub old_installers: Vec<FileItem>,
    pub large_files: Vec<FileItem>,
    pub duplicate_bytes: u64,
    pub installer_bytes: u64,
}

const INSTALLER_EXT: &[&str] = &["exe", "msi", "dmg", "pkg", "deb", "rpm", "appimage"];
const MAX_FILES: usize = 50_000;

/// Walks `dir` (not following links), skipping hidden folders. Stops at MAX_FILES.
pub(crate) fn walk(dir: &Path, out: &mut Vec<(PathBuf, fs::Metadata)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if out.len() >= MAX_FILES {
            return;
        }
        let path = e.path();
        let hidden = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if hidden || meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk(&path, out);
        } else if meta.is_file() {
            out.push((path, meta));
        }
    }
}

fn hash(path: &Path) -> Option<[u8; 32]> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().into())
}

/// Scans the given folders. `downloads` is checked for installers older than
/// `installer_age`; files over `large_bytes` are listed as large.
pub fn analyze(folders: &[PathBuf], downloads: Option<&Path>, installer_age: Duration, large_bytes: u64) -> Report {
    let mut files = Vec::new();
    for d in folders {
        walk(d, &mut files);
    }
    let mut report = Report::default();

    // Duplicates: group by size first (cheap), then hash only same-size files.
    let mut by_size: HashMap<u64, Vec<&(PathBuf, fs::Metadata)>> = HashMap::new();
    for f in files.iter().filter(|(_, m)| m.len() > 0) {
        by_size.entry(f.1.len()).or_default().push(f);
    }
    for (size, group) in by_size.into_iter().filter(|(_, g)| g.len() > 1) {
        let mut by_hash: HashMap<[u8; 32], Vec<&(PathBuf, fs::Metadata)>> = HashMap::new();
        for f in group {
            if let Some(h) = hash(&f.0) {
                by_hash.entry(h).or_default().push(f);
            }
        }
        for (_, mut same) in by_hash.into_iter().filter(|(_, g)| g.len() > 1) {
            same.sort_by_key(|(p, m)| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), p.clone()));
            let keep = same[0].0.clone();
            let extra: Vec<FileItem> = same[1..].iter().map(|(p, _)| FileItem { path: p.clone(), size }).collect();
            report.duplicate_bytes += size * extra.len() as u64;
            report.duplicates.push(DuplicateGroup { keep, extra });
        }
    }
    report.duplicates.sort_by(|a, b| b.extra.len().cmp(&a.extra.len()).then(a.keep.cmp(&b.keep)));

    let now = SystemTime::now();
    for (path, meta) in &files {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let in_downloads = downloads.is_some_and(|d| path.parent() == Some(d));
        let old = meta.modified().ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age >= installer_age);
        if in_downloads && old && INSTALLER_EXT.contains(&ext.as_str()) {
            report.installer_bytes += meta.len();
            report.old_installers.push(FileItem { path: path.clone(), size: meta.len() });
        }
        if meta.len() >= large_bytes {
            report.large_files.push(FileItem { path: path.clone(), size: meta.len() });
        }
    }
    report.large_files.sort_by_key(|f| std::cmp::Reverse(f.size));
    report.large_files.truncate(20);
    report
}

/// Sends files to the system Trash. Only paths inside one of `allowed_roots` are accepted.
/// Returns the bytes moved. Disk space only comes back once the Trash is emptied.
pub fn move_to_trash(paths: &[PathBuf], allowed_roots: &[PathBuf]) -> Result<u64, String> {
    let mut moved = 0;
    for p in paths {
        let canon = p.canonicalize().map_err(|e| format!("{}: {e}", p.display()))?;
        let ok = allowed_roots.iter().filter_map(|r| r.canonicalize().ok()).any(|r| canon.starts_with(&r));
        if !ok {
            return Err(format!("{} is outside the folders Pip looks after", p.display()));
        }
        moved += fs::metadata(&canon).map(|m| m.len()).unwrap_or(0);
    }
    trash::delete_all(paths).map_err(|e| e.to_string())?;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, body: &[u8]) -> PathBuf {
        let p = dir.join(name);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn finds_exact_duplicates_only() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "a.jpg", b"same picture");
        write(d.path(), "sub/a copy.jpg", b"same picture");
        write(d.path(), "b.jpg", b"same pictur!"); // same size, different bytes
        write(d.path(), ".hidden/a.jpg", b"same picture");
        let r = analyze(&[d.path().to_path_buf()], None, Duration::ZERO, u64::MAX);
        assert_eq!(r.duplicates.len(), 1);
        assert_eq!(r.duplicates[0].extra.len(), 1);
        assert_eq!(r.duplicate_bytes, 12);
    }

    #[test]
    fn finds_installers_in_downloads_and_large_files() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "setup.exe", b"installer");
        write(d.path(), "notes.txt", b"hello");
        write(d.path(), "sub/other.msi", b"nested installer");
        let r = analyze(&[d.path().to_path_buf()], Some(d.path()), Duration::ZERO, 10);
        assert_eq!(r.old_installers.len(), 1);
        assert!(r.old_installers[0].path.ends_with("setup.exe"));
        assert_eq!(r.large_files.len(), 1);
        assert!(r.large_files[0].path.ends_with("other.msi"));
    }

    #[test]
    fn recent_installers_are_kept() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "setup.exe", b"installer");
        let r = analyze(&[d.path().to_path_buf()], Some(d.path()), Duration::from_secs(3600), u64::MAX);
        assert!(r.old_installers.is_empty());
    }

    #[test]
    fn trash_refuses_paths_outside_roots() {
        let inside = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let p = write(outside.path(), "x.txt", b"x");
        let err = move_to_trash(std::slice::from_ref(&p), &[inside.path().to_path_buf()]).unwrap_err();
        assert!(err.contains("outside"));
        assert!(p.exists());
    }
}
