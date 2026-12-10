//! Spots common problems and offers fixes. In v1 every fix waits for the
//! user's OK. Fixes come from this tested list; the AI explains and picks,
//! it never invents commands.

use crate::system::Status;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Temporary files in `dir` not changed for at least `age`, and their total size.
pub fn old_temp_files(dir: &Path, age: Duration) -> (Vec<PathBuf>, u64) {
    let mut files = Vec::new();
    crate::storage::walk(dir, &mut files);
    let now = SystemTime::now();
    let mut total = 0;
    let old: Vec<PathBuf> = files
        .into_iter()
        .filter(|(_, m)| m.modified().ok().and_then(|t| now.duration_since(t).ok()).is_some_and(|a| a >= age))
        .map(|(p, m)| {
            total += m.len();
            p
        })
        .collect();
    (old, total)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Problem {
    pub id: String,
    pub title: String,
    pub why: String,
    /// The fix Pip offers, or None when the user has to act.
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    /// Open the Free up space job.
    FreeSpace,
    /// Clear temporary files older than a week (to the Trash).
    ClearOldTemp,
}

pub fn find(status: &Status, temp_bytes: u64) -> Vec<Problem> {
    let mut out = Vec::new();
    for d in &status.disks {
        if d.total_gb > 0.0 && d.free_gb / d.total_gb < 0.10 {
            out.push(Problem {
                id: format!("disk-full:{}", d.mount),
                title: format!("{} is almost full", if d.name.is_empty() { &d.mount } else { &d.name }),
                why: format!("Only {} GB of {} GB is free. A full disk makes everything slow and can stop updates.", d.free_gb, d.total_gb),
                fix: Some(Fix::FreeSpace),
            });
        }
    }
    if status.memory_used_pct > 85.0 {
        let top = status.top_apps.first().map(|a| format!(" {} is using the most ({} MB).", a.name, a.memory_mb)).unwrap_or_default();
        out.push(Problem {
            id: "memory-high".into(),
            title: "Memory is nearly full".into(),
            why: format!("{}% of memory is in use.{top} Closing apps you're not using will help.", status.memory_used_pct.round()),
            fix: None,
        });
    }
    if temp_bytes > 1024 * 1024 * 1024 {
        out.push(Problem {
            id: "temp-large".into(),
            title: "Lots of old temporary files".into(),
            why: format!("Temporary files are taking {:.1} GB. Apps leave these behind.", temp_bytes as f64 / 1024f64.powi(3)),
            fix: Some(Fix::ClearOldTemp),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{AppUsage, DiskInfo};

    fn status(free: f64, mem: f64) -> Status {
        Status {
            disks: vec![DiskInfo { name: "Main".into(), mount: "/".into(), total_gb: 500.0, free_gb: free }],
            memory_used_pct: mem,
            cpu_used_pct: 5.0,
            top_apps: vec![AppUsage { name: "Chrome".into(), memory_mb: 2100 }],
            health_score: 80,
        }
    }

    #[test]
    fn old_temp_respects_age() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("t.tmp"), b"abc").unwrap();
        assert_eq!(old_temp_files(d.path(), Duration::ZERO).1, 3);
        assert!(old_temp_files(d.path(), Duration::from_secs(3600)).0.is_empty());
    }

    #[test]
    fn healthy_computer_has_no_problems() {
        assert!(find(&status(200.0, 40.0), 0).is_empty());
    }

    #[test]
    fn spots_full_disk_memory_and_temp() {
        let p = find(&status(20.0, 92.0), 3 * 1024 * 1024 * 1024);
        let ids: Vec<_> = p.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["disk-full:/", "memory-high", "temp-large"]);
        assert_eq!(p[0].fix, Some(Fix::FreeSpace));
        assert!(p[1].why.contains("Chrome"));
    }
}
