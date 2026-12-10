//! What Pip can honestly say about this computer right now, built only from
//! data Tidyelp measured: the files in Downloads and the daily free-space
//! readings. If there's no data for something, Pip says nothing about it.

use crate::db::DiskDay;
use serde::Serialize;
use std::collections::HashMap;

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
const WEEK_SECS: u64 = 7 * 24 * 60 * 60;

/// One file in Downloads: size in bytes, age in seconds, type without the dot.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadFile {
    pub size: u64,
    pub age_secs: u64,
    pub ext: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Context {
    /// Short sentences Pip can say, most useful first.
    pub lines: Vec<String>,
}

/// The kind of file, as a person would say it.
pub fn kind_of(ext: &str) -> &'static str {
    match ext {
        "mp4" | "mov" | "mkv" | "avi" | "webm" => "videos",
        "jpg" | "jpeg" | "png" | "heic" | "gif" | "webp" => "pictures",
        "exe" | "msi" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" => "installers",
        "zip" | "rar" | "7z" | "tar" | "gz" => "archives",
        "pdf" | "doc" | "docx" | "txt" | "rtf" | "odt" | "md" => "documents",
        "mp3" | "wav" | "m4a" | "flac" => "music",
        "xls" | "xlsx" | "csv" | "ods" => "spreadsheets",
        _ => "other files",
    }
}

fn size_text(bytes: f64) -> String {
    let gb = bytes / GB;
    let mb = bytes / (1024.0 * 1024.0);
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        "less than 1 MB".into()
    }
}

/// "Your Downloads got 6.2 GB of new files this week, mostly videos (4.1 GB)."
pub fn downloads_week(files: &[DownloadFile]) -> Option<String> {
    let recent: Vec<&DownloadFile> = files.iter().filter(|f| f.age_secs <= WEEK_SECS).collect();
    let total: u64 = recent.iter().map(|f| f.size).sum();
    if total == 0 {
        return None;
    }
    let mut by_kind: HashMap<&str, u64> = HashMap::new();
    for f in &recent {
        *by_kind.entry(kind_of(&f.ext)).or_default() += f.size;
    }
    let (kind, bytes) = by_kind.into_iter().max_by_key(|(k, b)| (*b, std::cmp::Reverse(*k)))?;
    let mostly = if bytes * 2 > total {
        format!(", mostly {kind} ({})", size_text(bytes as f64))
    } else {
        String::new()
    };
    Some(format!(
        "Your Downloads got {} of new files this week ({} file{}){mostly}.",
        size_text(total as f64),
        recent.len(),
        if recent.len() == 1 { "" } else { "s" }
    ))
}

/// Compares free space on the main disk (the biggest one recorded) today with
/// about a week ago. Needs readings on at least two different days.
pub fn disk_trend(days: &[DiskDay]) -> Option<String> {
    let main = days
        .iter()
        .max_by(|a, b| a.total_gb.total_cmp(&b.total_gb))?
        .mount
        .clone();
    let mut mine: Vec<&DiskDay> = days.iter().filter(|d| d.mount == main).collect();
    mine.sort_by(|a, b| a.day.cmp(&b.day));
    let last = *mine.last()?;
    let first = *mine.get(mine.len().saturating_sub(8))?;
    if first.day == last.day {
        return None;
    }
    let change = last.free_gb - first.free_gb;
    let since = &first.day;
    Some(if change.abs() < 0.5 {
        format!(
            "Free space has stayed about the same since {since} ({:.0} GB free).",
            last.free_gb
        )
    } else if change < 0.0 {
        format!("You have {:.1} GB less free space than on {since}.", -change)
    } else {
        format!("You have {change:.1} GB more free space than on {since}.")
    })
}

pub fn build(downloads: &[DownloadFile], days: &[DiskDay]) -> Context {
    let waiting = downloads.len();
    let mut lines = Vec::new();
    if waiting > 0 {
        lines.push(format!(
            "{waiting} file{} in Downloads to sort.",
            if waiting == 1 { "" } else { "s" }
        ));
    }
    lines.extend(downloads_week(downloads));
    lines.extend(disk_trend(days));
    Context { lines }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(mb: u64, days: u64, ext: &str) -> DownloadFile {
        DownloadFile {
            size: mb * 1024 * 1024,
            age_secs: days * 86_400,
            ext: ext.into(),
        }
    }

    fn day(day: &str, mount: &str, total: f64, free: f64) -> DiskDay {
        DiskDay {
            day: day.into(),
            mount: mount.into(),
            total_gb: total,
            free_gb: free,
        }
    }

    #[test]
    fn describes_this_weeks_downloads() {
        let files = [f(4096, 1, "mp4"), f(1024, 2, "zip"), f(500, 30, "pdf")];
        assert_eq!(
            downloads_week(&files).unwrap(),
            "Your Downloads got 5.0 GB of new files this week (2 files), mostly videos (4.0 GB)."
        );
        assert_eq!(downloads_week(&[f(10, 30, "pdf")]), None, "nothing new this week");
        let tiny = DownloadFile { size: 300_000, age_secs: 60, ext: "jpg".into() };
        assert_eq!(downloads_week(&[tiny]).unwrap(), "Your Downloads got less than 1 MB of new files this week (1 file), mostly pictures (less than 1 MB).");
        assert_eq!(
            downloads_week(&[f(10, 1, "pdf"), f(10, 1, "zip")]).unwrap(),
            "Your Downloads got 20 MB of new files this week (2 files)."
        );
    }

    #[test]
    fn compares_free_space_on_the_main_disk() {
        let days = [
            day("2026-12-01", "/", 500.0, 60.0),
            day("2026-12-01", "/mnt/usb", 64.0, 10.0),
            day("2026-12-08", "/", 500.0, 52.5),
        ];
        assert_eq!(
            disk_trend(&days).unwrap(),
            "You have 7.5 GB less free space than on 2026-12-01."
        );
        assert_eq!(disk_trend(&days[..1]), None, "one day isn't a trend");
        assert_eq!(disk_trend(&[]), None);
    }

    #[test]
    fn says_nothing_without_data() {
        assert!(build(&[], &[]).lines.is_empty());
        assert_eq!(
            build(&[f(1, 40, "pdf")], &[]).lines,
            vec!["1 file in Downloads to sort."]
        );
    }
}
