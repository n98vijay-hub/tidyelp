//! Finds space that can be freed: duplicate files, old installers and very
//! large files. This module only looks; removal goes through `actions`, which
//! re-checks each file and sends it to the system Trash.

use crate::cloud;
use crate::safefs::{self, Fingerprint};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FileItem {
    pub path: PathBuf,
    pub size: u64,
    #[serde(skip)]
    pub fp: Fingerprint,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DuplicateGroup {
    #[serde(skip)]
    pub sha256: String,
    pub size: u64,
    /// Every copy. The first is the suggested one to keep: a copy outside
    /// Downloads if there is one, otherwise the oldest.
    pub copies: Vec<FileItem>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Report {
    pub duplicates: Vec<DuplicateGroup>,
    pub old_installers: Vec<FileItem>,
    pub large_files: Vec<FileItem>,
    pub duplicate_bytes: u64,
    pub installer_bytes: u64,
    /// Cloud files that aren't downloaded. Skipped, so scanning doesn't download them.
    pub skipped_online_only: usize,
}

const INSTALLER_EXT: &[&str] = &["exe", "msi", "dmg", "pkg", "deb", "rpm", "appimage"];
const MAX_FILES: usize = 50_000;

/// Folders that hold app or developer internals, never the user's own
/// documents. Removing a "duplicate" from one of these can break a program or
/// a code project, so Tidyelp doesn't look inside them at all.
const INTERNAL_DIRS: &[&str] = &[
    "node_modules", "bower_components", "vendor", "venv", "env", "__pycache__", "site-packages",
    "target", "build", "dist", "out", "Pods", "DerivedData", "Library", "AppData",
    "Program Files", "Program Files (x86)", "Applications",
];

/// Folder types that are really one item on a Mac (apps, libraries, projects).
const PACKAGE_SUFFIXES: &[&str] = &[
    ".app", ".bundle", ".framework", ".plugin", ".kext", ".photoslibrary", ".musiclibrary",
    ".tvlibrary", ".imovielibrary", ".fcpbundle", ".lrlibrary", ".xcodeproj", ".xcworkspace",
    ".pkg", ".mpkg", ".logicx", ".band", ".sparsebundle",
];

/// Files that mark the top of a code project. A project's files depend on each
/// other (even when two copies look identical), so the whole folder is skipped.
const PROJECT_MARKERS: &[&str] = &[
    ".git", "package.json", "Cargo.toml", "go.mod", "pyproject.toml", "setup.py", "requirements.txt",
    "pom.xml", "build.gradle", "build.gradle.kts", "composer.json", "Gemfile", "Package.swift",
    "CMakeLists.txt", "Makefile", "supabase", ".hg", ".svn",
];

/// True for folders Tidyelp must not search for things to clean up.
pub fn is_internal_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return true };
    if INTERNAL_DIRS.iter().any(|d| d.eq_ignore_ascii_case(name)) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    if PACKAGE_SUFFIXES.iter().any(|s| lower.ends_with(s)) {
        return true;
    }
    PROJECT_MARKERS.iter().any(|m| fs::symlink_metadata(path.join(m)).is_ok())
}

/// Walks `dir` (not following links), skipping hidden folders, app and
/// developer internals (see `is_internal_dir`), and cloud files that aren't
/// on this computer. Stops at MAX_FILES. Returns how many online-only files
/// were skipped.
pub(crate) fn walk(dir: &Path, out: &mut Vec<(PathBuf, fs::Metadata)>) -> usize {
    let mut skipped = 0;
    if PROJECT_MARKERS.iter().any(|m| fs::symlink_metadata(dir.join(m)).is_ok()) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    for e in entries.flatten() {
        if out.len() >= MAX_FILES {
            return skipped;
        }
        let path = e.path();
        let hidden = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if hidden || meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if !is_internal_dir(&path) {
                skipped += walk(&path, out);
            }
        } else if meta.is_file() {
            if cloud::online_only(&meta) {
                skipped += 1;
            } else {
                out.push((path, meta));
            }
        }
    }
    skipped
}

fn item(path: &Path, meta: &fs::Metadata) -> FileItem {
    FileItem { path: path.to_path_buf(), size: meta.len(), fp: safefs::fingerprint(meta) }
}

/// Scans the given folders. `downloads` is checked for installers older than
/// `installer_age`; files over `large_bytes` are listed as large.
pub fn analyze(folders: &[PathBuf], downloads: Option<&Path>, installer_age: Duration, large_bytes: u64) -> Report {
    let mut files = Vec::new();
    let mut report = Report::default();
    for d in folders {
        report.skipped_online_only += walk(d, &mut files);
    }

    // Duplicates: group by size first (cheap), then hash only same-size files.
    let mut by_size: HashMap<u64, Vec<&(PathBuf, fs::Metadata)>> = HashMap::new();
    for f in files.iter().filter(|(_, m)| m.len() > 0) {
        by_size.entry(f.1.len()).or_default().push(f);
    }
    for (size, group) in by_size.into_iter().filter(|(_, g)| g.len() > 1) {
        let mut by_hash: HashMap<String, Vec<&(PathBuf, fs::Metadata)>> = HashMap::new();
        for f in group {
            if let Ok(h) = safefs::sha256(&f.0) {
                by_hash.entry(h).or_default().push(f);
            }
        }
        for (sha256, mut same) in by_hash.into_iter().filter(|(_, g)| g.len() > 1) {
            let in_downloads = |p: &Path| downloads.is_some_and(|d| p.starts_with(d));
            same.sort_by_key(|(p, m)| (in_downloads(p), m.modified().unwrap_or(SystemTime::UNIX_EPOCH), p.clone()));
            let copies: Vec<FileItem> = same.iter().map(|(p, m)| item(p, m)).collect();
            report.duplicate_bytes += size * (copies.len() as u64 - 1);
            report.duplicates.push(DuplicateGroup { sha256, size, copies });
        }
    }
    report.duplicates.sort_by(|a, b| (b.size * b.copies.len() as u64).cmp(&(a.size * a.copies.len() as u64)).then(a.copies[0].path.cmp(&b.copies[0].path)));

    let now = SystemTime::now();
    for (path, meta) in &files {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let in_downloads = downloads.is_some_and(|d| path.parent() == Some(d));
        let old = meta.modified().ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age >= installer_age);
        if in_downloads && old && INSTALLER_EXT.contains(&ext.as_str()) {
            report.installer_bytes += meta.len();
            report.old_installers.push(item(path, meta));
        }
        if meta.len() >= large_bytes {
            report.large_files.push(item(path, meta));
        }
    }
    report.large_files.sort_by_key(|f| std::cmp::Reverse(f.size));
    report.large_files.truncate(20);
    report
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
    fn code_projects_and_app_internals_are_never_offered() {
        let d = tempfile::tempdir().unwrap();
        let same = b"identical bytes in many places";
        // User documents: these two are real duplicates.
        write(d.path(), "Photos/beach.jpg", same);
        write(d.path(), "Backup/beach.jpg", same);
        // Developer and app internals with the same bytes.
        write(d.path(), "site/node_modules/esbuild/bin/esbuild", same);
        write(d.path(), "other/node_modules/esbuild/bin/esbuild", same);
        write(d.path(), "repo-a/package.json", b"{}");
        write(d.path(), "repo-a/supabase/migrations/001.sql", same);
        write(d.path(), "repo-b/.git/HEAD", b"ref");
        write(d.path(), "repo-b/supabase/migrations/001.sql", same);
        write(d.path(), "rust/Cargo.toml", b"[package]");
        write(d.path(), "rust/src/data.bin", same);
        write(d.path(), "py/venv/lib/x.py", same);
        write(d.path(), "web/dist/app.js", same);
        write(d.path(), "Tool.app/Contents/Resources/x", same);
        write(d.path(), "Library/Caches/x", same);
        let r = analyze(&[d.path().to_path_buf()], None, Duration::from_secs(1), 1);
        assert_eq!(r.duplicates.len(), 1);
        let mut found: Vec<String> = r.duplicates[0]
            .copies
            .iter()
            .map(|c| c.path.strip_prefix(d.path()).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        found.sort();
        assert_eq!(found, vec!["Backup/beach.jpg".to_string(), "Photos/beach.jpg".to_string()]);
        // Large files inside projects aren't offered either.
        assert!(r.large_files.iter().all(|f| f.path.starts_with(d.path().join("Photos")) || f.path.starts_with(d.path().join("Backup"))));
    }

    #[test]
    fn a_folder_that_is_itself_a_project_is_skipped() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), ".git/HEAD", b"ref");
        write(d.path(), "a.txt", b"same");
        write(d.path(), "b.txt", b"same");
        let r = analyze(&[d.path().to_path_buf()], None, Duration::from_secs(1), 1);
        assert!(r.duplicates.is_empty() && r.large_files.is_empty());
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
        assert_eq!(r.duplicates[0].copies.len(), 2);
        assert_eq!(r.duplicate_bytes, 12);
    }

    #[test]
    fn suggests_keeping_the_copy_outside_downloads() {
        let d = tempfile::tempdir().unwrap();
        let downloads = d.path().join("Downloads");
        write(&downloads, "older.pdf", b"same doc");
        std::thread::sleep(Duration::from_millis(20));
        write(d.path(), "Documents/filed.pdf", b"same doc");
        let r = analyze(&[d.path().to_path_buf()], Some(&downloads), Duration::ZERO, u64::MAX);
        assert!(r.duplicates[0].copies[0].path.ends_with("Documents/filed.pdf"));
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
}
