//! Notices new files in Downloads. It only looks: it never moves or opens
//! anything. A file counts as new once it has stopped changing, so a download
//! still in progress isn't reported half-finished.
//!
//! The folder is checked every few seconds instead of using OS file events.
//! Downloads holds one level of files, so a check is a single directory
//! listing, and it works the same on every system and on synced folders.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Size and modified time of one file, as seen by one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub size: u64,
    pub mtime_ns: i64,
}

#[derive(Debug, Default)]
pub struct Tracker {
    /// Files already reported, or present when watching started.
    known: HashSet<PathBuf>,
    /// New files waiting to stop changing, with what the last check saw.
    settling: HashMap<PathBuf, Seen>,
    started: bool,
}

/// Partial downloads, hidden files and links are never reported.
pub fn worth_reporting(name: &str) -> bool {
    let partial = [".crdownload", ".part", ".download", ".tmp", ".partial"]
        .iter()
        .any(|s| name.ends_with(s));
    !name.is_empty() && !name.starts_with('.') && !partial
}

/// Lists the plain files directly inside `dir`.
pub fn list(dir: &Path) -> std::io::Result<Vec<(PathBuf, Seen)>> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir)? {
        let path = e?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !worth_reporting(name) {
            continue;
        }
        if let Ok(m) = fs::symlink_metadata(&path)
            && m.is_file()
            && !crate::cloud::online_only(&m)
        {
            let fp = crate::safefs::fingerprint(&m);
            out.push((
                path,
                Seen {
                    size: fp.size,
                    mtime_ns: fp.mtime_ns,
                },
            ));
        }
    }
    Ok(out)
}

impl Tracker {
    /// Takes one check's listing and returns the files that just became
    /// ready: new since watching started, and unchanged since the last check.
    /// The first call only records what is already there.
    pub fn observe(&mut self, now: Vec<(PathBuf, Seen)>) -> Vec<PathBuf> {
        let present: HashSet<PathBuf> = now.iter().map(|(p, _)| p.clone()).collect();
        if !self.started {
            self.started = true;
            self.known = present;
            return Vec::new();
        }
        let mut ready = Vec::new();
        for (path, seen) in now {
            if self.known.contains(&path) {
                continue;
            }
            match self.settling.insert(path.clone(), seen) {
                Some(before) if before == seen && seen.size > 0 => {
                    self.settling.remove(&path);
                    self.known.insert(path.clone());
                    ready.push(path);
                }
                _ => {}
            }
        }
        // Forget files that were moved away, so a new file with the same name is noticed.
        self.known.retain(|p| present.contains(p));
        self.settling.retain(|p, _| present.contains(p));
        ready.sort();
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(size: u64, t: i64) -> Seen {
        Seen { size, mtime_ns: t }
    }

    #[test]
    fn existing_files_are_not_reported() {
        let mut t = Tracker::default();
        assert!(t.observe(vec![("a.pdf".into(), seen(1, 1))]).is_empty());
        assert!(t.observe(vec![("a.pdf".into(), seen(1, 1))]).is_empty());
    }

    #[test]
    fn new_file_is_reported_once_it_stops_changing() {
        let mut t = Tracker::default();
        t.observe(vec![]);
        assert!(t.observe(vec![("b.zip".into(), seen(10, 1))]).is_empty());
        assert!(
            t.observe(vec![("b.zip".into(), seen(20, 2))]).is_empty(),
            "still growing"
        );
        assert_eq!(
            t.observe(vec![("b.zip".into(), seen(20, 2))]),
            vec![PathBuf::from("b.zip")]
        );
        assert!(
            t.observe(vec![("b.zip".into(), seen(20, 2))]).is_empty(),
            "reported only once"
        );
    }

    #[test]
    fn empty_files_wait() {
        let mut t = Tracker::default();
        t.observe(vec![]);
        t.observe(vec![("c.txt".into(), seen(0, 1))]);
        assert!(t.observe(vec![("c.txt".into(), seen(0, 1))]).is_empty());
    }

    #[test]
    fn a_file_moved_away_and_back_is_new_again() {
        let mut t = Tracker::default();
        t.observe(vec![("d.pdf".into(), seen(5, 1))]);
        t.observe(vec![]);
        t.observe(vec![("d.pdf".into(), seen(5, 9))]);
        assert_eq!(
            t.observe(vec![("d.pdf".into(), seen(5, 9))]),
            vec![PathBuf::from("d.pdf")]
        );
    }

    #[test]
    fn lists_only_finished_visible_files() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("movie.mp4.crdownload"), b"x").unwrap();
        fs::write(d.path().join(".hidden"), b"x").unwrap();
        fs::write(d.path().join("ok.pdf"), b"x").unwrap();
        fs::create_dir(d.path().join("folder")).unwrap();
        let names: Vec<_> = list(d.path())
            .unwrap()
            .into_iter()
            .map(|(p, _)| p.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("ok.pdf")]);
    }
}
