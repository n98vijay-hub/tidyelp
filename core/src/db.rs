//! Tidyelp's local database (SQLite, one file in the app's data folder).
//!
//! It holds:
//! - scan results, each with an ID, so the app acts only on items the
//!   backend found itself, never on paths sent from the interface;
//! - the action journal: every move and trash, written before it happens
//!   and completed after, so undo and crash recovery work after a restart;
//! - Pip's memory (name and facts), which the user can see, edit and reset.
//!
//! The database stores file paths and sizes, never file contents.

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

    /// Newest first.
    pub fn history(&self, limit: u32) -> Result<Vec<Entry>> {
        let mut st = self
            .conn
            .prepare(&format!("{ENTRY_SELECT} ORDER BY id DESC LIMIT ?1"))?;
        let rows = st.query_map([limit], Entry::from_row)?;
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
    pub fn reset_memory(&self) -> Result<()> {
        self.conn.execute("DELETE FROM facts", [])?;
        self.conn.execute("DELETE FROM prefs WHERE key = 'name'", [])?;
        Ok(())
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
    "SELECT id, batch, created_at, op, src, dst, size, mtime_ns, status, detail, undone_at FROM journal";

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
}
