//! The activity log: Pip's diary of every decision, kept only on this computer.
//!
//! The journal (db.rs) records each file change so it can be undone. The
//! activity log records why: what Pip did on its own, what the user approved,
//! what Pip held back and the reason, and what it only noticed. Pip's daily
//! words come from here, so it never claims work it didn't do.
//!
//! Entries are plain sentences. Private files are never named.

use crate::db::Db;
use serde::Serialize;

/// Entries older than this are deleted (the journal keeps its own history).
pub const KEEP_DAYS: i64 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A change happened (a move, a trash, an undo of Pip's own work).
    Did,
    /// Pip could have acted but left it for the user, with the reason.
    Held,
    /// Try-out mode: what Pip would have done.
    WouldHave,
    /// Pip asked the user.
    Asked,
    /// The user said no.
    Declined,
    /// The user put something back.
    Undone,
    /// Pip only looked (new downloads, disk forecast...).
    Noticed,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Did => "did",
            Kind::Held => "held",
            Kind::WouldHave => "would_have",
            Kind::Asked => "asked",
            Kind::Declined => "declined",
            Kind::Undone => "undone",
            Kind::Noticed => "noticed",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        [Kind::Did, Kind::Held, Kind::WouldHave, Kind::Asked, Kind::Declined, Kind::Undone, Kind::Noticed]
            .into_iter()
            .find(|k| k.as_str() == s)
    }
}

/// Who started it: Pip on its own (by a permission the user gave), or the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    Pip,
    You,
}

impl Actor {
    pub fn as_str(self) -> &'static str {
        match self {
            Actor::Pip => "pip",
            Actor::You => "you",
        }
    }

    pub fn parse(s: &str) -> Actor {
        if s == "pip" { Actor::Pip } else { Actor::You }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Activity {
    pub id: i64,
    pub at: i64,
    pub kind: Kind,
    pub actor: Actor,
    /// The job's name, e.g. "file-by-rule".
    pub job: String,
    /// One plain sentence for the user.
    pub summary: String,
    pub count: i64,
    pub bytes: i64,
    /// Journal batch to undo, if the entry changed files.
    pub batch: Option<i64>,
}

impl Activity {
    pub fn new(kind: Kind, actor: Actor, job: &str, summary: impl Into<String>) -> Activity {
        Activity {
            id: 0,
            at: crate::db::now(),
            kind,
            actor,
            job: job.into(),
            summary: summary.into(),
            count: 0,
            bytes: 0,
            batch: None,
        }
    }

    pub fn files(mut self, count: usize, bytes: u64) -> Activity {
        self.count = count as i64;
        self.bytes = bytes as i64;
        self
    }

    pub fn batch(mut self, batch: Option<i64>) -> Activity {
        self.batch = batch;
        self
    }

    pub fn at(mut self, at: i64) -> Activity {
        self.at = at;
        self
    }
}

/// What the user sees for a file's name: never the name of a private one.
pub fn shown_name(name: &str, private: bool) -> String {
    if private { "a private document".into() } else { name.into() }
}

/// Writes one entry. The log must never stop real work, so failures are ignored
/// by callers that pass the result to `let _`.
pub fn record(db: &Db, a: Activity) -> Result<i64, String> {
    let summary: String = a.summary.chars().take(300).collect();
    db.add_activity(&Activity { summary, ..a }).map_err(|e| e.to_string())
}

/// An entry as the interface shows it: with whether it can still be undone.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub entry: Activity,
    pub undoable: bool,
}

/// Newest entries first, with undo state from the journal. Drops old entries first.
pub fn recent(db: &Db, limit: u32, now: i64) -> Result<Vec<Shown>, String> {
    let _ = db.prune_activity(now - KEEP_DAYS * 24 * 3600);
    let list = db.activities(limit).map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|entry| {
            let undoable = matches!(entry.kind, Kind::Did)
                && entry.batch.map(|b| db.batch_undoable(b).unwrap_or(false)).unwrap_or(false);
            Shown { entry, undoable }
        })
        .collect())
}

/// Start of the local day containing `now`, given the local offset in seconds.
pub fn day_start(now: i64, utc_offset_secs: i64) -> i64 {
    let local = now + utc_offset_secs;
    local - local.rem_euclid(24 * 3600) - utc_offset_secs
}

/// Batches Pip changed on its own since `since`, newest first: what
/// "Undo everything Pip did today" puts back.
pub fn pip_batches_since(db: &Db, since: i64) -> Result<Vec<i64>, String> {
    let batches = db.pip_batches_since(since).map_err(|e| e.to_string())?;
    Ok(batches.into_iter().filter(|b| db.batch_undoable(*b).unwrap_or(false)).collect())
}

/// One sentence about what Pip did on its own since `since`, for the morning
/// update and Pip's greeting. None if there is nothing to say.
pub fn summary_since(db: &Db, since: i64) -> Option<String> {
    let list = db.activities(500).ok()?;
    let recent = list.iter().filter(|a| a.at >= since && a.actor == Actor::Pip);
    let (mut did, mut held, mut would) = (0i64, 0usize, 0usize);
    for a in recent {
        match a.kind {
            Kind::Did => did += a.count.max(0),
            Kind::Held => held += 1,
            Kind::WouldHave => would += 1,
            _ => {}
        }
    }
    let plural = |n: i64| if n == 1 { "" } else { "s" };
    let mut parts = Vec::new();
    if did > 0 {
        parts.push(format!("handled {did} file{} on its own", plural(did)));
    }
    if held > 0 {
        parts.push(format!("left {held} thing{} for you", plural(held as i64)));
    }
    if would > 0 {
        parts.push(format!("noted {would} try-out file{}", plural(would as i64)));
    }
    if parts.is_empty() {
        return None;
    }
    let last = parts.pop()?;
    let joined = if parts.is_empty() { last } else { format!("{} and {last}", parts.join(", ")) };
    Some(format!("Since yesterday Pip {joined}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip() {
        for k in [Kind::Did, Kind::Held, Kind::WouldHave, Kind::Asked, Kind::Declined, Kind::Undone, Kind::Noticed] {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
        }
        assert_eq!(Kind::parse("nope"), None);
        assert_eq!(Actor::parse("pip"), Actor::Pip);
        assert_eq!(Actor::parse("anything"), Actor::You);
    }

    #[test]
    fn records_newest_first_and_prunes_old() {
        let db = Db::in_memory().unwrap();
        let now = 1_000_000_000;
        record(&db, Activity::new(Kind::Noticed, Actor::Pip, "watch", "old").at(now - (KEEP_DAYS + 1) * 86400)).unwrap();
        record(&db, Activity::new(Kind::Held, Actor::Pip, "file-by-rule", "first").at(now - 10)).unwrap();
        record(&db, Activity::new(Kind::Did, Actor::You, "file", "second").at(now).files(2, 2048)).unwrap();
        let list = recent(&db, 50, now).unwrap();
        let words: Vec<&str> = list.iter().map(|s| s.entry.summary.as_str()).collect();
        assert_eq!(words, ["second", "first"]);
        assert_eq!(list[0].entry.count, 2);
        assert!(!list[0].undoable, "no batch, nothing to undo");
    }

    #[test]
    fn long_summaries_are_cut() {
        let db = Db::in_memory().unwrap();
        record(&db, Activity::new(Kind::Noticed, Actor::Pip, "watch", "x".repeat(1000))).unwrap();
        assert_eq!(db.activities(1).unwrap()[0].summary.len(), 300);
    }

    #[test]
    fn summary_counts_only_pips_own_work() {
        let db = Db::in_memory().unwrap();
        assert_eq!(summary_since(&db, 0), None);
        record(&db, Activity::new(Kind::Did, Actor::Pip, "file-by-rule", "a").files(2, 0).at(100)).unwrap();
        record(&db, Activity::new(Kind::Held, Actor::Pip, "file-by-rule", "b").at(100)).unwrap();
        record(&db, Activity::new(Kind::Did, Actor::You, "file", "c").files(9, 0).at(100)).unwrap();
        record(&db, Activity::new(Kind::Did, Actor::Pip, "file-by-rule", "old").files(5, 0).at(1)).unwrap();
        assert_eq!(summary_since(&db, 50).unwrap(), "Since yesterday Pip handled 2 files on its own and left 1 thing for you.");
    }

    #[test]
    fn private_names_are_hidden() {
        assert_eq!(shown_name("passport.pdf", true), "a private document");
        assert_eq!(shown_name("song.mp3", false), "song.mp3");
    }

    #[test]
    fn day_start_uses_local_time() {
        // 2026-12-14 05:00 UTC is still 2026-12-13 in UTC-8.
        let t = 1_797_224_400; // 2026-12-14T05:00:00Z
        assert_eq!(day_start(t, 0), 1_797_206_400);
        assert_eq!(day_start(t, -8 * 3600), 1_797_206_400 - 16 * 3600);
    }
}
