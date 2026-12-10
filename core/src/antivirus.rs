//! Scans files with the computer's own antivirus engine: Microsoft Defender
//! on Windows, ClamAV on Mac and Linux. Tidyelp never ships its own engine.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ScanResult {
    Clean { engine: String, files: usize },
    Threats { engine: String, found: Vec<PathBuf> },
    /// No engine found. On Mac and Linux the user is offered ClamAV.
    NoEngine { hint: String },
    Failed { engine: String, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    Clean,
    Threat,
    Error,
}

/// Defender's MpCmdRun: 0 = no threat, 2 = threat found. ClamAV's clamscan:
/// 0 = clean, 1 = virus found, anything else = error.
pub fn verdict(engine: &str, code: Option<i32>) -> Verdict {
    match (engine, code) {
        (_, Some(0)) => Verdict::Clean,
        ("Microsoft Defender", Some(2)) | ("ClamAV", Some(1)) => Verdict::Threat,
        _ => Verdict::Error,
    }
}

fn engine() -> Option<(String, PathBuf)> {
    if cfg!(windows) {
        let base = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        let p = Path::new(&base).join("Windows Defender").join("MpCmdRun.exe");
        return p.exists().then(|| ("Microsoft Defender".to_string(), p));
    }
    ["/opt/homebrew/bin/clamscan", "/usr/local/bin/clamscan", "/usr/bin/clamscan"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .map(|p| ("ClamAV".to_string(), p))
}

/// Scans each file. Reports which ones the engine flagged; never deletes anything.
pub fn scan(files: &[PathBuf]) -> ScanResult {
    let Some((name, exe)) = engine() else {
        return ScanResult::NoEngine {
            hint: if cfg!(target_os = "macos") {
                "Install ClamAV (brew install clamav) so Pip can scan downloads.".into()
            } else {
                "No antivirus engine found. Install ClamAV so Pip can scan downloads.".into()
            },
        };
    };
    let mut found = Vec::new();
    for f in files {
        let out = if name == "Microsoft Defender" {
            Command::new(&exe).args(["-Scan", "-ScanType", "3", "-DisableRemediation", "-File"]).arg(f).output()
        } else {
            Command::new(&exe).args(["--no-summary", "--infected"]).arg(f).output()
        };
        match out {
            Ok(o) => match verdict(&name, o.status.code()) {
                Verdict::Clean => {}
                Verdict::Threat => found.push(f.clone()),
                Verdict::Error => {
                    let message = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    return ScanResult::Failed { engine: name, message };
                }
            },
            Err(e) => return ScanResult::Failed { engine: name, message: e.to_string() },
        }
    }
    if found.is_empty() {
        ScanResult::Clean { engine: name, files: files.len() }
    } else {
        ScanResult::Threats { engine: name, found }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_exit_codes_per_engine() {
        assert_eq!(verdict("Microsoft Defender", Some(0)), Verdict::Clean);
        assert_eq!(verdict("Microsoft Defender", Some(2)), Verdict::Threat);
        assert_eq!(verdict("ClamAV", Some(1)), Verdict::Threat);
        assert_eq!(verdict("ClamAV", Some(2)), Verdict::Error);
        assert_eq!(verdict("Microsoft Defender", Some(1)), Verdict::Error);
        assert_eq!(verdict("ClamAV", None), Verdict::Error);
    }

    #[test]
    fn empty_scan_is_clean_or_no_engine() {
        match scan(&[]) {
            ScanResult::Clean { files, .. } => assert_eq!(files, 0),
            ScanResult::NoEngine { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }
}
