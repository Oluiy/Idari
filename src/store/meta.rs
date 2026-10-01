//! The `meta` table's facts about the index itself: which Idari version
//! built it. A different version may extract more (new link kinds, fixed
//! bugs), so `idari index` rebuilds everything when they differ, and other
//! commands warn that results may be out of date.

use anyhow::Result;
use rusqlite::{params, OptionalExtension};

use super::Store;

/// This binary's version: what `indexed_by` is compared against.
pub const IDARI_VERSION: &str = env!("CARGO_PKG_VERSION");

impl Store {
    /// The Idari version that last indexed this repo (`None`: never, or a
    /// version from before this was recorded).
    pub fn indexed_by(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'indexed_by'", [], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Records that this binary built the index: call after a full index.
    pub fn set_indexed_by_this_version(&self) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES ('indexed_by', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![IDARI_VERSION],
        )?;
        Ok(())
    }

    /// Whether this index was built by another Idari version (or an older
    /// one that didn't record it) and so needs a full rebuild.
    pub fn built_by_other_version(&self) -> Result<bool> {
        Ok(self.file_count()? > 0 && self.indexed_by()?.as_deref() != Some(IDARI_VERSION))
    }
}
