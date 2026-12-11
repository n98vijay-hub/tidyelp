//! The one place Tidyelp changes files. Every move and trash goes through here.
//!
//! Rules this module enforces:
//! - Only regular files are touched. Links (symlinks, Windows reparse points)
//!   and folders are refused.
//! - A file is only acted on if it is still the file the scan saw: same size
//!   and same modified time (and, where given, the same SHA-256).
//! - Moves never replace an existing file. The "is this name free?" check and
//!   the move happen in one step the OS guarantees, so there is no race.
//! - Moves to another drive copy to a temporary file, check the copy's
//!   SHA-256, put it in place without replacing anything, and only then remove
//!   the original.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// What we know about a file at scan time, to recognise it later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub size: u64,
    /// Modified time in nanoseconds since 1970.
    pub mtime_ns: i64,
}

#[derive(Debug)]
pub enum SafeError {
    /// The file is a link, a folder or a special file.
    NotRegularFile(PathBuf),
    /// The file isn't inside the folders Tidyelp looks after.
    OutsideAllowed(PathBuf),
    /// The file changed (or was replaced) since the scan.
    Changed(PathBuf),
    /// The file is gone.
    Missing(PathBuf),
    /// The copy made for a cross-drive move didn't match the original.
    CopyMismatch(PathBuf),
    Io(io::Error),
}

impl std::fmt::Display for SafeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SafeError::NotRegularFile(p) => write!(f, "{} is a link or folder, so Pip leaves it alone", name(p)),
            SafeError::OutsideAllowed(p) => write!(f, "{} is outside the folders Pip looks after", name(p)),
            SafeError::Changed(p) => write!(f, "{} changed since Pip looked at it. Scan again first", name(p)),
            SafeError::Missing(p) => write!(f, "{} isn't there any more", name(p)),
            SafeError::CopyMismatch(p) => write!(f, "The copy of {} didn't match, so the original was kept", name(p)),
            SafeError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SafeError {}

impl From<io::Error> for SafeError {
    fn from(e: io::Error) -> Self {
        SafeError::Io(e)
    }
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

pub fn fingerprint(meta: &Metadata) -> Fingerprint {
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    Fingerprint {
        size: meta.len(),
        mtime_ns,
    }
}

/// True for Windows reparse points (symlinks, junctions, cloud placeholders
/// that redirect). Always false elsewhere; links there are caught by is_symlink.
#[cfg(windows)]
fn is_reparse_point(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}
#[cfg(not(windows))]
fn is_reparse_point(_: &Metadata) -> bool {
    false
}

/// Reads a path's own metadata (not a link's target) and refuses anything
/// that isn't a plain file.
pub fn regular_file(path: &Path) -> Result<Metadata, SafeError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(SafeError::Missing(path.to_path_buf())),
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() || !meta.is_file() || is_reparse_point(&meta) {
        return Err(SafeError::NotRegularFile(path.to_path_buf()));
    }
    Ok(meta)
}

/// True if `path`'s folder, with links resolved, is inside one of `roots`.
/// The file itself must be checked with `regular_file`, which refuses links.
pub fn within(path: &Path, roots: &[PathBuf]) -> bool {
    let Some(parent) = path.parent() else { return false };
    let Ok(parent) = parent.canonicalize() else {
        return false;
    };
    roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|r| parent.starts_with(&r))
}

/// Checks that `path` is a plain file inside `roots` and still matches `expected`.
pub fn verify(path: &Path, roots: &[PathBuf], expected: Fingerprint) -> Result<Metadata, SafeError> {
    let meta = regular_file(path)?;
    if !within(path, roots) {
        return Err(SafeError::OutsideAllowed(path.to_path_buf()));
    }
    if fingerprint(&meta) != expected {
        return Err(SafeError::Changed(path.to_path_buf()));
    }
    Ok(meta)
}

pub fn sha256(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// A file name is one plain segment: no separators, no "." or "..".
pub fn safe_file_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', '\0']) && !(cfg!(windows) && n.contains(':'))
}

/// "name.ext", then "name (2).ext", "name (3).ext"…
fn candidate(dir: &Path, file_name: &str, n: u32) -> PathBuf {
    if n == 1 {
        return dir.join(file_name);
    }
    let p = Path::new(file_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(file_name);
    match p.extension().and_then(|s| s.to_str()) {
        Some(e) => dir.join(format!("{stem} ({n}).{e}")),
        None => dir.join(format!("{stem} ({n})")),
    }
}

/// Outcome of a move, for the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub to: PathBuf,
    /// True if the file crossed drives (copied, checked, original removed).
    pub copied: bool,
    /// True if the destination folder didn't exist and was made for this file.
    pub new_folder: bool,
}

/// Moves a plain file into `dir`, keeping its name or adding " (2)" and so
/// on. Never replaces an existing file. `expected` guards against the file
/// having changed since it was scanned.
pub fn move_into(src: &Path, dir: &Path, expected: Fingerprint) -> Result<Moved, SafeError> {
    let meta = regular_file(src)?;
    if fingerprint(&meta) != expected {
        return Err(SafeError::Changed(src.to_path_buf()));
    }
    let file_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| SafeError::NotRegularFile(src.to_path_buf()))?;
    let new_folder = !dir.is_dir();
    fs::create_dir_all(dir)?;
    for n in 1..10_000 {
        let to = candidate(dir, file_name, n);
        match rename_no_replace(src, &to) {
            Ok(()) => return Ok(Moved { to, copied: false, new_folder }),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) if needs_copy(&e) => return copy_across(src, dir, file_name, expected).map(|m| Moved { new_folder, ..m }),
            Err(e) => return Err(e.into()),
        }
    }
    Err(SafeError::Io(io::Error::other("no free file name")))
}

/// Errors that mean "these are different drives" or "this drive can't link".
fn needs_copy(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::CrossesDevices || e.kind() == io::ErrorKind::Unsupported {
        return true;
    }
    #[cfg(unix)]
    {
        // FAT and exFAT drives refuse hard links with EPERM or ENOTSUP.
        matches!(e.raw_os_error(), Some(1) | Some(45) | Some(95))
    }
    #[cfg(windows)]
    {
        e.raw_os_error() == Some(17) // ERROR_NOT_SAME_DEVICE
    }
}

/// Renames `from` to `to` only if `to` doesn't exist, as one OS operation.
/// Fails with `AlreadyExists` otherwise.
#[cfg(unix)]
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    // link() fails if `to` exists, atomically. Then drop the old name.
    // If we crash between the two steps, both names point at the same file;
    // the journal's recovery removes the extra name.
    fs::hard_link(from, to)?;
    if let Err(e) = fs::remove_file(from) {
        let _ = fs::remove_file(to);
        return Err(e);
    }
    Ok(())
}

#[cfg(windows)]
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    let (f, t) = (wide(from), wide(to));
    // Flags 0: no MOVEFILE_REPLACE_EXISTING, no MOVEFILE_COPY_ALLOWED.
    // SAFETY: both buffers are NUL-terminated UTF-16 and outlive the call.
    let ok = unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), 0) };
    if ok == 0 {
        let e = io::Error::last_os_error();
        // ERROR_FILE_EXISTS (80) and ERROR_ALREADY_EXISTS (183)
        if matches!(e.raw_os_error(), Some(80) | Some(183)) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, e));
        }
        return Err(e);
    }
    Ok(())
}

/// Cross-drive move: copy to a hidden temporary file next to the destination,
/// check it, put it in place without replacing anything, then remove the original.
fn copy_across(src: &Path, dir: &Path, file_name: &str, expected: Fingerprint) -> Result<Moved, SafeError> {
    let src_hash = sha256(src)?;
    let tmp = (0..1000)
        .map(|i| dir.join(format!(".tidyelp-partial-{}-{i}", std::process::id())))
        .find_map(|p| File::create_new(&p).ok().map(|f| (p, f)));
    let Some((tmp, mut out)) = tmp else {
        return Err(SafeError::Io(io::Error::other("couldn't create a temporary file")));
    };
    let result = (|| -> Result<Moved, SafeError> {
        let mut input = File::open(src)?;
        io::copy(&mut input, &mut out)?;
        out.flush()?;
        if let Ok(m) = fs::metadata(src).and_then(|m| m.modified()) {
            let _ = out.set_modified(m);
        }
        out.sync_all()?;
        drop(out);
        if sha256(&tmp)? != src_hash {
            return Err(SafeError::CopyMismatch(src.to_path_buf()));
        }
        // The original must not have changed while we copied it.
        if fingerprint(&regular_file(src)?) != expected || sha256(src)? != src_hash {
            return Err(SafeError::Changed(src.to_path_buf()));
        }
        for n in 1..10_000 {
            let to = candidate(dir, file_name, n);
            match rename_no_replace(&tmp, &to) {
                Ok(()) => {
                    fs::remove_file(src)?;
                    return Ok(Moved { to, copied: true, new_folder: false });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(SafeError::Io(io::Error::other("no free file name")))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Checks, after a move, that it really happened: the new file is a plain
/// file of the expected size inside `roots`, and nothing is left at the old path.
/// Pip only reports a move as done once this passes.
pub fn confirm_moved(from: &Path, to: &Path, roots: &[PathBuf], expected: Fingerprint) -> Result<(), SafeError> {
    let meta = regular_file(to)?;
    if !within(to, roots) {
        return Err(SafeError::OutsideAllowed(to.to_path_buf()));
    }
    if meta.len() != expected.size {
        return Err(SafeError::Changed(to.to_path_buf()));
    }
    if gone(from)? {
        Ok(())
    } else {
        Err(SafeError::Io(io::Error::other(format!("{} is still in its old place", name(from)))))
    }
}

/// Checks, after sending a file to the Trash, that it left its folder.
pub fn confirm_trashed(path: &Path) -> Result<(), SafeError> {
    if gone(path)? {
        Ok(())
    } else {
        Err(SafeError::Io(io::Error::other(format!("{} is still there, so it didn't go to the Trash", name(path)))))
    }
}

/// True if nothing (not even a broken link) is at `path`.
fn gone(path: &Path) -> Result<bool, SafeError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

/// Sends a plain file to the system Trash after checking it is still the
/// file the scan saw.
pub fn trash(path: &Path, roots: &[PathBuf], expected: Fingerprint) -> Result<(), SafeError> {
    verify(path, roots, expected)?;
    trash::delete(path).map_err(|e| SafeError::Io(io::Error::other(e.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, body: &str) -> (PathBuf, Fingerprint) {
        let p = dir.join(name);
        fs::write(&p, body).unwrap();
        let fp = fingerprint(&fs::metadata(&p).unwrap());
        (p, fp)
    }

    #[test]
    fn says_when_it_made_the_folder() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let bills = dst.path().join("Finance/Bills");
        let (a, fa) = write(src.path(), "a.txt", "a");
        assert!(move_into(&a, &bills, fa).unwrap().new_folder);
        let (b, fb) = write(src.path(), "b.txt", "b");
        assert!(!move_into(&b, &bills, fb).unwrap().new_folder);
    }

    #[test]
    fn moves_without_replacing() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        fs::write(dst.path().join("a.txt"), "existing").unwrap();
        let (p, fp) = write(src.path(), "a.txt", "new");
        let m = move_into(&p, dst.path(), fp).unwrap();
        assert_eq!(m.to, dst.path().join("a (2).txt"));
        assert_eq!(fs::read_to_string(dst.path().join("a.txt")).unwrap(), "existing");
        assert_eq!(fs::read_to_string(&m.to).unwrap(), "new");
        assert!(!p.exists());
    }

    #[test]
    fn rename_no_replace_refuses_existing() {
        let d = tempfile::tempdir().unwrap();
        let (a, _) = write(d.path(), "a", "A");
        let (b, _) = write(d.path(), "b", "B");
        let e = rename_no_replace(&a, &b).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&b).unwrap(), "B");
        assert!(a.exists());
    }

    #[test]
    fn refuses_changed_files() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let (p, fp) = write(src.path(), "a.txt", "one");
        fs::write(&p, "changed!").unwrap();
        assert!(matches!(move_into(&p, dst.path(), fp), Err(SafeError::Changed(_))));
        assert!(p.exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks() {
        let d = tempfile::tempdir().unwrap();
        let (target, _) = write(d.path(), "real.txt", "x");
        let link = d.path().join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(matches!(regular_file(&link), Err(SafeError::NotRegularFile(_))));
        let fp = fingerprint(&fs::metadata(&target).unwrap());
        assert!(matches!(
            trash(&link, &[d.path().to_path_buf()], fp),
            Err(SafeError::NotRegularFile(_))
        ));
        assert!(target.exists());
    }

    #[test]
    fn copy_path_checks_and_keeps_names_free() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        fs::write(dst.path().join("a.txt"), "existing").unwrap();
        let (p, fp) = write(src.path(), "a.txt", "payload");
        let m = copy_across(&p, dst.path(), "a.txt", fp).unwrap();
        assert!(m.copied);
        assert_eq!(m.to, dst.path().join("a (2).txt"));
        assert_eq!(fs::read_to_string(&m.to).unwrap(), "payload");
        assert!(!p.exists());
        let leftovers: Vec<_> = fs::read_dir(dst.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".tidyelp-partial"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn within_checks_roots() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let (inside, _) = write(root.path(), "a", "");
        let (outside, _) = write(other.path(), "b", "");
        assert!(within(&inside, &[root.path().to_path_buf()]));
        assert!(!within(&outside, &[root.path().to_path_buf()]));
        assert!(!within(&root.path().join("../x"), &[root.path().to_path_buf()]));
    }

    #[test]
    fn file_names_are_single_segments() {
        assert!(safe_file_name("report.pdf"));
        assert!(!safe_file_name("../x"));
        assert!(!safe_file_name("a/b"));
        assert!(!safe_file_name(".."));
    }

    #[test]
    fn confirms_real_moves_only() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let roots = [dst.path().to_path_buf()];
        let (p, fp) = write(src.path(), "a.txt", "hello");
        let m = move_into(&p, dst.path(), fp).unwrap();
        confirm_moved(&p, &m.to, &roots, fp).unwrap();

        // Destination missing.
        assert!(matches!(confirm_moved(&p, &dst.path().join("nope.txt"), &roots, fp), Err(SafeError::Missing(_))));
        // Destination outside the allowed folders.
        assert!(matches!(confirm_moved(&p, &m.to, &[src.path().to_path_buf()], fp), Err(SafeError::OutsideAllowed(_))));
        // Wrong size.
        let bigger = Fingerprint { size: fp.size + 1, ..fp };
        assert!(matches!(confirm_moved(&p, &m.to, &roots, bigger), Err(SafeError::Changed(_))));
        // Source still there.
        let (p2, fp2) = write(src.path(), "b.txt", "hello");
        fs::copy(&p2, dst.path().join("b.txt")).unwrap();
        assert!(confirm_moved(&p2, &dst.path().join("b.txt"), &roots, fp2).is_err());
    }

    #[test]
    fn confirms_trash_only_when_the_file_left() {
        let d = tempfile::tempdir().unwrap();
        let (p, _) = write(d.path(), "a.txt", "x");
        assert!(confirm_trashed(&p).is_err());
        fs::remove_file(&p).unwrap();
        confirm_trashed(&p).unwrap();
    }
}
