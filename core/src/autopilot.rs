//! Autopilot: Pip files a new download on its own, but only when the user
//! has turned Autopilot on for the rule that matches it. Everything else
//! still waits for the user.
//!
//! The limits, all checked again at the moment of the move:
//! - only a rule the user switched to "do this automatically" (off by default);
//! - never private files, programs, scripts, installers, macro files, or
//!   anything with a Download Guardian warning sign;
//! - only plain files at the top of Downloads (no folders, so no app or code
//!   projects), never cloud placeholders, and only into Documents;
//! - Pip waits a minute after a download settles, so the user sees it first;
//! - at most `DAILY_LIMIT` moves in any 24 hours, and a pause switch;
//! - every move goes through the same journaled, verified path as a manual
//!   one, is marked "autopilot" in history, and can be undone.

use crate::actions::{self, Done, FilingRoots};
use crate::activity::{self, Activity, Actor, Kind};
use crate::jobs::Job;
use crate::policy::{self, Decision, Facts, Level, Reason};
use crate::db::Db;
use crate::guardian::{self, Signal};
use crate::organizer::{self, Suggestion};
use crate::rules::{self, Rule};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Seconds Pip waits after a download is ready before filing it.
pub const WAIT_SECS: i64 = 60;
/// Most moves Autopilot makes in any 24 hours.
pub const DAILY_LIMIT: usize = policy::DAILY_LIMIT;
/// The journal's name for moves Autopilot made.
pub const SOURCE: &str = "autopilot";
/// The pref that pauses Autopilot ("1" = paused).
pub const PAUSED_PREF: &str = policy::PAUSE_PREF;

/// Why Autopilot left a file for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Hold {
    /// No rule matches, or the matching rule isn't set to automatic.
    NotAutomatic,
    /// Looks like a private document.
    Private,
    /// Has a Download Guardian warning sign (programs, scripts, macros, disguised files).
    WarningSigns,
    /// Paused by the user.
    Paused,
    /// Reached the daily limit.
    DailyLimit,
    /// Not a plain file at the top of Downloads any more.
    NotInDownloads,
    /// The user undid Autopilot's move of this file, so it stays where they put it.
    UndoneBefore,
    /// The user chose the Hands-on level: Pip asks first.
    HandsOn,
}

/// The user's settings that apply to every file: level, pause, today's room.
#[derive(Debug, Clone, Copy)]
pub struct Gate {
    pub level: Level,
    pub paused: bool,
    pub left_today: usize,
}

impl Gate {
    pub fn read(db: &Db, now: i64) -> Gate {
        Gate { level: policy::level(db), paused: paused(db, now), left_today: left_today(db, now) }
    }
}

fn hold_for(r: Reason) -> Hold {
    match r {
        Reason::Private => Hold::Private,
        Reason::WarningSigns => Hold::WarningSigns,
        Reason::AlwaysAsks | Reason::NoStandingYes => Hold::NotAutomatic,
        Reason::HandsOn => Hold::HandsOn,
        Reason::Paused => Hold::Paused,
        Reason::DailyLimit => Hold::DailyLimit,
    }
}

/// The rule that may file this file on its own: set to automatic, and the
/// one that decided its destination inside Documents.
fn automatic_rule<'a>(s: &Suggestion, rules: &'a [Rule]) -> Option<&'a Rule> {
    let rule = rules::matching(rules, &s.file_name).filter(|r| r.auto)?;
    (rules::clean_folder(&rule.folder).as_deref() == Some(s.destination.as_str())).then_some(rule)
}

/// Decides whether one file may be filed automatically, and by which rule.
/// Pure: the caller supplies what it found out about the file and the gate.
/// The answer comes from `policy::decide`, the one place that rules on autonomy.
pub fn decide<'a>(s: &Suggestion, rules: &'a [Rule], signals: &[Signal], gate: Gate) -> Result<&'a Rule, Hold> {
    let rule = automatic_rule(s, rules);
    let facts = Facts {
        level: gate.level,
        paused: gate.paused,
        standing_yes: rule.is_some(),
        left_today: gate.left_today,
        private: s.sensitive,
        flagged: !signals.is_empty(),
    };
    match policy::decide(Job::FileByRule, facts) {
        Decision::Do => rule.ok_or(Hold::NotAutomatic),
        Decision::Ask(r) | Decision::Hold(r) => Err(hold_for(r)),
    }
}

/// Downloads waiting out their minute before Autopilot files them.
#[derive(Debug, Default)]
pub struct Queue {
    due: BTreeMap<PathBuf, i64>,
}

impl Queue {
    /// Adds files that just became ready, to be filed `WAIT_SECS` from `now`.
    pub fn add(&mut self, paths: &[PathBuf], now: i64) {
        for p in paths {
            self.due.entry(p.clone()).or_insert(now + WAIT_SECS);
        }
    }

    /// Takes out the files whose minute is up.
    pub fn take_due(&mut self, now: i64) -> Vec<PathBuf> {
        let ready: Vec<PathBuf> = self.due.iter().filter(|(_, t)| **t <= now).map(|(p, _)| p.clone()).collect();
        for p in &ready {
            self.due.remove(p);
        }
        ready
    }

    pub fn waiting(&self) -> Vec<(PathBuf, i64)> {
        self.due.iter().map(|(p, t)| (p.clone(), *t)).collect()
    }

    pub fn clear(&mut self) {
        self.due.clear();
    }
}

/// True if the user undid an Autopilot move of this file before.
pub fn was_undone(db: &Db, path: &Path) -> bool {
    db.undone_by_user(SOURCE, path).unwrap_or(true)
}

pub fn paused(db: &Db, now: i64) -> bool {
    policy::pause(db, now) != policy::Pause::Running
}

/// Moves Autopilot may still make in the 24 hours up to `now`.
pub fn left_today(db: &Db, now: i64) -> usize {
    let used = db.moves_by_since(SOURCE, now - 24 * 3600).unwrap_or(DAILY_LIMIT);
    DAILY_LIMIT.saturating_sub(used)
}

/// What Autopilot did with one file.
#[derive(Debug, Clone, Serialize)]
pub struct Filed {
    pub file_name: String,
    /// Shown to the user, e.g. "Documents/Music".
    pub destination: String,
    pub rule_id: i64,
    pub item: i64,
    pub batch: i64,
    pub done: Done,
}

/// The job's name in the activity log.
pub const JOB: &str = "file-by-rule";

impl Hold {
    /// Why the file was left, in the user's words.
    pub fn reason(self) -> &'static str {
        match self {
            Hold::NotAutomatic => "its rule isn't set to automatic any more",
            Hold::Private => "Pip never moves private documents on its own",
            Hold::WarningSigns => "it has a warning sign (a program, script or disguised file)",
            Hold::Paused => "Pip is paused",
            Hold::HandsOn => "you chose Hands-on, so Pip asks first",
            Hold::DailyLimit => "Pip reached today's limit of automatic moves",
            Hold::NotInDownloads => "it isn't in Downloads any more",
            Hold::UndoneBefore => "you put it back before, so Pip leaves it where you want it",
        }
    }
}

/// Checks one file again and, if every limit allows it, files it. Returns
/// `Ok(Err(hold))` with the reason when the file is left for the user.
/// Both outcomes are written to the activity log.
pub fn file_one(
    db: &Db,
    path: &Path,
    downloads: &Path,
    roots: &FilingRoots,
    now: i64,
) -> Result<Result<Filed, Hold>, String> {
    let result = file_one_inner(db, path, downloads, roots, now);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match &result {
        Ok(Ok(f)) => {
            let a = Activity::new(Kind::Did, Actor::Pip, JOB, format!("Filed {} into {} by your automatic rule", f.file_name, f.destination))
                .files(1, f.done.bytes)
                .batch(Some(f.batch))
                .at(now);
            let _ = activity::record(db, a);
        }
        // Gone from Downloads: the user dealt with it, nothing to say.
        Ok(Err(Hold::NotInDownloads)) => {}
        Ok(Err(h)) => {
            let shown = activity::shown_name(&name, *h == Hold::Private);
            let a = Activity::new(Kind::Held, Actor::Pip, JOB, format!("Left {shown} for you: {}", h.reason())).at(now);
            let _ = activity::record(db, a);
        }
        Err(_) => {}
    }
    result
}

fn file_one_inner(
    db: &Db,
    path: &Path,
    downloads: &Path,
    roots: &FilingRoots,
    now: i64,
) -> Result<Result<Filed, Hold>, String> {
    if path.parent() != Some(downloads) || crate::safefs::regular_file(path).is_err() {
        return Ok(Err(Hold::NotInDownloads));
    }
    if was_undone(db, path) {
        return Ok(Err(Hold::UndoneBefore));
    }
    let rules = db.rules().map_err(|e| e.to_string())?;
    let s = organizer::classify(path, &rules);
    let signals = guardian::signals(path);
    let rule = match decide(&s, &rules, &signals, Gate::read(db, now)) {
        Ok(r) => r.clone(),
        Err(h) => return Ok(Err(h)),
    };
    let items = actions::register_organize(db, std::slice::from_ref(&s), roots)?;
    let item = items.first().ok_or("Pip couldn't read that file")?;
    let batch = db.new_batch().map_err(|e| e.to_string())?;
    // Not learned from: the user's habits come from their own choices.
    let done = actions::file_item_in(db, item.id, None, Some(batch), false, downloads, roots)?;
    db.set_batch_source(batch, SOURCE).map_err(|e| e.to_string())?;
    Ok(Ok(Filed {
        file_name: s.file_name.clone(),
        destination: item.destination.clone(),
        rule_id: rule.id,
        item: item.id,
        batch,
        done,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Match;
    use std::fs;

    const OPEN: Gate = Gate { level: Level::Helper, paused: false, left_today: 10 };

    fn rule(value: &str, folder: &str, auto: bool) -> Rule {
        Rule { id: 7, kind: Match::Extension, value: value.into(), folder: folder.into(), created_at: 0, auto }
    }

    fn sug(name: &str, dest: &str, sensitive: bool) -> Suggestion {
        Suggestion {
            path: PathBuf::from(name),
            file_name: name.into(),
            category: "x".into(),
            destination: dest.into(),
            reason: "r".into(),
            sensitive,
        }
    }

    #[test]
    fn only_rules_set_to_automatic_file_on_their_own() {
        let off = [rule("mp3", "Music", false)];
        assert_eq!(decide(&sug("a.mp3", "Music", false), &off, &[], OPEN).unwrap_err(), Hold::NotAutomatic);
        let on = [rule("mp3", "Music", true)];
        assert_eq!(decide(&sug("a.mp3", "Music", false), &on, &[], OPEN).unwrap().id, 7);
        let hands_on = Gate { level: Level::HandsOn, ..OPEN };
        assert_eq!(decide(&sug("a.mp3", "Music", false), &on, &[], hands_on).unwrap_err(), Hold::HandsOn);
        let paused = Gate { paused: true, ..OPEN };
        assert_eq!(decide(&sug("a.mp3", "Music", false), &on, &[], paused).unwrap_err(), Hold::Paused);
        assert_eq!(decide(&sug("a.wav", "Music", false), &on, &[], OPEN).unwrap_err(), Hold::NotAutomatic);
    }

    #[test]
    fn private_files_and_warning_signs_always_wait() {
        let on = [rule("pdf", "Scans", true)];
        assert_eq!(decide(&sug("passport.pdf", "Scans", true), &on, &[], OPEN).unwrap_err(), Hold::Private);
        let sig = guardian::signals_for("setup.exe", b"MZ");
        let on = [rule("exe", "Installers", true)];
        assert_eq!(decide(&sug("setup.exe", "Installers", false), &on, &sig, OPEN).unwrap_err(), Hold::WarningSigns);
    }

    #[test]
    fn rule_must_be_what_chose_the_folder() {
        let on = [rule("pdf", "Scans", true)];
        assert_eq!(decide(&sug("a.pdf", "Personal/Government IDs", false), &on, &[], OPEN).unwrap_err(), Hold::NotAutomatic);
    }

    #[test]
    fn queue_waits_a_minute() {
        let mut q = Queue::default();
        q.add(&[PathBuf::from("a")], 100);
        q.add(&[PathBuf::from("a")], 130);
        assert!(q.take_due(159).is_empty());
        assert_eq!(q.take_due(160), vec![PathBuf::from("a")]);
        assert!(q.take_due(1000).is_empty());
    }

    fn setup() -> (tempfile::TempDir, PathBuf, FilingRoots, Db) {
        let tmp = tempfile::tempdir().unwrap();
        let downloads = tmp.path().join("Downloads");
        let documents = tmp.path().join("Documents");
        fs::create_dir_all(&downloads).unwrap();
        fs::create_dir_all(&documents).unwrap();
        let roots = FilingRoots { documents, documents_syncs_to: None, private: None };
        (tmp, downloads, roots, Db::in_memory().unwrap())
    }

    #[test]
    fn files_through_the_journal_and_can_be_undone() {
        let (_tmp, downloads, roots, db) = setup();
        db.save_rule(Match::Extension, "mp3", "Music").unwrap();
        let file = downloads.join("song.mp3");
        fs::write(&file, b"ID3 tune").unwrap();
        // Off by default: nothing moves.
        assert_eq!(file_one(&db, &file, &downloads, &roots, 1_000).unwrap().unwrap_err(), Hold::NotAutomatic);
        assert!(file.exists());

        let id = db.rules().unwrap()[0].id;
        assert!(db.set_rule_auto(id, true).unwrap());
        let filed = file_one(&db, &file, &downloads, &roots, 1_000).unwrap().unwrap();
        assert!(!file.exists());
        assert!(roots.documents.join("Music/song.mp3").exists());
        assert!(filed.done.new_folder);
        assert_eq!(filed.destination, "Documents/Music");
        let entry = db.entry(filed.done.entry_id).unwrap().unwrap();
        assert_eq!(entry.source.as_deref(), Some(SOURCE));
        // The log says what happened, and offers the undo.
        let log = activity::recent(&db, 10, 1_000).unwrap();
        assert_eq!(log[0].entry.kind, Kind::Did);
        assert_eq!(log[0].entry.batch, Some(filed.batch));
        assert!(log[0].undoable);
        assert_eq!(log[1].entry.kind, Kind::Held, "the first try was held: rule not automatic");
        assert_eq!(activity::pip_batches_since(&db, 0).unwrap(), [filed.batch]);

        let undone = actions::undo_batch(&db, filed.batch, &[downloads.clone(), roots.documents.clone()]).unwrap();
        assert_eq!(undone.undone, 1, "{undone:?}");
        assert!(file.exists());
        assert!(!activity::recent(&db, 10, 1_000).unwrap()[0].undoable, "already put back");
        assert!(activity::pip_batches_since(&db, 0).unwrap().is_empty());
        // Put back by the user: Autopilot leaves it alone from now on.
        assert_eq!(file_one(&db, &file, &downloads, &roots, 1_000).unwrap().unwrap_err(), Hold::UndoneBefore);
        assert!(file.exists());
    }

    #[test]
    fn pause_and_daily_limit_stop_it() {
        let (_tmp, downloads, roots, db) = setup();
        db.save_rule(Match::Extension, "mp3", "Music").unwrap();
        db.set_rule_auto(db.rules().unwrap()[0].id, true).unwrap();
        let file = downloads.join("song.mp3");
        fs::write(&file, b"ID3 tune").unwrap();

        db.set_pref(PAUSED_PREF, Some("1")).unwrap();
        assert_eq!(file_one(&db, &file, &downloads, &roots, crate::db::now()).unwrap().unwrap_err(), Hold::Paused);
        db.set_pref(PAUSED_PREF, None).unwrap();

        let now = crate::db::now();
        for i in 0..DAILY_LIMIT {
            let f = downloads.join(format!("s{i}.mp3"));
            fs::write(&f, b"ID3").unwrap();
            assert!(file_one(&db, &f, &downloads, &roots, now).unwrap().is_ok(), "move {i}");
        }
        assert_eq!(left_today(&db, now), 0);
        assert_eq!(file_one(&db, &file, &downloads, &roots, now).unwrap().unwrap_err(), Hold::DailyLimit);
        assert!(file.exists());
    }

    #[test]
    fn programs_are_never_moved_even_with_an_automatic_rule() {
        let (_tmp, downloads, roots, db) = setup();
        db.save_rule(Match::Extension, "exe", "Installers").unwrap();
        db.set_rule_auto(db.rules().unwrap()[0].id, true).unwrap();
        let file = downloads.join("setup.exe");
        fs::write(&file, b"MZ....").unwrap();
        assert_eq!(file_one(&db, &file, &downloads, &roots, 1_000).unwrap().unwrap_err(), Hold::WarningSigns);
        assert!(file.exists());
    }
}
