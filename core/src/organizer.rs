//! Suggests where new files should go, moves them, and keeps an undo log.
//! v0 uses rules (file type + name + text check). The AI classifier plugs in later
//! behind the same `Suggestion` shape.

use crate::sensitive;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Suggestion {
    pub path: PathBuf,
    pub file_name: String,
    pub category: String,
    /// Folder relative to the user's Documents folder, e.g. "Finance/Taxes".
    pub destination: String,
    pub reason: String,
    pub sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MoveRecord {
    pub from: PathBuf,
    pub to: PathBuf,
}

const MAX_TEXT_BYTES: u64 = 256 * 1024;

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Reads the start of a plain-text file. PDF and Office text extraction comes later.
fn peek_text(path: &Path) -> Option<String> {
    if !matches!(ext(path).as_str(), "txt" | "csv" | "md") {
        return None;
    }
    let mut buf = Vec::new();
    fs::File::open(path).ok()?.take(MAX_TEXT_BYTES).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub fn classify(path: &Path) -> Suggestion {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let lower = file_name.to_lowercase();
    let e = ext(path);

    let text_hit = peek_text(path).as_deref().and_then(sensitive::detect);
    let name_hit = sensitive::detect(&lower.replace(['_', '-', '.'], " "));
    if let Some(reason) = text_hit.or(name_hit) {
        return Suggestion {
            path: path.to_path_buf(),
            file_name,
            category: "Government ID".into(),
            destination: "Personal/Government IDs".into(),
            reason,
            sensitive: true,
        };
    }

    let (category, destination, reason): (&str, &str, &str) =
        if ["w2", "w-2", "1099", "1040", "tax"].iter().any(|k| lower.contains(k)) {
            ("Tax", "Finance/Taxes", "Name looks like a tax form")
        } else if ["invoice", "receipt", "statement", "bill"].iter().any(|k| lower.contains(k)) {
            ("Finance", "Finance/Receipts and bills", "Name looks like a receipt or bill")
        } else if ["resume", "cv", "offer letter"].iter().any(|k| lower.contains(k)) {
            ("Career", "Personal/Career", "Name looks like a career document")
        } else {
            match e.as_str() {
                "exe" | "msi" | "dmg" | "pkg" | "deb" | "appimage" => {
                    ("Installer", "Installers", "Installer file, usually safe to remove after installing")
                }
                "zip" | "rar" | "7z" | "tar" | "gz" => ("Archive", "Archives", "Compressed archive"),
                "jpg" | "jpeg" | "png" | "heic" | "gif" | "webp" => ("Image", "Pictures", "Image file"),
                "mp4" | "mov" | "mkv" | "avi" => ("Video", "Videos", "Video file"),
                "mp3" | "wav" | "m4a" | "flac" => ("Audio", "Music", "Audio file"),
                "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" => ("Document", "Documents", "Document"),
                "xls" | "xlsx" | "csv" | "ods" => ("Spreadsheet", "Documents/Spreadsheets", "Spreadsheet"),
                "ppt" | "pptx" | "key" | "odp" => ("Presentation", "Documents/Presentations", "Presentation"),
                _ => ("Other", "Other", "Unknown type, needs your review"),
            }
        };
    Suggestion {
        path: path.to_path_buf(),
        file_name,
        category: category.into(),
        destination: destination.into(),
        reason: reason.into(),
        sensitive: false,
    }
}

/// Lists regular files directly inside `dir` (not recursive) with a suggestion each.
/// Skips hidden files and partial downloads.
pub fn scan(dir: &Path) -> std::io::Result<Vec<Suggestion>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let partial = [".crdownload", ".part", ".download", ".tmp"].iter().any(|s| name.ends_with(s));
        if path.is_file() && !name.starts_with('.') && !partial {
            out.push(classify(&path));
        }
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(out)
}

/// Picks a free path: "name.ext", then "name (2).ext", and so on. Never overwrites.
fn free_path(dir: &Path, file_name: &str) -> PathBuf {
    let first = dir.join(file_name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(file_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(file_name);
    let ext = p.extension().and_then(|s| s.to_str());
    (2..)
        .map(|n| match ext {
            Some(e) => dir.join(format!("{stem} ({n}).{e}")),
            None => dir.join(format!("{stem} ({n})")),
        })
        .find(|c| !c.exists())
        .expect("unbounded search finds a free name")
}

/// Moves a file into `root/destination`, creating folders as needed.
pub fn apply(s: &Suggestion, root: &Path) -> std::io::Result<MoveRecord> {
    if s.destination.split('/').any(|seg| seg == ".." || seg.is_empty()) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad destination"));
    }
    let dir = root.join(&s.destination);
    fs::create_dir_all(&dir)?;
    let to = free_path(&dir, &s.file_name);
    fs::rename(&s.path, &to)?;
    Ok(MoveRecord { from: s.path.clone(), to })
}

/// Puts a moved file back where it came from (never overwriting).
pub fn undo(rec: &MoveRecord) -> std::io::Result<PathBuf> {
    let dir = rec.from.parent().unwrap_or(Path::new("."));
    let name = rec.from.file_name().and_then(|n| n.to_str()).unwrap_or("restored");
    let back = free_path(dir, name);
    fs::rename(&rec.to, &back)?;
    Ok(back)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn classifies_by_name_and_content() {
        let d = tempfile::tempdir().unwrap();
        let ssn = touch(d.path(), "scan_12.txt", "SSN 123-45-6789");
        let tax = touch(d.path(), "W2_2026.pdf", "");
        let exe = touch(d.path(), "setup.exe", "");
        assert!(classify(&ssn).sensitive);
        assert_eq!(classify(&ssn).destination, "Personal/Government IDs");
        assert_eq!(classify(&tax).category, "Tax");
        assert_eq!(classify(&exe).category, "Installer");
    }

    #[test]
    fn scan_skips_hidden_and_partial() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), ".DS_Store", "");
        touch(d.path(), "movie.mp4.crdownload", "");
        touch(d.path(), "photo.jpg", "");
        let found = scan(d.path()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file_name, "photo.jpg");
    }

    #[test]
    fn apply_and_undo_round_trip_without_overwriting() {
        let src = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("Pictures")).unwrap();
        touch(&root.path().join("Pictures"), "photo.jpg", "old");
        let p = touch(src.path(), "photo.jpg", "new");

        let rec = apply(&classify(&p), root.path()).unwrap();
        assert_eq!(rec.to, root.path().join("Pictures/photo (2).jpg"));
        assert_eq!(fs::read_to_string(root.path().join("Pictures/photo.jpg")).unwrap(), "old");

        let back = undo(&rec).unwrap();
        assert_eq!(back, p);
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
    }

    #[test]
    fn rejects_escaping_destination() {
        let d = tempfile::tempdir().unwrap();
        let mut s = classify(&touch(d.path(), "a.txt", ""));
        s.destination = "../outside".into();
        assert!(apply(&s, d.path()).is_err());
    }
}
