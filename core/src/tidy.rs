//! The daily tidy: once a day Pip prepares one list of safe cleanups (old
//! installers, extra copies of the same file, old temporary files) that the
//! user approves with one tap. Everything goes to the Trash, never deleted.
//!
//! Old installers are the one kind that can graduate: after the user approved
//! tidies with installers in them 3 times over at least 14 days, Pip offers to
//! move installers older than 30 days to the Trash on its own. That still goes
//! through `policy::decide` (level, pause, daily limit) and can be undone.

use crate::actions::{self, SpaceView, TrashOutcome};
use crate::activity::{self, Activity, Actor, Kind};
use crate::db::Db;
use crate::jobs::Job;
use crate::policy::{self, Decision, Facts, Level};
use serde::Serialize;
use std::path::PathBuf;

const DAY: i64 = 24 * 3600;
pub const OFFER_AFTER_YES: u32 = 3;
pub const OFFER_AFTER_DAYS: i64 = 14;
pub const QUIET_DAYS: i64 = 30;

const YES_PREF: &str = "tidy.installer_yes";
const FIRST_PREF: &str = "tidy.installer_first";
const QUIET_PREF: &str = "tidy.installer_quiet_until";
pub const JOB_PREF: &str = "job.trash-old-installers";

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Bundle {
    pub made_at: i64,
    /// Storage-scan IDs: only these can be approved.
    pub installer_ids: Vec<i64>,
    pub copy_ids: Vec<i64>,
    pub installer_bytes: u64,
    pub copy_bytes: u64,
    pub temp_files: usize,
    pub temp_bytes: u64,
}

impl Bundle {
    pub fn total_bytes(&self) -> u64 {
        self.installer_bytes + self.copy_bytes + self.temp_bytes
    }

    pub fn is_empty(&self) -> bool {
        self.installer_ids.is_empty() && self.copy_ids.is_empty() && self.temp_files == 0
    }

    /// "3 old installers (1.2 GB), 12 extra copies (300 MB) and old temporary files (1.1 GB)".
    pub fn words(&self) -> String {
        let mut parts = Vec::new();
        let n = |k: usize, one: &str, many: &str| if k == 1 { format!("1 {one}") } else { format!("{k} {many}") };
        if !self.installer_ids.is_empty() {
            parts.push(format!("{} ({})", n(self.installer_ids.len(), "old installer", "old installers"), size(self.installer_bytes)));
        }
        if !self.copy_ids.is_empty() {
            parts.push(format!("{} ({})", n(self.copy_ids.len(), "extra copy", "extra copies"), size(self.copy_bytes)));
        }
        if self.temp_files > 0 {
            parts.push(format!("old temporary files ({})", size(self.temp_bytes)));
        }
        match parts.len() {
            0 => "nothing".into(),
            1 => parts.remove(0),
            _ => {
                let last = parts.pop().unwrap_or_default();
                format!("{} and {last}", parts.join(", "))
            }
        }
    }
}

pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{:.0} MB", mb.max(1.0)) }
}

/// The free space Pip aims to keep: 15% of the disk or 20 GB, whichever is smaller.
pub fn free_space_target(total_gb: f64) -> f64 {
    (total_gb * 0.15).min(20.0)
}

/// A sentence about free space when it matters: below Pip's target, or a
/// forecast of the disk filling within 30 days. None when all is well.
pub fn space_note(total_gb: f64, free_gb: f64, tidy_bytes: u64, days_left: Option<u32>) -> Option<String> {
    let target = free_space_target(total_gb);
    let tidy_gb = tidy_bytes as f64 / 1_073_741_824.0;
    let below = free_gb < target;
    let soon = days_left.filter(|d| *d <= 30);
    if !below && soon.is_none() {
        return None;
    }
    let mut s = if below {
        format!("Free space is {free_gb:.1} GB, under the {target:.0} GB Pip aims to keep.")
    } else {
        format!("At this rate the disk fills in about {} days.", soon.unwrap_or(0))
    };
    if tidy_gb >= 0.1 {
        s.push_str(&format!(" Today's tidy frees {tidy_gb:.1} GB."));
    }
    Some(s)
}

/// Builds today's tidy from a fresh storage scan: every installer older than
/// 30 days, and every copy of a duplicate except the suggested one to keep.
/// Large files are never in it: only the user decides about those.
pub fn build(view: &SpaceView, temp: (usize, u64), now: i64) -> Bundle {
    let mut b = Bundle { made_at: now, temp_files: temp.0, temp_bytes: temp.1, ..Default::default() };
    for f in &view.old_installers {
        b.installer_ids.push(f.id);
        b.installer_bytes += f.size;
    }
    for g in &view.duplicates {
        for c in g.copies.iter().skip(1) {
            // An installer that is also a duplicate is counted once.
            if !b.installer_ids.contains(&c.id) {
                b.copy_ids.push(c.id);
                b.copy_bytes += c.size;
            }
        }
    }
    b
}

fn pref_i64(db: &Db, key: &str) -> i64 {
    db.pref(key).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// The user approved a tidy. Counts toward the installer offer if it had installers.
pub fn note_approved(db: &Db, had_installers: bool, now: i64) -> Result<(), String> {
    if !had_installers {
        return Ok(());
    }
    let e = |e: rusqlite::Error| e.to_string();
    let yes = pref_i64(db, YES_PREF) + 1;
    db.set_pref(YES_PREF, Some(&yes.to_string())).map_err(e)?;
    if pref_i64(db, FIRST_PREF) == 0 {
        db.set_pref(FIRST_PREF, Some(&now.to_string())).map_err(e)?;
    }
    Ok(())
}

pub fn installers_auto(db: &Db) -> bool {
    db.pref(JOB_PREF).ok().flatten().as_deref() == Some("auto")
}

/// The offer to trash old installers on their own, if it's due.
pub fn installer_offer(db: &Db, level: Level, now: i64) -> Option<String> {
    if level == Level::HandsOn || installers_auto(db) || pref_i64(db, QUIET_PREF) > now {
        return None;
    }
    let yes = pref_i64(db, YES_PREF);
    let first = pref_i64(db, FIRST_PREF);
    if yes < OFFER_AFTER_YES as i64 || first == 0 || now - first < OFFER_AFTER_DAYS * DAY {
        return None;
    }
    Some(format!(
        "You've approved removing old installers {yes} times. Want Pip to move installers older than 30 days to the Trash on its own? You can undo each one."
    ))
}

/// Answers the installer offer, or switches the job off again (`yes` false).
pub fn set_installers_auto(db: &Db, yes: bool, now: i64) -> Result<(), String> {
    let e = |e: rusqlite::Error| e.to_string();
    if yes {
        db.set_pref(JOB_PREF, Some("auto")).map_err(e)?;
    } else {
        db.set_pref(JOB_PREF, None).map_err(e)?;
        db.set_pref(YES_PREF, None).map_err(e)?;
        db.set_pref(FIRST_PREF, None).map_err(e)?;
        db.set_pref(QUIET_PREF, Some(&(now + QUIET_DAYS * DAY).to_string())).map_err(e)?;
    }
    let words = if yes {
        "You let Pip move installers older than 30 days to the Trash on its own"
    } else {
        "Pip will ask before moving old installers to the Trash"
    };
    activity::record(db, Activity::new(if yes { Kind::Did } else { Kind::Declined }, Actor::You, "permission", words).at(now))?;
    Ok(())
}

/// If the user let Pip do it, moves today's old installers to the Trash on
/// its own, within the daily limit. Returns what moved, or None if the
/// policy said no (with the reason logged when it's worth saying).
pub fn run_auto_installers(db: &Db, b: &Bundle, roots: &[PathBuf], now: i64) -> Result<Option<TrashOutcome>, String> {
    if b.installer_ids.is_empty() {
        return Ok(None);
    }
    let left = crate::autopilot::left_today(db, now);
    let facts = Facts {
        level: policy::level(db),
        paused: crate::autopilot::paused(db, now),
        standing_yes: installers_auto(db),
        left_today: left,
        private: false,
        // Installers always carry a "program" sign; moving one to the Trash is the safe direction.
        flagged: false,
    };
    match policy::decide(Job::TrashOldInstallers, facts) {
        Decision::Do => {}
        Decision::Hold(r) if facts.standing_yes => {
            let words = format!("Left {} old installers for you: {}", b.installer_ids.len(), r.words());
            activity::record(db, Activity::new(Kind::Held, Actor::Pip, Job::TrashOldInstallers.name(), words).at(now))?;
            return Ok(None);
        }
        _ => return Ok(None),
    }
    let ids: Vec<i64> = b.installer_ids.iter().copied().take(left).collect();
    let out = actions::trash_items(db, &ids, roots)?;
    if out.moved > 0 {
        db.set_batch_source(out.batch, crate::autopilot::SOURCE).map_err(|e| e.to_string())?;
        let words = format!(
            "Moved {} old installer{} ({}) to the Trash on its own",
            out.moved,
            if out.moved == 1 { "" } else { "s" },
            size(out.moved_bytes)
        );
        let a = Activity::new(Kind::Did, Actor::Pip, Job::TrashOldInstallers.name(), words)
            .files(out.moved, out.moved_bytes)
            .batch(Some(out.batch))
            .at(now);
        activity::record(db, a)?;
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{SpaceFile, SpaceGroup};

    fn f(id: i64, size: u64) -> SpaceFile {
        SpaceFile { id, path: PathBuf::from(format!("/f{id}")), size }
    }

    #[test]
    fn bundle_keeps_one_copy_and_skips_large_files() {
        let view = SpaceView {
            duplicates: vec![SpaceGroup { group: 1, size: 10, copies: vec![f(1, 10), f(2, 10), f(3, 10)] }],
            old_installers: vec![f(4, 100), f(3, 10)],
            large_files: vec![f(5, 5_000)],
            ..Default::default()
        };
        let b = build(&view, (2, 50), 9);
        assert_eq!(b.installer_ids, [4, 3]);
        assert_eq!(b.copy_ids, [2], "copy 1 is kept, copy 3 is already an installer");
        assert_eq!(b.total_bytes(), 100 + 10 + 10 + 50);
        assert!(!b.copy_ids.contains(&5) && !b.installer_ids.contains(&5));
        assert_eq!(b.words(), "2 old installers (1 MB), 1 extra copy (1 MB) and old temporary files (1 MB)");
        assert!(build(&SpaceView::default(), (0, 0), 0).is_empty());
    }

    #[test]
    fn space_note_only_when_it_matters() {
        assert_eq!(free_space_target(500.0), 20.0);
        assert_eq!(free_space_target(100.0), 15.0);
        assert_eq!(space_note(500.0, 100.0, 0, None), None);
        assert_eq!(space_note(500.0, 100.0, 0, Some(90)), None);
        let low = space_note(100.0, 9.5, 2 * 1_073_741_824, None).unwrap();
        assert_eq!(low, "Free space is 9.5 GB, under the 15 GB Pip aims to keep. Today's tidy frees 2.0 GB.");
        assert!(space_note(500.0, 100.0, 0, Some(12)).unwrap().contains("12 days"));
    }

    #[test]
    fn installer_offer_needs_three_yes_over_two_weeks() {
        let db = Db::in_memory().unwrap();
        for day in 1..4 {
            note_approved(&db, true, day * DAY).unwrap();
        }
        note_approved(&db, false, 3 * DAY).unwrap();
        assert!(installer_offer(&db, Level::Helper, 14 * DAY).is_none(), "not two weeks yet");
        assert!(installer_offer(&db, Level::Helper, 15 * DAY).unwrap().contains("3 times"));
        assert!(installer_offer(&db, Level::HandsOn, 15 * DAY).is_none());
        set_installers_auto(&db, false, 15 * DAY).unwrap();
        assert!(installer_offer(&db, Level::Helper, 16 * DAY).is_none(), "quiet after no");
        set_installers_auto(&db, true, 15 * DAY).unwrap();
        assert!(installers_auto(&db));
        assert!(installer_offer(&db, Level::Helper, 60 * DAY).is_none(), "already on");
    }

    #[test]
    fn auto_installers_need_the_users_yes_and_respect_pause() {
        let db = Db::in_memory().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("old-setup.dmg");
        std::fs::write(&file, b"installer").unwrap();
        let report = crate::storage::Report {
            old_installers: vec![crate::storage::FileItem {
                path: file.clone(),
                size: 9,
                fp: crate::safefs::fingerprint(&std::fs::metadata(&file).unwrap()),
            }],
            ..Default::default()
        };
        let view = actions::register_storage(&db, &report).unwrap();
        let b = build(&view, (0, 0), 0);
        let roots = [tmp.path().to_path_buf()];
        assert!(run_auto_installers(&db, &b, &roots, crate::db::now()).unwrap().is_none(), "no yes yet");
        assert!(file.exists());
        set_installers_auto(&db, true, 0).unwrap();
        policy::set_pause(&db, policy::Pause::UntilResumed).unwrap();
        assert!(run_auto_installers(&db, &b, &roots, crate::db::now()).unwrap().is_none(), "paused");
        assert_eq!(db.activities(1).unwrap()[0].kind, Kind::Held);
        policy::set_pause(&db, policy::Pause::Running).unwrap();
        let out = run_auto_installers(&db, &b, &roots, crate::db::now()).unwrap().unwrap();
        assert_eq!(out.moved, 1, "{out:?}");
        assert!(!file.exists());
        let log = activity::recent(&db, 5, crate::db::now()).unwrap();
        assert_eq!(log[0].entry.actor, Actor::Pip);
        assert!(log[0].undoable);
    }
}
