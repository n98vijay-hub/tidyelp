//! Suggests where new files should go. Moving them is done by `actions`,
//! through `safefs`, with a journal entry for undo.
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

/// Lists plain files directly inside `dir` (not recursive) with a suggestion each.
/// Skips links, hidden files, partial downloads and cloud files that aren't downloaded.
pub fn scan(dir: &Path) -> std::io::Result<Vec<Suggestion>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let partial = [".crdownload", ".part", ".download", ".tmp"].iter().any(|s| name.ends_with(s));
        let plain = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !crate::cloud::online_only(&m));
        if plain && !name.starts_with('.') && !partial && !name.is_empty() {
            out.push(classify(&path));
        }
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(out)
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
}
