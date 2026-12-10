//! Download Guardian: looks at a new download for signs that it may not be
//! what it seems. These are risk signals, not virus detections. Only an
//! antivirus engine (see `antivirus`) can confirm a threat, and Pip says so.

use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Signal {
    /// Short machine name, e.g. "double_extension".
    pub kind: &'static str,
    /// Plain-language explanation for the user.
    pub text: String,
}

/// File types that run code when opened.
const RUNS_CODE: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "pif", "ps1", "vbs", "vbe", "js", "jse", "wsf", "hta", "jar", "lnk",
    "reg", "cpl", "dmg", "pkg", "app", "command", "sh", "run", "appimage", "deb", "rpm",
];

/// Types people open as documents or media, which shouldn't hide a program.
const DOCUMENT_LIKE: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "jpg", "jpeg", "png", "gif", "heic",
    "webp", "mp3", "mp4", "mov", "wav", "zip",
];

/// Office types that can carry macros.
const MACRO_TYPES: &[&str] = &["docm", "xlsm", "pptm", "dotm", "xltm", "xlam"];

/// Characters that change how a name is displayed (e.g. "gnp.exe" shown as "exe.png").
const HIDDEN_CHARS: &[char] = &[
    '\u{202E}', '\u{202D}', '\u{202A}', '\u{202B}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{200F}',
];

fn lower_ext(name: &str) -> Option<String> {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| !e.is_empty() && !e.contains(' '))
}

/// What the first bytes of a file say it is, when it's a program.
fn program_kind(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"MZ") {
        Some("a Windows program")
    } else if head.starts_with(b"\x7fELF") {
        Some("a Linux program")
    } else if [
        &[0xCF, 0xFA, 0xED, 0xFE][..],
        &[0xCE, 0xFA, 0xED, 0xFE],
        &[0xCA, 0xFE, 0xBA, 0xBE],
    ]
    .iter()
    .any(|m| head.starts_with(m))
    {
        Some("a Mac program")
    } else if head.starts_with(b"#!") {
        Some("a script")
    } else {
        None
    }
}

/// Checks a name and the first bytes of the file.
pub fn signals_for(name: &str, head: &[u8]) -> Vec<Signal> {
    let mut out = Vec::new();
    let ext = lower_ext(name);
    let runs_code = ext.as_deref().is_some_and(|e| RUNS_CODE.contains(&e));

    if name.chars().any(|c| HIDDEN_CHARS.contains(&c)) {
        out.push(Signal {
            kind: "hidden_characters",
            text: "The name has hidden characters that can make it look like a different type of file".into(),
        });
    }

    // "invoice.pdf.exe": a document-like type right before a program type.
    let parts: Vec<&str> = name.split('.').collect();
    if runs_code && parts.len() >= 3 {
        let inner = parts[parts.len() - 2].to_ascii_lowercase();
        if DOCUMENT_LIKE.contains(&inner.as_str()) {
            out.push(Signal {
                kind: "double_extension",
                text: format!(
                    "It's named like a .{inner} file but it's a program (.{})",
                    ext.clone().unwrap_or_default()
                ),
            });
        }
    }

    if runs_code {
        out.push(Signal {
            kind: "runs_code",
            text: "This type of file runs a program when opened. Only open it if you trust where it came from".into(),
        });
    } else if let Some(kind) = program_kind(head) {
        out.push(Signal {
            kind: "disguised_program",
            text: format!(
                "It's named .{} but the file inside is {kind}",
                ext.clone().unwrap_or_else(|| "(no type)".into())
            ),
        });
    }

    if ext.as_deref().is_some_and(|e| MACRO_TYPES.contains(&e)) {
        out.push(Signal {
            kind: "macros",
            text: "This Office file can contain macros, small programs that run when it's opened".into(),
        });
    }
    out
}

/// Reads the first bytes of the file and checks it. Reads nothing else.
pub fn signals(path: &Path) -> Vec<Signal> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut head = Vec::new();
    if let Ok(f) = fs::File::open(path) {
        let _ = f.take(16).read_to_end(&mut head);
    }
    signals_for(&name, &head)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(name: &str, head: &[u8]) -> Vec<&'static str> {
        signals_for(name, head).into_iter().map(|s| s.kind).collect()
    }

    #[test]
    fn ordinary_files_have_no_signals() {
        assert!(kinds("Holiday photo.jpg", b"\xff\xd8\xff").is_empty());
        assert!(kinds("Report v2.final.pdf", b"%PDF-1.7").is_empty());
        assert!(kinds("notes", b"hello").is_empty());
    }

    #[test]
    fn flags_programs_and_double_extensions() {
        assert_eq!(kinds("setup.exe", b"MZ"), vec!["runs_code"]);
        assert_eq!(kinds("invoice.pdf.exe", b"MZ"), vec!["double_extension", "runs_code"]);
        assert_eq!(kinds("INVOICE.PDF.SCR", b""), vec!["double_extension", "runs_code"]);
    }

    #[test]
    fn flags_programs_named_as_documents() {
        assert_eq!(kinds("invoice.pdf", b"MZ\x90\x00"), vec!["disguised_program"]);
        assert_eq!(kinds("photo.jpg", b"\x7fELF"), vec!["disguised_program"]);
        assert_eq!(kinds("song.mp3", &[0xCF, 0xFA, 0xED, 0xFE]), vec!["disguised_program"]);
    }

    #[test]
    fn flags_hidden_characters_and_macros() {
        assert_eq!(
            kinds("photo\u{202E}gnp.exe", b"MZ"),
            vec!["hidden_characters", "runs_code"]
        );
        assert_eq!(kinds("budget.xlsm", b"PK"), vec!["macros"]);
    }
}
