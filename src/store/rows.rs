//! Row ↔ struct mapping: turning a `symbols` row plus its `spans` back into
//! a `Symbol`. Every read path that returns a `Symbol` goes through here,
//! so the column order lives in exactly one place.

use anyhow::Result;
use rusqlite::{params, OptionalExtension, Row};

use crate::graph::{Attr, EffectSet, Span, Symbol, SymbolKind, Visibility};

use super::Store;

/// The `symbols` columns `symbol_from_row` reads, in its order.
pub(super) const SYMBOL_COLUMNS: &str = "name, qualified, module_path, kind, arity, param_hash, \
     container, visibility, signature, doc, attrs, effects";

/// A `Symbol` (without spans) from `SYMBOL_COLUMNS` starting at column `at`.
pub(super) fn symbol_from_row(r: &Row, at: usize, id: String) -> rusqlite::Result<Symbol> {
    let attrs: String = r.get(at + 10)?;
    Ok(Symbol {
        id,
        name: r.get(at)?,
        qualified: r.get(at + 1)?,
        module_path: r.get(at + 2)?,
        kind: SymbolKind::from_str(&r.get::<_, String>(at + 3)?),
        arity: r.get::<_, Option<i64>>(at + 4)?.map(|a| a as u8),
        param_hash: r.get(at + 5)?,
        container: r.get(at + 6)?,
        spans: Vec::new(),
        visibility: Visibility::from_str(&r.get::<_, String>(at + 7)?),
        signature: r.get(at + 8)?,
        doc: r.get(at + 9)?,
        attrs: serde_json::from_str::<Vec<Attr>>(&attrs).unwrap_or_default(),
        effects: EffectSet::from_db_string(&r.get::<_, String>(at + 11)?),
    })
}

impl Store {
    /// Reads one symbol (with its spans) by id.
    pub(super) fn row_to_symbol(&self, id: &str) -> Result<Option<Symbol>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {SYMBOL_COLUMNS} FROM symbols WHERE id = ?1"
        ))?;
        let Some(mut symbol) = stmt
            .query_row(params![id], |r| symbol_from_row(r, 0, id.to_string()))
            .optional()?
        else {
            return Ok(None);
        };
        let mut stmt = self
            .conn
            .prepare_cached("SELECT f.path, s.start_line, s.start_col, s.end_line, s.end_col FROM spans s JOIN files f ON f.id = s.file_id WHERE s.symbol_id = ?1")?;
        symbol.spans = stmt
            .query_map(params![id], |r| {
                Ok(Span {
                    file: r.get(0)?,
                    start_line: r.get(1)?,
                    start_col: r.get(2)?,
                    end_line: r.get(3)?,
                    end_col: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(symbol))
    }

    /// Resolves a list of ids to full symbols, skipping any that vanished.
    pub(crate) fn symbols_by_ids(&self, ids: Vec<String>) -> Result<Vec<Symbol>> {
        ids.into_iter()
            .filter_map(|id| self.row_to_symbol(&id).transpose())
            .collect()
    }
}
