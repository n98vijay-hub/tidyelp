//! Everything that changes the user's files, end to end: register what a scan
//! found, act only on registered items after re-checking them, write each
//! step to the journal, undo from the journal, and recover after a crash.

use crate::db::{Db, Entry, NewItem, Op};
use crate::guardian::{self, Signal};
use crate::organizer::Suggestion;
use crate::rules::{self, Choice, Proposal};
use crate::safefs::{self, Fingerprint, SafeError};
use crate::storage::Report;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, String>;

fn db_err(e: rusqlite::Error) -> String {
    format!("Pip's database had a problem: {e}")
}

// ---------- organizing downloads ----------

/// Where filed items may go: the Documents folder, and a local private folder
/// used instead of Documents for private files when Documents syncs to a cloud.
#[derive(Debug, Clone)]
pub struct FilingRoots {
    pub documents: PathBuf,
    pub documents_syncs_to: Option<String>,
    pub private: Option<PathBuf>,
}

impl FilingRoots {
    fn all(&self) -> Vec<PathBuf> {
        std::iter::once(self.documents.clone())
            .chain(self.private.clone())
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct OrganizeItem {
    pub id: i64,
    pub file_name: String,
    pub category: String,
    /// Shown to the user, e.g. "Documents/Finance/Taxes".
    pub destination: String,
    pub reason: String,
    pub sensitive: bool,
    /// The cloud service the destination syncs to, if any.
    pub syncs_to: Option<String>,
    /// Download Guardian warning signs. Not virus detections.
    pub signals: Vec<Signal>,
}

/// Turns a relative destination like "Finance/Taxes" into a folder under
/// `root`, refusing anything that could escape it.
pub fn destination_dir(root: &Path, relative: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = relative.split('/').collect();
    if parts.iter().all(|p| safefs::safe_file_name(p)) {
        Some(parts.iter().fold(root.to_path_buf(), |acc, p| acc.join(p)))
    } else {
        None
    }
}

/// Saves organizer suggestions as a new scan and returns them with IDs.
pub fn register_organize(db: &Db, suggestions: &[Suggestion], roots: &FilingRoots) -> Result<Vec<OrganizeItem>> {
    let scan = db.new_scan("organize").map_err(db_err)?;
    let mut out = Vec::new();
    for s in suggestions {
        let Ok(meta) = safefs::regular_file(&s.path) else {
            continue;
        };
        // Private files go to the local private folder when Documents syncs.
        let (root, label, syncs_to) = match (&roots.private, &roots.documents_syncs_to) {
            (Some(private), Some(_)) if s.sensitive => (private.clone(), folder_label(private), None),
            _ => (
                roots.documents.clone(),
                "Documents".to_string(),
                roots.documents_syncs_to.clone(),
            ),
        };
        let Some(dir) = destination_dir(&root, &s.destination) else {
            continue;
        };
        let id = db
            .add_item(
                scan,
                &NewItem {
                    kind: "organize".into(),
                    path: s.path.clone(),
                    fp: safefs::fingerprint(&meta),
                    sha256: None,
                    group: None,
                    destination: Some(dir.to_string_lossy().into_owned()),
                },
            )
            .map_err(db_err)?;
        let mut reason = s.reason.clone();
        if s.sensitive && syncs_to.is_none() && roots.documents_syncs_to.is_some() {
            reason.push_str(
                ". Your Documents folder syncs to the cloud, so this goes to a private folder on this computer instead",
            );
        }
        out.push(OrganizeItem {
            id,
            file_name: s.file_name.clone(),
            category: s.category.clone(),
            destination: format!("{label}/{}", s.destination),
            reason,
            sensitive: s.sensitive,
            syncs_to,
            signals: guardian::signals(&s.path),
        });
    }
    Ok(out)
}

fn folder_label(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Done {
    pub entry_id: i64,
    pub to: Option<PathBuf>,
    pub bytes: u64,
    /// A rule Pip offers to make after this filing, for the user to accept or decline.
    pub proposal: Option<Proposal>,
    /// The destination folder was made for this file.
    pub new_folder: bool,
}

/// The filing root a destination is under (the deepest one if they nest).
fn root_of(roots: &FilingRoots, dest: &Path) -> Option<PathBuf> {
    roots.all().into_iter().filter(|r| dest.starts_with(r)).max_by_key(|r| r.components().count())
}

/// "Finance/Taxes" for a destination under `root`.
fn relative(dest: &Path, root: &Path) -> String {
    dest.strip_prefix(root)
        .map(|p| p.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
        .unwrap_or_default()
}

/// The path of an item from the latest Downloads scan, for a virus check.
pub fn organize_path(db: &Db, id: i64) -> Result<PathBuf> {
    let item = db.item(id, "organize").map_err(db_err)?.ok_or("That item is from an old scan. Scan again first.")?;
    safefs::verify(&item.path, &[item.path.parent().unwrap_or(Path::new("")).to_path_buf()], item.fp)
        .map_err(|e| e.to_string())?;
    Ok(item.path)
}

/// Files one approved item: checks it's the file the scan saw and still
/// directly in `downloads`, moves it without replacing anything, and journals it.
/// `folder` replaces Pip's suggestion with a folder the user picked, inside the
/// same root (Documents, or the private folder for private files).
pub fn file_item(db: &Db, id: i64, folder: Option<&str>, downloads: &Path, roots: &FilingRoots) -> Result<Done> {
    file_item_in(db, id, folder, None, true, downloads, roots)
}

/// Like `file_item`, inside an existing journal batch (so a whole plan can be
/// undone together). `learn` is false for plan steps: folders an AI picked
/// aren't the user's habits.
pub fn file_item_in(
    db: &Db,
    id: i64,
    folder: Option<&str>,
    batch: Option<i64>,
    learn: bool,
    downloads: &Path,
    roots: &FilingRoots,
) -> Result<Done> {
    let item = db
        .item(id, "organize")
        .map_err(db_err)?
        .ok_or("That item is from an old scan. Scan again first.")?;
    if item.path.parent() != Some(downloads) {
        return Err("Pip only files things from your Downloads folder".into());
    }
    let suggested = PathBuf::from(item.destination.as_deref().ok_or("No destination")?);
    let root = root_of(roots, &suggested).ok_or("That destination is outside the folders Pip files into")?;
    let dest = match folder {
        None => suggested.clone(),
        Some(f) => {
            let clean = rules::clean_folder(f).ok_or("Use a folder name inside Documents, like Hobbies/3D prints")?;
            destination_dir(&root, &clean).ok_or("That folder name can't be used")?
        }
    };
    safefs::verify(&item.path, &[downloads.to_path_buf()], item.fp).map_err(|e| e.to_string())?;
    let batch = match batch {
        Some(b) => b,
        None => db.new_batch().map_err(db_err)?,
    };
    let entry = db
        .begin(batch, Op::Move, &item.path, Some(&dest), item.fp)
        .map_err(db_err)?;
    match safefs::move_into(&item.path, &dest, item.fp) {
        Ok(m) => {
            // Journal where it went first, so undo works even if the check below fails.
            db.finish(entry, Some(&m.to)).map_err(db_err)?;
            db.remove_item(id).map_err(db_err)?;
            let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if let Err(e) = safefs::confirm_moved(&item.path, &m.to, &roots.all(), item.fp) {
                return Err(format!(
                    "Pip moved {name} but couldn't confirm it arrived ({e}). Check \"What Pip did\" to undo it."
                ));
            }
            let choice = Choice { ext: rules::ext_of(&name), suggested: relative(&suggested, &root), chosen: relative(&dest, &root) };
            // Learning is a convenience: if it fails, the file was still filed.
            let proposal = learn.then(|| db.add_choice(&choice).ok()).flatten().and_then(|_| {
                let (recent, rules, declined) = (db.choices().ok()?, db.rules().ok()?, db.declined_rules().ok()?);
                rules::propose(&recent, &rules, &declined)
            });
            Ok(Done { entry_id: entry, to: Some(m.to), bytes: item.fp.size, proposal, new_folder: m.new_folder })
        }
        Err(e) => {
            let msg = e.to_string();
            db.fail(entry, &msg).map_err(db_err)?;
            Err(msg)
        }
    }
}

/// Sends one download from the latest Downloads scan to the Trash, after the
/// user asked for it (used for installers they no longer need). Checks it is
/// the file the scan saw and still directly in `downloads`, and journals it
/// so it can be restored from "What Pip did".
pub fn trash_download(db: &Db, id: i64, downloads: &Path) -> Result<Done> {
    let item = db
        .item(id, "organize")
        .map_err(db_err)?
        .ok_or("That item is from an old scan. Scan again first.")?;
    if item.path.parent() != Some(downloads) {
        return Err("Pip only removes things from your Downloads folder".into());
    }
    let roots = [downloads.to_path_buf()];
    safefs::verify(&item.path, &roots, item.fp).map_err(|e| e.to_string())?;
    let batch = db.new_batch().map_err(db_err)?;
    let entry = db.begin(batch, Op::Trash, &item.path, None, item.fp).map_err(db_err)?;
    match safefs::trash(&item.path, &roots, item.fp).and_then(|()| safefs::confirm_trashed(&item.path)) {
        Ok(()) => {
            db.finish(entry, None).map_err(db_err)?;
            db.remove_item(id).map_err(db_err)?;
            Ok(Done { entry_id: entry, to: None, bytes: item.fp.size, proposal: None, new_folder: false })
        }
        Err(e) => {
            let msg = e.to_string();
            db.fail(entry, &msg).map_err(db_err)?;
            Err(msg)
        }
    }
}

// ---------- freeing space ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SpaceFile {
    pub id: i64,
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SpaceGroup {
    pub group: i64,
    pub size: u64,
    /// The first copy is the suggested one to keep.
    pub copies: Vec<SpaceFile>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct SpaceView {
    pub duplicates: Vec<SpaceGroup>,
    pub old_installers: Vec<SpaceFile>,
    pub large_files: Vec<SpaceFile>,
    pub duplicate_bytes: u64,
    pub installer_bytes: u64,
    pub skipped_online_only: usize,
}

/// Saves a storage report as a new scan and returns it with IDs.
pub fn register_storage(db: &Db, r: &Report) -> Result<SpaceView> {
    let scan = db.new_scan("storage").map_err(db_err)?;
    let add = |kind: &str, f: &crate::storage::FileItem, sha: Option<&str>, group: Option<i64>| -> Result<SpaceFile> {
        let id = db
            .add_item(
                scan,
                &NewItem {
                    kind: kind.into(),
                    path: f.path.clone(),
                    fp: f.fp,
                    sha256: sha.map(str::to_string),
                    group,
                    destination: None,
                },
            )
            .map_err(db_err)?;
        Ok(SpaceFile {
            id,
            path: f.path.clone(),
            size: f.size,
        })
    };
    let mut view = SpaceView {
        duplicate_bytes: r.duplicate_bytes,
        installer_bytes: r.installer_bytes,
        skipped_online_only: r.skipped_online_only,
        ..Default::default()
    };
    for (n, g) in r.duplicates.iter().enumerate() {
        let group = n as i64 + 1;
        let copies = g
            .copies
            .iter()
            .map(|c| add("duplicate", c, Some(&g.sha256), Some(group)))
            .collect::<Result<Vec<_>>>()?;
        view.duplicates.push(SpaceGroup {
            group,
            size: g.size,
            copies,
        });
    }
    view.old_installers = r
        .old_installers
        .iter()
        .map(|f| add("installer", f, None, None))
        .collect::<Result<_>>()?;
    view.large_files = r
        .large_files
        .iter()
        .map(|f| add("large", f, None, None))
        .collect::<Result<_>>()?;
    Ok(view)
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct TrashOutcome {
    /// Journal batch of this cleanup (0 if nothing was attempted).
    pub batch: i64,
    pub moved_bytes: u64,
    pub moved: usize,
    /// File name and reason for each item that was left alone.
    pub skipped: Vec<(String, String)>,
}

/// Sends the chosen items to the Trash. Each must come from the latest storage
/// scan and still match it. For duplicates, at least one copy of each group
/// must stay, and the copy that stays is re-checked to still be identical, so
/// the last copy of a file can never be trashed.
pub fn trash_items(db: &Db, ids: &[i64], roots: &[PathBuf]) -> Result<TrashOutcome> {
    trash_items_reporting(db, ids, roots, &mut |_| {})
}

/// What happened to one item, reported as soon as it is known and checked.
#[derive(Debug, Clone, PartialEq)]
pub enum TrashStep {
    Trashed { item: i64, journal_entry: i64 },
    Skipped { item: i64, reason: String },
}

/// Like `trash_items`, calling `on_step` after each item, so Pip can show
/// progress. Steps are only reported as trashed after the check that the file left.
pub fn trash_items_reporting(
    db: &Db,
    ids: &[i64],
    roots: &[PathBuf],
    on_step: &mut dyn FnMut(TrashStep),
) -> Result<TrashOutcome> {
    let chosen: HashSet<i64> = ids.iter().copied().collect();
    let mut items = Vec::new();
    for id in &chosen {
        items.push(
            db.item(*id, "storage")
                .map_err(db_err)?
                .ok_or("Some items are from an old scan. Scan again first.")?,
        );
    }
    items.sort_by_key(|i| i.id);

    // Duplicate groups: check that a verified, identical copy stays behind.
    let mut group_ok: HashMap<i64, std::result::Result<(), String>> = HashMap::new();
    for g in items.iter().filter_map(|i| i.group) {
        if group_ok.contains_key(&g) {
            continue;
        }
        let members = db.group(g).map_err(db_err)?;
        let kept: Vec<_> = members.iter().filter(|m| !chosen.contains(&m.id)).collect();
        let status = if kept.is_empty() {
            Err("Keep at least one copy".to_string())
        } else if kept.iter().any(|k| still_identical(k, roots)) {
            Ok(())
        } else {
            Err("The copy you're keeping changed or is gone, so the others were kept too".to_string())
        };
        group_ok.insert(g, status);
    }

    let batch = db.new_batch().map_err(db_err)?;
    let mut out = TrashOutcome { batch, ..TrashOutcome::default() };
    for item in items {
        let name = item
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(Err(why)) = item.group.and_then(|g| group_ok.get(&g)) {
            on_step(TrashStep::Skipped { item: item.id, reason: why.clone() });
            out.skipped.push((name, why.clone()));
            continue;
        }
        // A duplicate must still have the content the scan hashed.
        if item.sha256.is_some() && !still_identical(&item, roots) {
            on_step(TrashStep::Skipped { item: item.id, reason: "It changed since the scan".into() });
            out.skipped.push((name, "It changed since the scan".into()));
            continue;
        }
        let entry = db.begin(batch, Op::Trash, &item.path, None, item.fp).map_err(db_err)?;
        match safefs::trash(&item.path, roots, item.fp).and_then(|()| safefs::confirm_trashed(&item.path)) {
            Ok(()) => {
                db.finish(entry, None).map_err(db_err)?;
                db.remove_item(item.id).map_err(db_err)?;
                out.moved += 1;
                out.moved_bytes += item.fp.size;
                on_step(TrashStep::Trashed { item: item.id, journal_entry: entry });
            }
            Err(e) => {
                db.fail(entry, &e.to_string()).map_err(db_err)?;
                on_step(TrashStep::Skipped { item: item.id, reason: e.to_string() });
                out.skipped.push((name, e.to_string()));
            }
        }
    }
    Ok(out)
}

fn still_identical(item: &crate::db::Item, roots: &[PathBuf]) -> bool {
    safefs::verify(&item.path, roots, item.fp).is_ok()
        && item
            .sha256
            .as_deref()
            .is_none_or(|h| safefs::sha256(&item.path).is_ok_and(|now| now == h))
}

/// Trashes loose files Tidyelp found itself (old temp files), journaled.
pub fn trash_paths(db: &Db, paths: &[PathBuf], roots: &[PathBuf]) -> Result<TrashOutcome> {
    let batch = db.new_batch().map_err(db_err)?;
    let mut out = TrashOutcome::default();
    for p in paths {
        let Ok(meta) = safefs::regular_file(p) else { continue };
        let fp = safefs::fingerprint(&meta);
        let entry = db.begin(batch, Op::Trash, p, None, fp).map_err(db_err)?;
        match safefs::trash(p, roots, fp).and_then(|()| safefs::confirm_trashed(p)) {
            Ok(()) => {
                db.finish(entry, None).map_err(db_err)?;
                out.moved += 1;
                out.moved_bytes += fp.size;
            }
            // Temp files in use can't be moved; skip them quietly.
            Err(e) => db.fail(entry, &e.to_string()).map_err(db_err)?,
        }
    }
    Ok(out)
}

// ---------- undo ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Undone {
    pub restored_to: Option<PathBuf>,
    /// When Tidyelp can't restore it itself, how the user can.
    pub how_to: Option<String>,
}

/// Same file, allowing for file systems that store modified times coarsely.
fn same_file(a: Fingerprint, b: Fingerprint) -> bool {
    a.size == b.size && (a.mtime_ns - b.mtime_ns).abs() <= 2_000_000_000
}

/// Undoes one journal entry. `roots` are the folders files may be moved
/// back from and to (Downloads, Documents, the private folder).
/// What happened when undoing a whole batch, such as a plan.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct BatchUndone {
    pub undone: usize,
    /// File names that couldn't be put back, with the reason.
    pub failed: Vec<(String, String)>,
}

/// Undoes every completed step of a batch, newest first. Steps that can't be
/// undone (moved or changed since) are listed and the rest still go back.
pub fn undo_batch(db: &Db, batch: i64, roots: &[PathBuf]) -> Result<BatchUndone> {
    let mut out = BatchUndone::default();
    for e in db.batch_entries(batch).map_err(db_err)?.into_iter().filter(|e| e.status == "done") {
        match undo(db, e.id, roots) {
            Ok(_) => out.undone += 1,
            Err(why) => {
                let name = e.src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                out.failed.push((name, why));
            }
        }
    }
    Ok(out)
}

pub fn undo(db: &Db, entry_id: i64, roots: &[PathBuf]) -> Result<Undone> {
    let e = db.entry(entry_id).map_err(db_err)?.ok_or("Nothing to undo")?;
    if e.status != "done" {
        return Err(match e.status.as_str() {
            "undone" => "That was already undone".into(),
            _ => "That action didn't finish, so there's nothing to undo".into(),
        });
    }
    match e.op.as_str() {
        "move" => undo_move(db, &e, roots),
        "trash" => undo_trash(db, &e),
        _ => Err("Tidyelp can't undo that kind of action".into()),
    }
}

fn undo_move(db: &Db, e: &Entry, roots: &[PathBuf]) -> Result<Undone> {
    let dst = e.dst.clone().ok_or("No record of where it went")?;
    let meta = safefs::regular_file(&dst).map_err(|err| match err {
        SafeError::Missing(_) => format!("{} isn't where Pip put it any more", name(&dst)),
        other => other.to_string(),
    })?;
    let now = safefs::fingerprint(&meta);
    if !same_file(now, e.fingerprint()) {
        return Err(format!(
            "{} was changed after Pip moved it, so Pip won't move it back",
            name(&dst)
        ));
    }
    if !safefs::within(&dst, roots) || e.src.parent().is_none_or(|p| !roots.iter().any(|r| p.starts_with(r))) {
        return Err("That file is outside the folders Pip looks after".into());
    }
    let back_dir = e.src.parent().ok_or("No original folder")?;
    let batch = db.new_batch().map_err(db_err)?;
    let entry = db.begin(batch, Op::Move, &dst, Some(back_dir), now).map_err(db_err)?;
    match safefs::move_into(&dst, back_dir, now) {
        Ok(m) => {
            db.finish(entry, Some(&m.to)).map_err(db_err)?;
            db.note(entry, "Put back (undo)").map_err(db_err)?;
            db.mark_undone(e.id, None).map_err(db_err)?;
            Ok(Undone {
                restored_to: Some(m.to),
                how_to: None,
            })
        }
        Err(err) => {
            db.fail(entry, &err.to_string()).map_err(db_err)?;
            Err(err.to_string())
        }
    }
}

#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
fn undo_trash(db: &Db, e: &Entry) -> Result<Undone> {
    use trash::os_limited::{list, restore_all};
    let items = list().map_err(|err| err.to_string())?;
    let found = items
        .into_iter()
        .filter(|t| t.original_path() == e.src && t.time_deleted >= e.created_at - 120)
        .max_by_key(|t| t.time_deleted);
    let Some(item) = found else {
        return Err(format!(
            "{} isn't in the Trash any more. It may have been emptied.",
            name(&e.src)
        ));
    };
    match restore_all([item]) {
        Ok(()) => {
            db.mark_undone(e.id, None).map_err(db_err)?;
            Ok(Undone {
                restored_to: Some(e.src.clone()),
                how_to: None,
            })
        }
        Err(trash::Error::RestoreCollision { .. }) => Err(format!(
            "There's already a file called {} in that folder. Rename it, then try again.",
            name(&e.src)
        )),
        Err(err) => Err(err.to_string()),
    }
}

#[cfg(target_os = "macos")]
fn undo_trash(_db: &Db, e: &Entry) -> Result<Undone> {
    // macOS has no public way for apps to restore from the Trash.
    Ok(Undone {
        restored_to: None,
        how_to: Some(format!(
            "Open the Trash in the Dock, find {}, and choose Put Back.",
            name(&e.src)
        )),
    })
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

// ---------- crash recovery ----------

/// Settles journal entries left "pending" by a crash or power cut.
/// Returns how many were fixed.
pub fn recover(db: &Db) -> Result<usize> {
    let pending = db.pending().map_err(db_err)?;
    for e in &pending {
        match e.op.as_str() {
            "move" => recover_move(db, e)?,
            _ => {
                // A trash either happened (file gone) or didn't.
                if fs::symlink_metadata(&e.src).is_err() {
                    db.finish(e.id, None).map_err(db_err)?;
                } else {
                    db.fail(e.id, "Interrupted before it finished; the file wasn't touched")
                        .map_err(db_err)?;
                }
            }
        }
    }
    Ok(pending.len())
}

fn recover_move(db: &Db, e: &Entry) -> Result<()> {
    let dir = e.dst.clone();
    // Remove partial copies from an interrupted cross-drive move.
    if let Some(dir) = &dir
        && let Ok(list) = fs::read_dir(dir)
    {
        for f in list.flatten() {
            if f.file_name().to_string_lossy().starts_with(".tidyelp-partial-") {
                let _ = fs::remove_file(f.path());
            }
        }
    }
    let src_exists = safefs::regular_file(&e.src).is_ok();
    let landed = dir.as_ref().and_then(|d| find_landed(d, &e.src, e.fingerprint()));
    match (src_exists, landed) {
        (true, Some(extra)) if same_inode(&e.src, &extra) => {
            // Crashed between linking the new name and removing the old one.
            // Both names are the same file; finish the move.
            fs::remove_file(&e.src).map_err(|err| err.to_string())?;
            db.finish(e.id, Some(&extra)).map_err(db_err)
        }
        (true, _) => db
            .fail(e.id, "Interrupted before it finished; the file is still where it was")
            .map_err(db_err),
        (false, Some(to)) => db.finish(e.id, Some(&to)).map_err(db_err),
        (false, None) => db
            .fail(e.id, "Interrupted; check the destination folder")
            .map_err(db_err),
    }
}

/// A file in `dir` named like `src` (or "name (n).ext") that matches `fp`.
fn find_landed(dir: &Path, src: &Path, fp: Fingerprint) -> Option<PathBuf> {
    let stem = src.file_stem()?.to_string_lossy().into_owned();
    fs::read_dir(dir).ok()?.flatten().map(|f| f.path()).find(|p| {
        p.file_stem().is_some_and(|s| s.to_string_lossy().starts_with(&stem))
            && safefs::regular_file(p).is_ok_and(|m| same_file(safefs::fingerprint(&m), fp))
    })
}

#[cfg(unix)]
fn same_inode(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}
#[cfg(not(unix))]
fn same_inode(_: &Path, _: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organizer;
    use std::time::Duration;

    struct Setup {
        _tmp: tempfile::TempDir,
        downloads: PathBuf,
        roots: FilingRoots,
        db: Db,
    }

    fn setup() -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let downloads = tmp.path().join("Downloads");
        let documents = tmp.path().join("Documents");
        fs::create_dir_all(&downloads).unwrap();
        fs::create_dir_all(&documents).unwrap();
        let roots = FilingRoots {
            documents,
            documents_syncs_to: None,
            private: Some(tmp.path().join("Private")),
        };
        Setup {
            _tmp: tmp,
            downloads,
            roots,
            db: Db::in_memory().unwrap(),
        }
    }

    fn all_roots(s: &Setup) -> Vec<PathBuf> {
        let mut r = s.roots.all();
        r.push(s.downloads.clone());
        r
    }

    #[test]
    fn files_and_undoes_after_restart() {
        let s = setup();
        fs::write(s.downloads.join("W2_2026.pdf"), "tax").unwrap();
        let found = organizer::scan(&s.downloads, &[]).unwrap();
        let items = register_organize(&s.db, &found, &s.roots).unwrap();
        assert_eq!(items[0].destination, "Documents/Finance/Taxes");
        let done = file_item(&s.db, items[0].id, None, &s.downloads, &s.roots).unwrap();
        let to = done.to.unwrap();
        assert!(to.ends_with("Documents/Finance/Taxes/W2_2026.pdf"));
        // The same ID can't be used twice.
        assert!(file_item(&s.db, items[0].id, None, &s.downloads, &s.roots).is_err());

        // "Restart": undo by journal ID only.
        let entry = s.db.last_undoable_move().unwrap().unwrap();
        let undone = undo(&s.db, entry.id, &all_roots(&s)).unwrap();
        assert_eq!(undone.restored_to.unwrap(), s.downloads.join("W2_2026.pdf"));
        assert!(!to.exists());
        assert!(undo(&s.db, entry.id, &all_roots(&s)).is_err(), "can't undo twice");
    }

    #[test]
    fn user_can_pick_another_folder_and_pip_offers_a_rule() {
        let s = setup();
        for name in ["a.stl", "b.stl"] {
            fs::write(s.downloads.join(name), name).unwrap();
        }
        let items = register_organize(&s.db, &organizer::scan(&s.downloads, &[]).unwrap(), &s.roots).unwrap();
        assert_eq!(items[0].destination, "Documents/Other");
        let first = file_item(&s.db, items[0].id, Some("Hobbies/3D prints"), &s.downloads, &s.roots).unwrap();
        assert!(first.to.unwrap().ends_with("Documents/Hobbies/3D prints/a.stl"));
        assert_eq!(first.proposal, None, "one choice isn't a habit");
        let second = file_item(&s.db, items[1].id, Some("Hobbies/3D prints"), &s.downloads, &s.roots).unwrap();
        let p = second.proposal.unwrap();
        assert_eq!((p.value.as_str(), p.folder.as_str()), ("stl", "Hobbies/3D prints"));
        assert!(s.db.rules().unwrap().is_empty(), "no rule until the user accepts");
    }

    #[test]
    fn a_whole_batch_can_be_undone_and_plan_steps_teach_nothing() {
        let s = setup();
        for name in ["a.stl", "b.stl", "c.txt"] {
            fs::write(s.downloads.join(name), name).unwrap();
        }
        let items = register_organize(&s.db, &organizer::scan(&s.downloads, &[]).unwrap(), &s.roots).unwrap();
        let batch = s.db.new_batch().unwrap();
        for it in &items {
            let done = file_item_in(&s.db, it.id, Some("Plan/Out"), Some(batch), false, &s.downloads, &s.roots).unwrap();
            assert_eq!(done.proposal, None);
        }
        assert!(s.db.choices().unwrap().is_empty(), "plan steps aren't the user's habits");
        assert_eq!(s.db.batch_entries(batch).unwrap().len(), 3);
        let out = undo_batch(&s.db, batch, &all_roots(&s)).unwrap();
        assert_eq!((out.undone, out.failed.len()), (3, 0));
        for name in ["a.stl", "b.stl", "c.txt"] {
            assert!(s.downloads.join(name).exists(), "{name} is back");
        }
    }

    #[test]
    fn an_installer_can_go_to_the_trash_and_be_journaled() {
        let s = setup();
        fs::write(s.downloads.join("setup.exe"), "MZ installer").unwrap();
        fs::write(s.downloads.join("keep.txt"), "x").unwrap();
        let items = register_organize(&s.db, &organizer::scan(&s.downloads, &[]).unwrap(), &s.roots).unwrap();
        let exe = items.iter().find(|i| i.file_name == "setup.exe").unwrap();
        let done = trash_download(&s.db, exe.id, &s.downloads).unwrap();
        assert!(!s.downloads.join("setup.exe").exists());
        assert!(s.downloads.join("keep.txt").exists());
        let h = s.db.history(10).unwrap();
        assert_eq!((h.len(), h[0].id, h[0].op.as_str()), (1, done.entry_id, "trash"));
        // The same scan ID can't be used twice.
        assert!(trash_download(&s.db, exe.id, &s.downloads).is_err());
    }

    #[test]
    fn trashing_refuses_changed_files() {
        let s = setup();
        let p = s.downloads.join("setup.exe");
        fs::write(&p, "one").unwrap();
        let items = register_organize(&s.db, &organizer::scan(&s.downloads, &[]).unwrap(), &s.roots).unwrap();
        fs::write(&p, "something else entirely").unwrap();
        assert!(trash_download(&s.db, items[0].id, &s.downloads).is_err());
        assert!(p.exists());
    }

    #[test]
    fn picked_folders_cannot_escape_documents() {
        let s = setup();
        fs::write(s.downloads.join("a.txt"), "x").unwrap();
        let items = register_organize(&s.db, &organizer::scan(&s.downloads, &[]).unwrap(), &s.roots).unwrap();
        for bad in ["../Desktop", "a/../../b", ".ssh", "C:\\Windows"] {
            assert!(file_item(&s.db, items[0].id, Some(bad), &s.downloads, &s.roots).is_err(), "{bad}");
        }
        assert!(s.downloads.join("a.txt").exists());
        assert!(s.db.history(10).unwrap().is_empty());
    }

    #[test]
    fn refuses_files_changed_since_the_scan() {
        let s = setup();
        let p = s.downloads.join("notes.txt");
        fs::write(&p, "one").unwrap();
        let items = register_organize(&s.db, &organizer::scan(&s.downloads, &[]).unwrap(), &s.roots).unwrap();
        fs::write(&p, "something else").unwrap();
        let err = file_item(&s.db, items[0].id, None, &s.downloads, &s.roots).unwrap_err();
        assert!(err.contains("changed"), "{err}");
        assert!(p.exists());
        assert!(s.db.history(10).unwrap().is_empty(), "refused before anything happened");
    }

    #[test]
    fn private_files_skip_a_synced_documents_folder() {
        let mut s = setup();
        s.roots.documents_syncs_to = Some("OneDrive".into());
        fs::write(s.downloads.join("scan.txt"), "SSN 123-45-6789").unwrap();
        fs::write(s.downloads.join("photo.jpg"), "x").unwrap();
        let items = register_organize(&s.db, &organizer::scan(&s.downloads, &[]).unwrap(), &s.roots).unwrap();
        let private = items.iter().find(|i| i.sensitive).unwrap();
        assert_eq!(private.destination, "Private/Personal/Government IDs");
        assert_eq!(private.syncs_to, None);
        let photo = items.iter().find(|i| !i.sensitive).unwrap();
        assert_eq!(photo.syncs_to.as_deref(), Some("OneDrive"));
    }

    #[test]
    fn destinations_cannot_escape() {
        let root = Path::new("/r");
        assert!(destination_dir(root, "Finance/Taxes").is_some());
        assert!(destination_dir(root, "../outside").is_none());
        assert!(destination_dir(root, "a//b").is_none());
    }

    #[test]
    fn never_trashes_the_last_copy() {
        let s = setup();
        fs::write(s.downloads.join("a.jpg"), "same").unwrap();
        fs::write(s.roots.documents.join("a.jpg"), "same").unwrap();
        let roots = all_roots(&s);
        let r = crate::storage::analyze(&roots, Some(&s.downloads), Duration::ZERO, u64::MAX);
        let view = register_storage(&s.db, &r).unwrap();
        let ids: Vec<i64> = view.duplicates[0].copies.iter().map(|c| c.id).collect();
        let out = trash_items(&s.db, &ids, &roots).unwrap();
        assert_eq!(out.moved, 0);
        assert_eq!(out.skipped.len(), 2);
        assert!(s.downloads.join("a.jpg").exists() && s.roots.documents.join("a.jpg").exists());
    }

    #[test]
    fn reports_every_item_with_its_id() {
        let s = setup();
        fs::write(s.downloads.join("a.jpg"), "same").unwrap();
        fs::write(s.roots.documents.join("a.jpg"), "same").unwrap();
        let roots = all_roots(&s);
        let r = crate::storage::analyze(&roots, Some(&s.downloads), Duration::ZERO, u64::MAX);
        let view = register_storage(&s.db, &r).unwrap();
        let ids: Vec<i64> = view.duplicates[0].copies.iter().map(|c| c.id).collect();
        let mut steps = Vec::new();
        let out = trash_items_reporting(&s.db, &ids, &roots, &mut |st| steps.push(st)).unwrap();
        assert!(out.batch > 0);
        let mut reported: Vec<i64> = steps
            .iter()
            .map(|st| match st {
                TrashStep::Skipped { item, .. } => *item,
                TrashStep::Trashed { .. } => panic!("the last copy must never be reported as trashed"),
            })
            .collect();
        reported.sort();
        let mut want = ids.clone();
        want.sort();
        assert_eq!(reported, want);
    }

    #[test]
    fn keeps_duplicates_when_the_kept_copy_changed() {
        let s = setup();
        fs::write(s.downloads.join("a.jpg"), "same").unwrap();
        fs::write(s.roots.documents.join("a.jpg"), "same").unwrap();
        let roots = all_roots(&s);
        let r = crate::storage::analyze(&roots, Some(&s.downloads), Duration::ZERO, u64::MAX);
        let view = register_storage(&s.db, &r).unwrap();
        let keep = &view.duplicates[0].copies[0];
        let extra = &view.duplicates[0].copies[1];
        assert!(keep.path.starts_with(&s.roots.documents), "keeps the filed copy");
        fs::write(&keep.path, "edited!").unwrap();
        let out = trash_items(&s.db, &[extra.id], &roots).unwrap();
        assert_eq!(out.moved, 0);
        assert!(extra.path.exists());
    }

    #[test]
    fn old_scan_ids_are_refused() {
        let s = setup();
        let roots = all_roots(&s);
        fs::write(s.downloads.join("setup.exe"), "x").unwrap();
        let v1 = register_storage(
            &s.db,
            &crate::storage::analyze(&roots, Some(&s.downloads), Duration::ZERO, u64::MAX),
        )
        .unwrap();
        let _v2 = register_storage(
            &s.db,
            &crate::storage::analyze(&roots, Some(&s.downloads), Duration::ZERO, u64::MAX),
        )
        .unwrap();
        assert!(trash_items(&s.db, &[v1.old_installers[0].id], &roots).is_err());
        assert!(trash_items(&s.db, &[9999], &roots).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn recovers_an_interrupted_move() {
        let s = setup();
        let dir = s.roots.documents.join("Pictures");
        fs::create_dir_all(&dir).unwrap();
        let src = s.downloads.join("p.jpg");
        fs::write(&src, "pic").unwrap();
        let fp = safefs::fingerprint(&fs::metadata(&src).unwrap());
        // Simulate a crash after link() but before removing the old name.
        let id = s.db.begin(1, Op::Move, &src, Some(&dir), fp).unwrap();
        fs::hard_link(&src, dir.join("p.jpg")).unwrap();
        fs::write(dir.join(".tidyelp-partial-1-0"), "junk").unwrap();
        assert_eq!(recover(&s.db).unwrap(), 1);
        let e = s.db.entry(id).unwrap().unwrap();
        assert_eq!(e.status, "done");
        assert!(!src.exists());
        assert!(dir.join("p.jpg").exists());
        assert!(!dir.join(".tidyelp-partial-1-0").exists());
    }
}
