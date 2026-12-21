//! The index on disk: SQLite at `<repo>/.idari/index.db`. This is where the
//! `GraphStore` trait is actually implemented — `src/query/` uses that trait
//! and never touches SQLite itself, so storage could be swapped out here.
//!
//! Layout — one file per table or concern:
//! - `schema.rs`    — every table, in one place
//! - `files.rs`     — `files`: what's indexed, hashes for incremental runs
//! - `rows.rs`      — row ↔ `Symbol` mapping, shared by every read path
//! - `graph.rs`     — the `GraphStore` impl (symbols, spans, edges)
//! - `imports.rs`   — `imports_raw`: per-name import bindings
//! - `analytics.rs` — whole-graph aggregates for `map` and the web UI
//! - `pins.rs`      — `pinned_resolutions`: confirmed resolutions
//! - `meta.rs`      — which Idari version built the index
//! - `http.rs`      — `http_routes`/`http_calls`: URLs served and requested
//!
//! Edge cases handled:
//! - Write-ahead logging ("WAL" mode) is on, so reading with `explain`
//!   while `index` is writing neither blocks nor corrupts anything.
//! - `files.path` is repo-relative and forward-slash-normalized, so the
//!   index is portable across a clone and stable across OS path styles.
//! - Foreign keys with `ON DELETE CASCADE` so `clear_file` can never leave
//!   orphaned spans/edges/import bindings behind.
//! - `attrs`/`effects` are stored as small serialized strings (JSON / CSV)
//!   rather than new tables — the sets are always read whole, never queried
//!   by individual member, so normalizing them would only add join cost.

mod analytics;
mod files;
mod graph;
mod http;
mod imports;
mod mentions;
mod meta;
mod pins;
mod rows;
mod schema;
#[cfg(test)]
mod store_tests;

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::Connection;

pub use files::FileRecord;
pub use http::{HttpRow, HttpSide, NewHttpRow};
pub use mentions::MentionKind;
pub use meta::IDARI_VERSION;
pub use pins::PinnedResolution;

/// The index: one SQLite database under `.idari/`.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (creating if absent) `<idari_dir>/index.db` and ensures schema.
    pub fn open(idari_dir: &Path) -> Result<Self> {
        // `.idari/` is a local cache, never something to commit. A `*`
        // ignore inside it (as ruff and pytest do for their caches) keeps
        // it out of `git status` with no edit to the project's own
        // `.gitignore`. Best-effort: a read-only checkout still indexes.
        let ignore = idari_dir.join(".gitignore");
        if !ignore.exists() {
            let _ = std::fs::write(&ignore, "# Idari's local index. Safe to delete.\n*\n");
        }
        let db_path = idari_dir.join("index.db");
        let conn = Connection::open(&db_path)
            .with_context(|| format!("opening index at {}", db_path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // A cache that can always be rebuilt: WAL + NORMAL is crash-safe
        // for the database file and skips an fsync per commit.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::with_connection(conn)
    }

    /// Runs `f` as one transaction: committed if it returns `Ok`, rolled
    /// back otherwise. Indexing writes ~10 rows per symbol; one commit for
    /// all of them instead of one each is the difference between seconds
    /// and minutes.
    pub fn transaction<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN")?;
        match f() {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    /// A throwaway index: tests, and `changes` graphing a git snapshot.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::with_connection(conn)
    }

    /// Wraps a connection and makes sure every table exists.
    fn with_connection(conn: Connection) -> Result<Self> {
        let store = Store { conn };
        store.init_schema()?;
        Ok(store)
    }
}
