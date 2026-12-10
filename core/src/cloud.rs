//! Knows which folders sync to a cloud service, and which files are
//! "online-only" placeholders that would download if read.
//!
//! Detection is by well-known locations. It can miss a sync app installed in
//! an unusual place, so the UI says "syncs to X" only when we're sure, and
//! never promises "stays on this computer" for synced folders.

use std::fs::Metadata;
use std::path::{Component, Path, PathBuf};

/// The cloud service a path syncs to, if we can tell.
pub fn provider(path: &Path, home: Option<&Path>) -> Option<String> {
    // Windows: OneDrive sets these to its root folders, and moves Documents
    // and Desktop under them when "back up folders" is on.
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(root) = std::env::var_os(var).filter(|v| !v.is_empty())
            && path.starts_with(PathBuf::from(root))
        {
            return Some("OneDrive".into());
        }
    }
    if let Some(p) = provider_from_components(path) {
        return Some(p);
    }
    // macOS "Desktop & Documents Folders" in iCloud relocates those folders
    // into iCloud Drive. Either the folder resolves into iCloud Drive, or
    // iCloud Drive has a folder of the same name. Not verified on a device.
    if cfg!(target_os = "macos")
        && let Some(home) = home
    {
        let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
        for name in ["Documents", "Desktop"] {
            let local = home.join(name);
            if path.starts_with(&local) {
                let resolved = local.canonicalize().ok();
                if resolved.is_some_and(|r| r.starts_with(&icloud)) || icloud.join(name).is_dir() {
                    return Some("iCloud Drive".into());
                }
            }
        }
    }
    None
}

/// Names that only appear in paths of cloud-synced folders.
pub fn provider_from_components(path: &Path) -> Option<String> {
    let parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    for (i, part) in parts.iter().enumerate() {
        let p = part.as_str();
        // macOS File Provider apps: ~/Library/CloudStorage/OneDrive-Personal, GoogleDrive-…, Dropbox, Box-Box
        if p == "CloudStorage" && i > 0 && parts[i - 1] == "Library" {
            let next = parts.get(i + 1).map(String::as_str).unwrap_or("");
            return Some(clean_provider(next));
        }
        if p == "Mobile Documents" || p == "iCloud Drive" || p == "iCloudDrive" {
            return Some("iCloud Drive".into());
        }
        if p == "OneDrive" || p.starts_with("OneDrive - ") {
            return Some("OneDrive".into());
        }
        if p == "Dropbox" || p.starts_with("Dropbox (") {
            return Some("Dropbox".into());
        }
        if p == "Google Drive" || p == "My Drive" {
            return Some("Google Drive".into());
        }
        if p == "Box" || p == "Box Sync" {
            return Some("Box".into());
        }
    }
    None
}

fn clean_provider(folder: &str) -> String {
    let f = folder.to_ascii_lowercase();
    if f.starts_with("onedrive") {
        "OneDrive".into()
    } else if f.starts_with("googledrive") {
        "Google Drive".into()
    } else if f.starts_with("dropbox") {
        "Dropbox".into()
    } else if f.starts_with("box") {
        "Box".into()
    } else if folder.is_empty() {
        "a cloud service".into()
    } else {
        folder.split('-').next().unwrap_or(folder).to_string()
    }
}

/// True if the file's contents aren't on this computer and reading it would
/// download it (OneDrive/iCloud "online-only" files).
#[cfg(windows)]
pub fn online_only(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x40000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(target_os = "macos")]
pub fn online_only(meta: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn online_only(_: &Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_common_sync_folders() {
        let cases = [
            (
                "/Users/sam/Library/CloudStorage/OneDrive-Personal/Documents",
                Some("OneDrive"),
            ),
            (
                "/Users/sam/Library/CloudStorage/GoogleDrive-sam@example.com/My Drive",
                Some("Google Drive"),
            ),
            (
                "/Users/sam/Library/Mobile Documents/com~apple~CloudDocs/Documents",
                Some("iCloud Drive"),
            ),
            ("C:\\Users\\sam\\OneDrive\\Documents", Some("OneDrive")),
            ("C:\\Users\\sam\\OneDrive - Contoso\\Documents", Some("OneDrive")),
            ("/home/sam/Dropbox/taxes", Some("Dropbox")),
            ("/home/sam/Documents", None),
        ];
        for (path, want) in cases {
            let p = PathBuf::from(path.replace('\\', std::path::MAIN_SEPARATOR_STR));
            assert_eq!(provider_from_components(&p).as_deref(), want, "{path}");
        }
    }
}
