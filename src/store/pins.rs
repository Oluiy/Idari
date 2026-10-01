//! The `pinned_resolutions` table: Idari's deterministic "learning" — a
//! permanent, auditable memory of confirmed resolutions (docs/ROADMAP.md,
//! Year 1 Q1). See the schema comment in `schema.rs` for why it's keyed by
//! (caller, ref_name) rather than by name alone.

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};

use crate::graph::{GraphStore, SymbolId};

use super::Store;

/// One confirmed resolution.
pub struct PinnedResolution {
    pub caller_symbol_id: SymbolId,
    pub ref_name: String,
    pub target_symbol_id: SymbolId,
    pub reason: Option<String>,
}

impl Store {
    /// Records a confirmed resolution. Upserts rather than inserts, so
    /// correcting a pin is just pinning again with a different target.
    pub fn upsert_pin(&self, pin: &PinnedResolution, set_at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO pinned_resolutions(caller_symbol_id, ref_name, target_symbol_id, reason, set_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(caller_symbol_id, ref_name) DO UPDATE SET
                target_symbol_id = excluded.target_symbol_id,
                reason = excluded.reason,
                set_at = excluded.set_at",
            params![pin.caller_symbol_id, pin.ref_name, pin.target_symbol_id, pin.reason, set_at],
        )?;
        Ok(())
    }

    /// Checked before any guessing tier runs. A pin whose target has since
    /// been deleted is treated as absent — degrades to the normal tiers
    /// instead of fabricating an edge to nothing.
    pub fn find_pin(&self, caller_symbol_id: &str, ref_name: &str) -> Result<Option<SymbolId>> {
        let target: Option<String> = self
            .conn
            .query_row(
                "SELECT target_symbol_id FROM pinned_resolutions WHERE caller_symbol_id = ?1 AND ref_name = ?2",
                params![caller_symbol_id, ref_name],
                |r| r.get(0),
            )
            .optional()
            .context("looking up pinned resolution")?;
        let Some(target) = target else {
            return Ok(None);
        };
        Ok(self.get(&target)?.map(|_| target))
    }

    /// Every pin, for `idari pins` — nothing pinned is ever invisible.
    pub fn list_pins(&self) -> Result<Vec<PinnedResolution>> {
        let mut stmt = self.conn.prepare(
            "SELECT caller_symbol_id, ref_name, target_symbol_id, reason FROM pinned_resolutions ORDER BY set_at",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PinnedResolution {
                caller_symbol_id: r.get(0)?,
                ref_name: r.get(1)?,
                target_symbol_id: r.get(2)?,
                reason: r.get(3)?,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()
            .context("listing pins")
    }
}
