//! SQLite-backed persistence at `<repo>/.idari/index.db`, and the
//! `GraphStore` implementation `src/query/` depends on (DIP, ARCHITECTURE.md
//! §7) rather than depending on `rusqlite` directly.
//!
//! Layout — one file per table or concern:
//! - `schema.rs`    — every table, in one place
//! - `files.rs`     — `files`: what's indexed, hashes for incremental runs
//! - `rows.rs`      — row ↔ `Symbol` mapping, shared by every read path
//! - `graph.rs`     — the `GraphStore` impl (symbols, spans, edges)
//! - `imports.rs`   — `imports_raw`: per-name import bindings
//! - `analytics.rs` — whole-graph aggregates for `map` and the web UI
//! - `pins.rs`      — `pinned_resolutions`: confirmed resolutions
//!
//! Edge cases handled:
//! - WAL mode, so a concurrent `explain` read while `index` is writing
//!   doesn't block or corrupt (ARCHITECTURE.md §5).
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
mod imports;
mod pins;
mod rows;
mod schema;
#[cfg(test)]
mod tests;

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::Connection;

pub use files::FileRecord;
pub use pins::PinnedResolution;

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (creating if absent) `<idari_dir>/index.db` and ensures schema.
    pub fn open(idari_dir: &Path) -> Result<Self> {
        let db_path = idari_dir.join("index.db");
        let conn = Connection::open(&db_path)
            .with_context(|| format!("opening index at {}", db_path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::with_connection(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::with_connection(conn)
    }

    fn with_connection(conn: Connection) -> Result<Self> {
        let store = Store { conn };
        store.init_schema()?;
        Ok(store)
    }
}
