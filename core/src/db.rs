//! Tidyelp's local database (SQLite, one file in the app's data folder).
//!
//! It holds:
//! - scan results, each with an ID, so the app acts only on items the
//!   backend found itself, never on paths sent from the interface;
//! - the action journal: every move and trash, written before it happens
//!   and completed after, so undo and crash recovery work after a restart;
//! - Pip's memory (name and facts), which the user can see, edit and reset;
//! - filing rules the user made or accepted, and the folder choices they're learned from;
//! - free disk space per day, for the storage history.
//!
//! The database stores file paths and sizes, never file contents.

use crate::rules::{Choice, Match, Rule};
use crate::safefs::Fingerprint;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Result<T> = rusqlite::Result<T>;

const MIGRATIONS: &[&str] = &[
    // 1: first schema
    "CREATE TABLE scans (
        id INTEGER PRIMARY KEY,
        kind TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE scan_items (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        scan_id INTEGER NOT NULL REFERENCES scans(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        path TEXT NOT NULL,
        size INTEGER NOT NULL,
        mtime_ns INTEGER NOT NULL,
        sha256 TEXT,
        group_no INTEGER,
        destination TEXT
    );
    CREATE INDEX scan_items_scan ON scan_items(scan_id);
    CREATE TABLE journal (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        batch INTEGER NOT NULL,
        created_at INTEGER NOT NULL,
        op TEXT NOT NULL,
        src TEXT NOT NULL,
        dst TEXT,
        size INTEGER NOT NULL,
        mtime_ns INTEGER NOT NULL,
        status TEXT NOT NULL,
        detail TEXT,
        undone_at INTEGER
    );
    CREATE INDEX journal_batch ON journal(batch);
    CREATE TABLE prefs (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL,
        updated_at INTEGER NOT NULL
    );
    CREATE TABLE facts (
        id INTEGER PRIMARY KEY,
        text TEXT NOT NULL UNIQUE,
        created_at INTEGER NOT NULL
    );",
    // 2: filing rules, what was learned from filings, and disk use over time
    "CREATE TABLE rules (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        kind TEXT NOT NULL,
        value TEXT NOT NULL,
        folder TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        UNIQUE(kind, value)
    );
    CREATE TABLE rule_declines (
        kind TEXT NOT NULL,
        value TEXT NOT NULL,
        folder TEXT NOT NULL,
        PRIMARY KEY(kind, value, folder)
    );
    CREATE TABLE filing_choices (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        ext TEXT NOT NULL,
        suggested TEXT NOT NULL,
        chosen TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE disk_history (
        day TEXT NOT NULL,
        mount TEXT NOT NULL,
        total_gb REAL NOT NULL,
        free_gb REAL NOT NULL,
        PRIMARY KEY(day, mount)
    );",
    // 3: Autopilot. A rule can be allowed to file on its own (off unless the
    // user turns it on), and the journal says which moves Autopilot made.
    "ALTER TABLE rules ADD COLUMN auto INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE journal ADD COLUMN source TEXT;",
    // 4: the activity log: every decision Pip made or was asked to make,
    // including what it held back and why. Plain words only, never contents.
    "CREATE TABLE activity (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at INTEGER NOT NULL,
        kind TEXT NOT NULL,
        actor TEXT NOT NULL,
        job TEXT NOT NULL,
        summary TEXT NOT NULL,
        count INTEGER NOT NULL DEFAULT 0,
        bytes INTEGER NOT NULL DEFAULT 0,
        batch INTEGER
    );
    CREATE INDEX activity_at ON activity(at);",
    // 5: how much the user trusts each rule: approvals in a row, the 7-day
    // try-out, and when Pip may next offer to make it automatic.
    "CREATE TABLE rule_trust (
        rule_id INTEGER PRIMARY KEY REFERENCES rules(id) ON DELETE CASCADE,
        streak INTEGER NOT NULL DEFAULT 0,
        tryout_until INTEGER,
        tryout_seen INTEGER NOT NULL DEFAULT 0,
        offer_after INTEGER NOT NULL DEFAULT 0
    );",
];

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Db> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Db> {
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
        let version: usize = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(sql)?;
            tx.execute_batch(&format!("PRAGMA user_version={}", i + 1))?;
            tx.commit()?;
        }
        Ok(Db { conn })
    }

    // ---- activity log ----

    pub fn add_activity(&self, a: &crate::activity::Activity) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO activity (at, kind, actor, job, summary, count, bytes, batch) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![a.at, a.kind.as_str(), a.actor.as_str(), a.job, a.summary, a.count, a.bytes, a.batch],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Newest first.
    pub fn activities(&self, limit: u32) -> Result<Vec<crate::activity::Activity>> {
        let mut st = self.conn.prepare(
            "SELECT id, at, kind, actor, job, summary, count, bytes, batch FROM activity ORDER BY at DESC, id DESC LIMIT ?1",
        )?;
        let rows = st.query_map(params![limit], |r| {
            Ok(crate::activity::Activity {
                id: r.get(0)?,
                at: r.get(1)?,
                kind: crate::activity::Kind::parse(&r.get::<_, String>(2)?).unwrap_or(crate::activity::Kind::Noticed),
                actor: crate::activity::Actor::parse(&r.get::<_, String>(3)?),
                job: r.get(4)?,
                summary: r.get(5)?,
                count: r.get(6)?,
                bytes: r.get(7)?,
                batch: r.get(8)?,
            })
        })?;
        rows.collect()
    }

    /// Deletes log entries older than `before` (seconds). The journal is untouched.
    pub fn prune_activity(&self, before: i64) -> Result<usize> {
        self.conn.execute("DELETE FROM activity WHERE at < ?1", params![before])
    }

    /// Journal batches Pip made on its own (`actor` pip, kind did) since `since`.
    pub fn pip_batches_since(&self, since: i64) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare(
            "SELECT DISTINCT batch FROM activity WHERE actor = 'pip' AND kind = 'did' AND batch IS NOT NULL AND at >= ?1 ORDER BY batch DESC",
        )?;
        let rows = st.query_map(params![since], |r| r.get(0))?;
        rows.collect()
    }

    /// True if the batch still has a move or trash that can be undone.
    pub fn batch_undoable(&self, batch: i64) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM journal WHERE batch = ?1 AND status = 'done' AND (detail IS NULL OR detail != 'Put back (undo)')",
            params![batch],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    // ---- rule trust ----

    pub fn trust(&self, rule_id: i64) -> Result<crate::trust::Trust> {
        let t = self
            .conn
            .query_row(
                "SELECT streak, tryout_until, tryout_seen, offer_after FROM rule_trust WHERE rule_id = ?1",
                params![rule_id],
                |r| {
                    Ok(crate::trust::Trust {
                        streak: r.get::<_, i64>(0)? as u32,
                        tryout_until: r.get(1)?,
                        tryout_seen: r.get::<_, i64>(2)? as u32,
                        offer_after: r.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(t.unwrap_or_default())
    }

    pub fn set_trust(&self, rule_id: i64, t: &crate::trust::Trust) -> Result<()> {
        self.conn.execute(
            "INSERT INTO rule_trust (rule_id, streak, tryout_until, tryout_seen, offer_after) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(rule_id) DO UPDATE SET streak = ?2, tryout_until = ?3, tryout_seen = ?4, offer_after = ?5",
            params![rule_id, t.streak as i64, t.tryout_until, t.tryout_seen as i64, t.offer_after],
        )?;
        Ok(())
    }

    // ---- scans ----

    /// Starts a new scan of `kind` ("organize" or "storage"). Older scans of
    /// the same kind are dropped, so only the latest results can be acted on.
    /// IDs are never reused, so a stale ID can't point at a newer item.
    pub fn new_scan(&self, kind: &str) -> Result<i64> {
        self.conn.execute(
            "DELETE FROM scan_items WHERE scan_id IN (SELECT id FROM scans WHERE kind = ?1)",
            [kind],
        )?;
        self.conn.execute("DELETE FROM scans WHERE kind = ?1", [kind])?;
        self.conn.execute(
            "INSERT INTO scans (kind, created_at) VALUES (?1, ?2)",
            params![kind, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn add_item(&self, scan: i64, item: &NewItem) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO scan_items (scan_id, kind, path, size, mtime_ns, sha256, group_no, destination)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                scan,
                item.kind,
                item.path.to_string_lossy(),
                item.fp.size as i64,
                item.fp.mtime_ns,
                item.sha256,
                item.group,
                item.destination
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Looks up an item from the latest scan of `scan_kind`.
    pub fn item(&self, id: i64, scan_kind: &str) -> Result<Option<Item>> {
        self.conn
            .query_row(
                "SELECT i.id, i.kind, i.path, i.size, i.mtime_ns, i.sha256, i.group_no, i.destination
                 FROM scan_items i JOIN scans s ON s.id = i.scan_id
                 WHERE i.id = ?1 AND s.kind = ?2",
                params![id, scan_kind],
                Item::from_row,
            )
            .optional()
    }

    /// All duplicate copies in a group from the latest storage scan.
    pub fn group(&self, group: i64) -> Result<Vec<Item>> {
        let mut st = self.conn.prepare(
            "SELECT i.id, i.kind, i.path, i.size, i.mtime_ns, i.sha256, i.group_no, i.destination
             FROM scan_items i JOIN scans s ON s.id = i.scan_id
             WHERE s.kind = 'storage' AND i.group_no = ?1 ORDER BY i.id",
        )?;
        let rows = st.query_map([group], Item::from_row)?;
        rows.collect()
    }

    pub fn remove_item(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM scan_items WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- journal ----

    pub fn new_batch(&self) -> Result<i64> {
        let b: Option<i64> = self
            .conn
            .query_row("SELECT MAX(batch) FROM journal", [], |r| r.get(0))?;
        Ok(b.unwrap_or(0) + 1)
    }

    /// Records an action before it happens.
    pub fn begin(&self, batch: i64, op: Op, src: &Path, dst: Option<&Path>, fp: Fingerprint) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO journal (batch, created_at, op, src, dst, size, mtime_ns, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending')",
            params![
                batch,
                now(),
                op.as_str(),
                src.to_string_lossy(),
                dst.map(|d| d.to_string_lossy().into_owned()),
                fp.size as i64,
                fp.mtime_ns
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn finish(&self, id: i64, dst: Option<&Path>) -> Result<()> {
        self.conn.execute(
            "UPDATE journal SET status = 'done', dst = COALESCE(?2, dst) WHERE id = ?1",
            params![id, dst.map(|d| d.to_string_lossy().into_owned())],
        )?;
        Ok(())
    }

    pub fn fail(&self, id: i64, detail: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE journal SET status = 'failed', detail = ?2 WHERE id = ?1",
            params![id, detail],
        )?;
        Ok(())
    }

    pub fn note(&self, id: i64, detail: &str) -> Result<()> {
        self.conn
            .execute("UPDATE journal SET detail = ?2 WHERE id = ?1", params![id, detail])?;
        Ok(())
    }

    pub fn mark_undone(&self, id: i64, detail: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE journal SET status = 'undone', undone_at = ?2, detail = COALESCE(?3, detail) WHERE id = ?1",
            params![id, now(), detail],
        )?;
        Ok(())
    }

    pub fn entry(&self, id: i64) -> Result<Option<Entry>> {
        self.conn
            .query_row(&format!("{ENTRY_SELECT} WHERE id = ?1"), [id], Entry::from_row)
            .optional()
    }

    /// Marks every entry of a batch as made by `source` (e.g. "autopilot").
    pub fn set_batch_source(&self, batch: i64, source: &str) -> Result<()> {
        self.conn.execute("UPDATE journal SET source = ?2 WHERE batch = ?1", params![batch, source])?;
        Ok(())
    }

    /// Moves made by `source` since `since` (seconds), undone ones included,
    /// so undoing doesn't give Autopilot more moves.
    pub fn moves_by_since(&self, source: &str, since: i64) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM journal WHERE source = ?1 AND op IN ('move', 'trash') AND status IN ('done', 'undone') AND created_at >= ?2",
            params![source, since],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// True if a move by `source` from `src` was undone: the user put that
    /// file back, so `source` must leave it alone.
    pub fn undone_by_user(&self, source: &str, src: &Path) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM journal WHERE source = ?1 AND src = ?2 AND status = 'undone'",
            params![source, src.to_string_lossy()],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// Newest first.
    pub fn history(&self, limit: u32) -> Result<Vec<Entry>> {
        let mut st = self
            .conn
            .prepare(&format!("{ENTRY_SELECT} ORDER BY id DESC LIMIT ?1"))?;
        let rows = st.query_map([limit], Entry::from_row)?;
        rows.collect()
    }

    /// Entries of one batch, newest first.
    pub fn batch_entries(&self, batch: i64) -> Result<Vec<Entry>> {
        let mut st = self.conn.prepare(&format!("{ENTRY_SELECT} WHERE batch = ?1 ORDER BY id DESC"))?;
        let rows = st.query_map([batch], Entry::from_row)?;
        rows.collect()
    }

    pub fn pending(&self) -> Result<Vec<Entry>> {
        let mut st = self
            .conn
            .prepare(&format!("{ENTRY_SELECT} WHERE status = 'pending' ORDER BY id"))?;
        let rows = st.query_map([], Entry::from_row)?;
        rows.collect()
    }

    /// The newest move that can still be undone.
    pub fn last_undoable_move(&self) -> Result<Option<Entry>> {
        self.conn
            .query_row(
                &format!("{ENTRY_SELECT} WHERE op = 'move' AND status = 'done' ORDER BY id DESC LIMIT 1"),
                [],
                Entry::from_row,
            )
            .optional()
    }

    // ---- Pip's memory ----

    pub fn pref(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM prefs WHERE key = ?1", [key], |r| r.get(0))
            .optional()
    }

    pub fn set_pref(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT INTO prefs (key, value, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![key, v, now()],
            )?,
            None => self.conn.execute("DELETE FROM prefs WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    pub fn facts(&self) -> Result<Vec<Fact>> {
        let mut st = self
            .conn
            .prepare("SELECT id, text, created_at FROM facts ORDER BY id DESC")?;
        let rows = st.query_map([], |r| {
            Ok(Fact {
                id: r.get(0)?,
                text: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?;
        rows.collect()
    }

    /// Adds a fact (ignored if already known). Keeps the newest 50.
    pub fn add_fact(&self, text: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO facts (text, created_at) VALUES (?1, ?2)",
            params![text, now()],
        )?;
        self.conn.execute(
            "DELETE FROM facts WHERE id NOT IN (SELECT id FROM facts ORDER BY id DESC LIMIT 50)",
            [],
        )?;
        Ok(())
    }

    pub fn update_fact(&self, id: i64, text: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("UPDATE OR IGNORE facts SET text = ?2 WHERE id = ?1", params![id, text])?
            == 1)
    }

    pub fn delete_fact(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM facts WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Forgets everything Pip learned: the name and all facts.
    /// Also forgets past filing choices and declined rule offers. Rules the
    /// user made or accepted stay, since they're listed and edited separately.
    pub fn reset_memory(&self) -> Result<()> {
        self.conn.execute("DELETE FROM facts", [])?;
        self.conn.execute("DELETE FROM prefs WHERE key = 'name'", [])?;
        self.conn.execute("DELETE FROM filing_choices", [])?;
        self.conn.execute("DELETE FROM rule_declines", [])?;
        Ok(())
    }

    // ---- filing rules and learning ----

    pub fn rules(&self) -> Result<Vec<Rule>> {
        let mut st = self.conn.prepare("SELECT id, kind, value, folder, created_at, auto FROM rules ORDER BY id")?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get::<_, i64>(5)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, kind, value, folder, created_at, auto) = row?;
            if let Some(kind) = Match::parse(&kind) {
                out.push(Rule { id, kind, value, folder, created_at, auto: auto != 0 });
            }
        }
        Ok(out)
    }

    /// Adds a rule, or changes the folder of the rule with the same match.
    /// Values must already be cleaned with `rules::clean_value`/`clean_folder`.
    pub fn save_rule(&self, kind: Match, value: &str, folder: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO rules (kind, value, folder, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(kind, value) DO UPDATE SET folder = excluded.folder",
            params![kind.as_str(), value, folder, now()],
        )?;
        Ok(())
    }

    /// Lets a rule file matching downloads on its own (Autopilot), or stops it.
    /// Changing a rule's folder keeps this setting; it is never turned on
    /// except by this call.
    pub fn set_rule_auto(&self, id: i64, auto: bool) -> Result<bool> {
        let n = self.conn.execute("UPDATE rules SET auto = ?2 WHERE id = ?1", params![id, auto as i64])?;
        Ok(n > 0)
    }

    pub fn delete_rule(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM rules WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn decline_rule(&self, kind: Match, value: &str, folder: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO rule_declines (kind, value, folder) VALUES (?1, ?2, ?3)",
            params![kind.as_str(), value, folder],
        )?;
        Ok(())
    }

    pub fn declined_rules(&self) -> Result<Vec<(Match, String, String)>> {
        let mut st = self.conn.prepare("SELECT kind, value, folder FROM rule_declines")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (k, v, f) = row?;
            if let Some(k) = Match::parse(&k) {
                out.push((k, v, f));
            }
        }
        Ok(out)
    }

    /// Records the file type and folders of one filing (never the file name). Keeps the newest 200.
    pub fn add_choice(&self, c: &Choice) -> Result<()> {
        self.conn.execute(
            "INSERT INTO filing_choices (ext, suggested, chosen, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![c.ext, c.suggested, c.chosen, now()],
        )?;
        self.conn.execute(
            "DELETE FROM filing_choices WHERE id NOT IN (SELECT id FROM filing_choices ORDER BY id DESC LIMIT 200)",
            [],
        )?;
        Ok(())
    }

    /// Filing choices, newest first.
    pub fn choices(&self) -> Result<Vec<Choice>> {
        let mut st = self.conn.prepare("SELECT ext, suggested, chosen FROM filing_choices ORDER BY id DESC")?;
        let rows = st.query_map([], |r| Ok(Choice { ext: r.get(0)?, suggested: r.get(1)?, chosen: r.get(2)? }))?;
        rows.collect()
    }

    // ---- disk use over time ----

    /// Saves today's free space for each disk. A later call on the same day replaces it.
    pub fn record_disks(&self, day: &str, disks: &[(String, f64, f64)]) -> Result<()> {
        for (mount, total_gb, free_gb) in disks {
            self.conn.execute(
                "INSERT OR REPLACE INTO disk_history (day, mount, total_gb, free_gb) VALUES (?1, ?2, ?3, ?4)",
                params![day, mount, total_gb, free_gb],
            )?;
        }
        self.conn.execute(
            "DELETE FROM disk_history WHERE day NOT IN (SELECT DISTINCT day FROM disk_history ORDER BY day DESC LIMIT 400)",
            [],
        )?;
        Ok(())
    }

    /// Free space per day, oldest first, for the last `days` days recorded.
    pub fn disk_history(&self, days: u32) -> Result<Vec<DiskDay>> {
        let mut st = self.conn.prepare(
            "SELECT day, mount, total_gb, free_gb FROM disk_history
             WHERE day IN (SELECT DISTINCT day FROM disk_history ORDER BY day DESC LIMIT ?1)
             ORDER BY day, mount",
        )?;
        let rows = st.query_map([days], |r| {
            Ok(DiskDay { day: r.get(0)?, mount: r.get(1)?, total_gb: r.get(2)?, free_gb: r.get(3)? })
        })?;
        rows.collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Move,
    Trash,
}

impl Op {
    fn as_str(self) -> &'static str {
        match self {
            Op::Move => "move",
            Op::Trash => "trash",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewItem {
    pub kind: String,
    pub path: PathBuf,
    pub fp: Fingerprint,
    pub sha256: Option<String>,
    pub group: Option<i64>,
    pub destination: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub id: i64,
    pub kind: String,
    pub path: PathBuf,
    pub fp: Fingerprint,
    pub sha256: Option<String>,
    pub group: Option<i64>,
    pub destination: Option<String>,
}

impl Item {
    fn from_row(r: &rusqlite::Row) -> Result<Item> {
        Ok(Item {
            id: r.get(0)?,
            kind: r.get(1)?,
            path: PathBuf::from(r.get::<_, String>(2)?),
            fp: Fingerprint {
                size: r.get::<_, i64>(3)? as u64,
                mtime_ns: r.get(4)?,
            },
            sha256: r.get(5)?,
            group: r.get(6)?,
            destination: r.get(7)?,
        })
    }
}

const ENTRY_SELECT: &str =
    "SELECT id, batch, created_at, op, src, dst, size, mtime_ns, status, detail, undone_at, source FROM journal";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: i64,
    pub batch: i64,
    pub created_at: i64,
    pub op: String,
    pub src: PathBuf,
    pub dst: Option<PathBuf>,
    pub size: u64,
    #[serde(skip)]
    pub mtime_ns: i64,
    /// pending, done, failed or undone
    pub status: String,
    pub detail: Option<String>,
    pub undone_at: Option<i64>,
    /// Who made the move when it wasn't the user directly: "autopilot".
    pub source: Option<String>,
}

impl Entry {
    fn from_row(r: &rusqlite::Row) -> Result<Entry> {
        Ok(Entry {
            id: r.get(0)?,
            batch: r.get(1)?,
            created_at: r.get(2)?,
            op: r.get(3)?,
            src: PathBuf::from(r.get::<_, String>(4)?),
            dst: r.get::<_, Option<String>>(5)?.map(PathBuf::from),
            size: r.get::<_, i64>(6)? as u64,
            mtime_ns: r.get(7)?,
            status: r.get(8)?,
            detail: r.get(9)?,
            undone_at: r.get(10)?,
            source: r.get(11)?,
        })
    }

    pub fn fingerprint(&self) -> Fingerprint {
        Fingerprint {
            size: self.size,
            mtime_ns: self.mtime_ns,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DiskDay {
    pub day: String,
    pub mount: String,
    pub total_gb: f64,
    pub free_gb: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fact {
    pub id: i64,
    pub text: String,
    pub created_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp(size: u64) -> Fingerprint {
        Fingerprint { size, mtime_ns: 42 }
    }

    #[test]
    fn migrations_run_once() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.db");
        Db::open(&p).unwrap().set_pref("name", Some("Sam")).unwrap();
        let again = Db::open(&p).unwrap();
        assert_eq!(again.pref("name").unwrap().as_deref(), Some("Sam"));
    }

    #[test]
    fn only_latest_scan_items_are_valid() {
        let db = Db::in_memory().unwrap();
        let s1 = db.new_scan("storage").unwrap();
        let item = NewItem {
            kind: "installer".into(),
            path: "/a".into(),
            fp: fp(1),
            sha256: None,
            group: None,
            destination: None,
        };
        let old = db.add_item(s1, &item).unwrap();
        assert!(db.item(old, "storage").unwrap().is_some());
        assert!(db.item(old, "organize").unwrap().is_none(), "wrong scan kind");
        let s2 = db.new_scan("storage").unwrap();
        let new = db.add_item(s2, &item).unwrap();
        assert!(db.item(old, "storage").unwrap().is_none(), "old scan dropped");
        assert_eq!(db.item(new, "storage").unwrap().unwrap().fp, fp(1));
    }

    #[test]
    fn journal_lifecycle() {
        let db = Db::in_memory().unwrap();
        let b = db.new_batch().unwrap();
        let id = db.begin(b, Op::Move, Path::new("/d/a.pdf"), None, fp(5)).unwrap();
        assert_eq!(db.pending().unwrap().len(), 1);
        db.finish(id, Some(Path::new("/docs/a.pdf"))).unwrap();
        assert!(db.pending().unwrap().is_empty());
        let last = db.last_undoable_move().unwrap().unwrap();
        assert_eq!(last.dst.as_deref(), Some(Path::new("/docs/a.pdf")));
        db.mark_undone(id, None).unwrap();
        assert!(db.last_undoable_move().unwrap().is_none());
        assert_eq!(db.new_batch().unwrap(), b + 1);
    }

    #[test]
    fn memory_can_be_edited_and_reset() {
        let db = Db::in_memory().unwrap();
        db.set_pref("name", Some("Sam")).unwrap();
        db.add_fact("Prefers fewer pop-ups").unwrap();
        db.add_fact("Prefers fewer pop-ups").unwrap();
        let facts = db.facts().unwrap();
        assert_eq!(facts.len(), 1);
        assert!(db.update_fact(facts[0].id, "Likes quiet mornings").unwrap());
        assert_eq!(db.facts().unwrap()[0].text, "Likes quiet mornings");
        db.reset_memory().unwrap();
        assert!(db.facts().unwrap().is_empty());
        assert_eq!(db.pref("name").unwrap(), None);
    }

    #[test]
    fn rules_choices_and_declines() {
        let db = Db::in_memory().unwrap();
        db.save_rule(Match::Extension, "stl", "3D").unwrap();
        db.save_rule(Match::Extension, "stl", "Hobbies/3D").unwrap();
        db.save_rule(Match::NameContains, "invoice", "Bills").unwrap();
        let rules = db.rules().unwrap();
        assert_eq!(rules.len(), 2, "same match updates the folder");
        assert_eq!(rules[0].folder, "Hobbies/3D");
        db.delete_rule(rules[1].id).unwrap();
        assert_eq!(db.rules().unwrap().len(), 1);

        let c = Choice { ext: "stl".into(), suggested: "Other".into(), chosen: "3D".into() };
        db.add_choice(&c).unwrap();
        db.add_choice(&Choice { chosen: "New".into(), ..c.clone() }).unwrap();
        assert_eq!(db.choices().unwrap()[0].chosen, "New", "newest first");
        db.decline_rule(Match::Extension, "stl", "3D").unwrap();
        db.decline_rule(Match::Extension, "stl", "3D").unwrap();
        assert_eq!(db.declined_rules().unwrap().len(), 1);

        db.reset_memory().unwrap();
        assert!(db.choices().unwrap().is_empty());
        assert!(db.declined_rules().unwrap().is_empty());
        assert_eq!(db.rules().unwrap().len(), 1, "accepted rules stay");
    }

    #[test]
    fn disk_history_keeps_one_row_per_day() {
        let db = Db::in_memory().unwrap();
        db.record_disks("2026-12-01", &[("/".into(), 500.0, 100.0)]).unwrap();
        db.record_disks("2026-12-01", &[("/".into(), 500.0, 90.0)]).unwrap();
        db.record_disks("2026-12-02", &[("/".into(), 500.0, 80.0)]).unwrap();
        let h = db.disk_history(30).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].day.as_str(), h[0].free_gb), ("2026-12-01", 90.0));
        assert_eq!(db.disk_history(1).unwrap()[0].day, "2026-12-02");
    }
}
