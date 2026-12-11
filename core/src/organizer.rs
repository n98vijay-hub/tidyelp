//! Suggests where new files should go. Moving them is done by `actions`,
//! through `safefs`, with a journal entry for undo.
//! It uses the user's rules, the file name, the text inside (plain text, Word
//! and PDF, read locally), and the file type. The AI classifier plugs in later
//! behind the same `Suggestion` shape.

use crate::rules::{self, Match, Rule};
use crate::{extract, sensitive, watch};
use serde::{Deserialize, Serialize};
use std::fs;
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

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Words in a document's text that say what it is. Checked only when the name doesn't.
const CONTENT_HINTS: &[(&[&str], &str, &str, &str)] = &[
    (
        &["wage and tax statement", "form w-2", "form 1099", "form 1040", "tax return"],
        "Tax",
        "Finance/Taxes",
        "Text inside looks like a tax form",
    ),
    (
        &["invoice number", "invoice no", "amount due", "receipt", "account statement", "billing period"],
        "Finance",
        "Finance/Receipts and bills",
        "Text inside looks like a receipt or bill",
    ),
    (
        &["curriculum vitae", "work experience", "offer letter", "employment offer"],
        "Career",
        "Personal/Career",
        "Text inside looks like a career document",
    ),
];

fn suggestion(path: &Path, file_name: String, category: &str, destination: &str, reason: String) -> Suggestion {
    Suggestion {
        path: path.to_path_buf(),
        file_name,
        category: category.into(),
        destination: destination.into(),
        reason,
        sensitive: false,
    }
}

/// Suggests a folder for one file. Order: private documents first (always,
/// whatever the rules say), then the user's rules, then the file's name, then
/// the text inside, then its type. The text is read only to decide; it isn't kept.
pub fn classify(path: &Path, rules: &[Rule]) -> Suggestion {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let lower = file_name.to_lowercase();
    let e = ext(path);
    let text = extract::text(path);
    let text_lower = text.as_deref().map(str::to_lowercase);

    let text_hit = text.as_deref().and_then(sensitive::detect);
    let name_hit = sensitive::detect(&lower.replace(['_', '-', '.'], " "));
    if let Some(reason) = text_hit.or(name_hit) {
        return Suggestion {
            sensitive: true,
            ..suggestion(path, file_name, "Government ID", "Personal/Government IDs", reason)
        };
    }

    if let Some(r) = rules::matching(rules, &file_name) {
        let why = match r.kind {
            Match::Extension => format!("Your rule: .{} files go here", r.value),
            Match::NameContains => format!("Your rule: names with \"{}\" go here", r.value),
        };
        return suggestion(path, file_name, "Your rule", &r.folder, why);
    }

    // A program is filed as a program, whatever its name says ("invoice.pdf.exe").
    if matches!(e.as_str(), "exe" | "msi" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" | "bat" | "cmd" | "scr" | "ps1" | "vbs" | "jar")
    {
        return suggestion(path, file_name, "Installer", "Installers", "Program or installer file".into());
    }

    let by_name: Option<(&str, &str, &str)> = if ["w2", "w-2", "1099", "1040", "tax"].iter().any(|k| lower.contains(k)) {
        Some(("Tax", "Finance/Taxes", "Name looks like a tax form"))
    } else if ["invoice", "receipt", "statement", "bill"].iter().any(|k| lower.contains(k)) {
        Some(("Finance", "Finance/Receipts and bills", "Name looks like a receipt or bill"))
    } else if ["resume", "cv", "offer letter"].iter().any(|k| lower.contains(k)) {
        Some(("Career", "Personal/Career", "Name looks like a career document"))
    } else {
        None
    };
    if let Some((c, d, r)) = by_name {
        return suggestion(path, file_name, c, d, r.into());
    }

    if let Some(t) = &text_lower
        && let Some((_, c, d, r)) = CONTENT_HINTS.iter().find(|(words, ..)| words.iter().any(|w| t.contains(w)))
    {
        return suggestion(path, file_name, c, d, (*r).into());
    }

    let (category, destination, reason): (&str, &str, &str) = match e.as_str() {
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
    };
    suggestion(path, file_name, category, destination, reason.into())
}

/// Lists plain files directly inside `dir` (not recursive) with a suggestion each.
/// Skips links, hidden files, partial downloads and cloud files that aren't downloaded.
pub fn scan(dir: &Path, rules: &[Rule]) -> std::io::Result<Vec<Suggestion>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let plain = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !crate::cloud::online_only(&m));
        if plain && watch::worth_reporting(name) {
            out.push(classify(&path, rules));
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
        assert!(classify(&ssn, &[]).sensitive);
        assert_eq!(classify(&ssn, &[]).destination, "Personal/Government IDs");
        assert_eq!(classify(&tax, &[]).category, "Tax");
        assert_eq!(classify(&exe, &[]).category, "Installer");
    }

    #[test]
    fn scan_skips_hidden_and_partial() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), ".DS_Store", "");
        touch(d.path(), "movie.mp4.crdownload", "");
        touch(d.path(), "photo.jpg", "");
        let found = scan(d.path(), &[]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file_name, "photo.jpg");
    }

    #[test]
    fn rules_come_after_private_checks() {
        let d = tempfile::tempdir().unwrap();
        let rules = vec![Rule { id: 1, kind: Match::Extension, value: "txt".into(), folder: "Notes".into(), created_at: 0, auto: false }];
        let note = touch(d.path(), "todo.txt", "buy milk");
        let id = touch(d.path(), "id.txt", "SSN 123-45-6789");
        assert_eq!(classify(&note, &rules).destination, "Notes");
        assert_eq!(classify(&note, &rules).category, "Your rule");
        assert_eq!(classify(&id, &rules).destination, "Personal/Government IDs");
    }

    #[test]
    fn reads_text_inside_when_the_name_says_nothing() {
        let d = tempfile::tempdir().unwrap();
        let doc = touch(d.path(), "scan0001.txt", "Form W-2 Wage and Tax Statement 2026");
        let s = classify(&doc, &[]);
        assert_eq!(s.destination, "Finance/Taxes");
        assert_eq!(s.reason, "Text inside looks like a tax form");
    }

    #[test]
    fn programs_are_filed_as_programs_whatever_the_name() {
        let d = tempfile::tempdir().unwrap();
        let p = touch(d.path(), "invoice.pdf.exe", "MZ");
        assert_eq!(classify(&p, &[]).destination, "Installers");
    }
}
