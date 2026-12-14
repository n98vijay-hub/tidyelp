//! How a filing rule earns the right to run on its own, and loses it.
//!
//! Moving up is always an offer the user answers:
//! 1. the user files matching downloads into the rule's folder themselves,
//!    `threshold` times in a row (3, or 2 at the Autopilot level);
//! 2. Pip offers a 7-day try-out, where it only writes down what it would have done;
//! 3. after the try-out Pip shows that count and offers "do this automatically".
//!
//! Moving down is immediate: undoing one automatic move switches the rule
//! back to asking. Saying no to an offer quiets offers for that rule for 30 days.
//!
//! Plain counters in SQLite, no AI. The user can read why every offer came.

use crate::activity::{self, Activity, Actor, Kind};
use crate::db::Db;
use crate::guardian::Signal;
use crate::organizer::Suggestion;
use crate::policy::Level;
use crate::rules::{self, Rule};
use serde::{Deserialize, Serialize};

pub const TRYOUT_DAYS: i64 = 7;
pub const QUIET_DAYS: i64 = 30;
const DAY: i64 = 24 * 3600;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Trust {
    /// Times in a row the user filed a matching file into the rule's folder.
    pub streak: u32,
    /// End of the try-out, while one is running or finished but not answered.
    pub tryout_until: Option<i64>,
    /// Files Pip would have filed during the try-out.
    pub tryout_seen: u32,
    /// No offers for this rule before this time.
    pub offer_after: i64,
}

/// Approvals in a row before Pip offers a try-out.
pub fn threshold(level: Level) -> u32 {
    if level == Level::Autopilot { 2 } else { 3 }
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// The user filed `file_name` into `folder` (relative to Documents) themselves.
/// Counts toward the matching rule's streak, or resets it if they chose elsewhere.
pub fn note_manual_filing(db: &Db, file_name: &str, folder: &str) -> Result<(), String> {
    let rules = db.rules().map_err(err)?;
    let Some(rule) = rules::matching(&rules, file_name) else { return Ok(()) };
    if rule.auto {
        return Ok(());
    }
    let mut t = db.trust(rule.id).map_err(err)?;
    let same = rules::clean_folder(&rule.folder).is_some_and(|f| f.eq_ignore_ascii_case(folder));
    t.streak = if same { t.streak.saturating_add(1) } else { 0 };
    db.set_trust(rule.id, &t).map_err(err)
}

pub fn in_tryout(t: &Trust, now: i64) -> bool {
    t.tryout_until.is_some_and(|end| end > now)
}

/// A new download matched a rule in its try-out: write down what Pip would
/// have done, and move nothing. Private or flagged files are not counted,
/// because Pip would never have filed them. Returns true if it was counted.
pub fn observe_tryout(db: &Db, s: &Suggestion, rules: &[Rule], signals: &[Signal], now: i64) -> Result<bool, String> {
    if s.sensitive || !signals.is_empty() {
        return Ok(false);
    }
    let Some(rule) = rules::matching(rules, &s.file_name).filter(|r| !r.auto) else { return Ok(false) };
    if rules::clean_folder(&rule.folder).as_deref() != Some(s.destination.as_str()) {
        return Ok(false);
    }
    let mut t = db.trust(rule.id).map_err(err)?;
    if !in_tryout(&t, now) {
        return Ok(false);
    }
    t.tryout_seen = t.tryout_seen.saturating_add(1);
    db.set_trust(rule.id, &t).map_err(err)?;
    let words = format!("Would have filed {} into Documents/{} (try-out, nothing moved)", s.file_name, rule.folder);
    activity::record(db, Activity::new(Kind::WouldHave, Actor::Pip, crate::autopilot::JOB, words).files(1, 0).at(now))?;
    Ok(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferKind {
    /// Try it for 7 days, only watching.
    TryOut,
    /// The try-out ended: turn the rule on.
    TurnOn,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub rule_id: i64,
    pub kind: OfferKind,
    /// The question, in plain words, with the reason.
    pub words: String,
}

fn what(rule: &Rule) -> String {
    match rule.kind {
        rules::Match::Extension => format!(".{} files", rule.value),
        rules::Match::NameContains => format!("files with \"{}\" in the name", rule.value),
    }
}

/// Offers waiting for the user. None at the Hands-on level.
pub fn offers(db: &Db, level: Level, now: i64) -> Result<Vec<Offer>, String> {
    if level == Level::HandsOn {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for rule in db.rules().map_err(err)?.iter().filter(|r| !r.auto) {
        let t = db.trust(rule.id).map_err(err)?;
        if t.offer_after > now {
            continue;
        }
        match t.tryout_until {
            Some(end) if end <= now => out.push(Offer {
                rule_id: rule.id,
                kind: OfferKind::TurnOn,
                words: format!(
                    "Try-out finished: Pip would have filed {} file{} into Documents/{}. Let Pip file {} there on its own?",
                    t.tryout_seen,
                    if t.tryout_seen == 1 { "" } else { "s" },
                    rule.folder,
                    what(rule)
                ),
            }),
            Some(_) => {}
            None if t.streak >= threshold(level) => out.push(Offer {
                rule_id: rule.id,
                kind: OfferKind::TryOut,
                words: format!(
                    "You filed {} into Documents/{} {} times in a row. Want Pip to try doing it for a week? It will only show you what it would have done.",
                    what(rule),
                    rule.folder,
                    t.streak
                ),
            }),
            None => {}
        }
    }
    Ok(out)
}

/// The user's answer to an offer.
pub fn answer(db: &Db, rule_id: i64, kind: OfferKind, yes: bool, now: i64) -> Result<(), String> {
    let rules = db.rules().map_err(err)?;
    let rule = rules.iter().find(|r| r.id == rule_id).ok_or("That rule doesn't exist any more")?;
    let mut t = db.trust(rule_id).map_err(err)?;
    let words = match (kind, yes) {
        (OfferKind::TryOut, true) => {
            t.tryout_until = Some(now + TRYOUT_DAYS * DAY);
            t.tryout_seen = 0;
            format!("You started a 7-day try-out for {}: Pip only watches", what(rule))
        }
        (OfferKind::TurnOn, true) => {
            db.set_rule_auto(rule_id, true).map_err(err)?;
            t = Trust::default();
            format!("You let Pip file {} into Documents/{} on its own", what(rule), rule.folder)
        }
        (_, false) => {
            t = Trust { offer_after: now + QUIET_DAYS * DAY, ..Trust::default() };
            format!("You said not now: Pip won't offer this for {} again for 30 days", what(rule))
        }
    };
    db.set_trust(rule_id, &t).map_err(err)?;
    let kind = if yes { Kind::Did } else { Kind::Declined };
    activity::record(db, Activity::new(kind, Actor::You, "permission", words).at(now))?;
    Ok(())
}

/// The user undid an automatic move of `file_name`: its rule goes back to asking
/// and has to earn trust again. Returns the rule switched off, if any.
pub fn demote(db: &Db, file_name: &str, now: i64) -> Result<Option<i64>, String> {
    let rules = db.rules().map_err(err)?;
    let Some(rule) = rules::matching(&rules, file_name).filter(|r| r.auto) else { return Ok(None) };
    db.set_rule_auto(rule.id, false).map_err(err)?;
    db.set_trust(rule.id, &Trust::default()).map_err(err)?;
    let words = format!("You undid an automatic move, so Pip will ask again before filing {}", what(rule));
    activity::record(db, Activity::new(Kind::Did, Actor::Pip, "permission", words).at(now))?;
    Ok(Some(rule.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Match;
    use std::path::PathBuf;

    fn sug(name: &str, dest: &str) -> Suggestion {
        Suggestion {
            path: PathBuf::from(name),
            file_name: name.into(),
            category: "x".into(),
            destination: dest.into(),
            reason: "r".into(),
            sensitive: false,
        }
    }

    fn setup() -> (Db, i64) {
        let db = Db::in_memory().unwrap();
        db.save_rule(Match::Extension, "mp3", "Music").unwrap();
        let id = db.rules().unwrap()[0].id;
        (db, id)
    }

    #[test]
    fn three_approvals_in_a_row_bring_a_tryout_offer() {
        let (db, id) = setup();
        note_manual_filing(&db, "a.mp3", "Music").unwrap();
        note_manual_filing(&db, "b.mp3", "Music").unwrap();
        assert!(offers(&db, Level::Helper, 0).unwrap().is_empty());
        assert_eq!(offers(&db, Level::Autopilot, 0).unwrap().len(), 1, "Autopilot offers after 2");
        note_manual_filing(&db, "c.mp3", "Elsewhere").unwrap();
        assert_eq!(db.trust(id).unwrap().streak, 0, "a different folder resets the streak");
        for n in ["d.mp3", "e.mp3", "f.mp3"] {
            note_manual_filing(&db, n, "music").unwrap();
        }
        let o = offers(&db, Level::Helper, 0).unwrap();
        assert_eq!(o[0].kind, OfferKind::TryOut);
        assert!(o[0].words.contains("3 times"), "{}", o[0].words);
        assert!(offers(&db, Level::HandsOn, 0).unwrap().is_empty(), "Hands-on gets no offers");
    }

    #[test]
    fn tryout_only_watches_then_offers_to_turn_on() {
        let (db, id) = setup();
        answer(&db, id, OfferKind::TryOut, true, 1_000).unwrap();
        let rules = db.rules().unwrap();
        assert!(observe_tryout(&db, &sug("a.mp3", "Music"), &rules, &[], 2_000).unwrap());
        let private = Suggestion { sensitive: true, ..sug("b.mp3", "Music") };
        assert!(!observe_tryout(&db, &private, &rules, &[], 2_000).unwrap());
        assert!(!db.rules().unwrap()[0].auto, "try-out never switches the rule on");
        assert!(offers(&db, Level::Helper, 2_000).unwrap().is_empty(), "no offer during the try-out");
        let after = 1_000 + TRYOUT_DAYS * DAY;
        let o = offers(&db, Level::Helper, after).unwrap();
        assert_eq!(o[0].kind, OfferKind::TurnOn);
        assert!(o[0].words.contains("1 file "), "{}", o[0].words);
        answer(&db, id, OfferKind::TurnOn, true, after).unwrap();
        assert!(db.rules().unwrap()[0].auto);
        assert!(offers(&db, Level::Helper, after).unwrap().is_empty());
        let log = db.activities(10).unwrap();
        assert!(log.iter().any(|a| a.kind == Kind::WouldHave));
    }

    #[test]
    fn saying_no_quiets_offers_for_30_days() {
        let (db, id) = setup();
        for n in ["a.mp3", "b.mp3", "c.mp3"] {
            note_manual_filing(&db, n, "Music").unwrap();
        }
        answer(&db, id, OfferKind::TryOut, false, 0).unwrap();
        assert!(offers(&db, Level::Helper, 1).unwrap().is_empty());
        for n in ["a.mp3", "b.mp3", "c.mp3"] {
            note_manual_filing(&db, n, "Music").unwrap();
        }
        assert!(offers(&db, Level::Helper, QUIET_DAYS * DAY - 1).unwrap().is_empty());
        assert_eq!(offers(&db, Level::Helper, QUIET_DAYS * DAY).unwrap().len(), 1);
    }

    #[test]
    fn one_undo_sends_the_rule_back_to_asking() {
        let (db, id) = setup();
        db.set_rule_auto(id, true).unwrap();
        assert_eq!(demote(&db, "song.mp3", 5).unwrap(), Some(id));
        assert!(!db.rules().unwrap()[0].auto);
        assert_eq!(demote(&db, "song.mp3", 5).unwrap(), None, "already asking");
        assert_eq!(demote(&db, "notes.txt", 5).unwrap(), None);
    }

    #[test]
    fn deleting_a_rule_deletes_its_trust() {
        let (db, id) = setup();
        note_manual_filing(&db, "a.mp3", "Music").unwrap();
        db.delete_rule(id).unwrap();
        assert_eq!(db.trust(id).unwrap(), Trust::default());
    }
}
