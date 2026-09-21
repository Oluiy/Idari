//! Row ↔ struct mapping: turning a `symbols` row plus its `spans` back into
//! a `Symbol`. Every read path that returns a `Symbol` goes through here,
//! so the column order lives in exactly one place.

use anyhow::Result;
use rusqlite::{params, OptionalExtension};

use crate::graph::{Attr, EffectSet, Span, Symbol, SymbolKind, Visibility};

use super::Store;

impl Store {
    pub(super) fn row_to_symbol(&self, id: &str) -> Result<Option<Symbol>> {
        let base = self
            .conn
            .query_row(
                "SELECT name, qualified, module_path, kind, arity, param_hash, container,
                        visibility, signature, doc, attrs, effects
                 FROM symbols WHERE id = ?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, String>(11)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            name,
            qualified,
            module_path,
            kind,
            arity,
            param_hash,
            container,
            visibility,
            signature,
            doc,
            attrs_json,
            effects_str,
        )) = base
        else {
            return Ok(None);
        };

        let mut stmt = self
            .conn
            .prepare("SELECT f.path, s.start_line, s.start_col, s.end_line, s.end_col FROM spans s JOIN files f ON f.id = s.file_id WHERE s.symbol_id = ?1")?;
        let spans = stmt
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

        let attrs: Vec<Attr> = serde_json::from_str(&attrs_json).unwrap_or_default();

        Ok(Some(Symbol {
            id: id.to_string(),
            name,
            qualified,
            module_path,
            kind: SymbolKind::from_str(&kind),
            arity: arity.map(|a| a as u8),
            param_hash,
            container,
            spans,
            visibility: Visibility::from_str(&visibility),
            signature,
            doc,
            attrs,
            effects: EffectSet::from_db_string(&effects_str),
        }))
    }

    /// Resolves a list of ids to full symbols, skipping any that vanished.
    pub(super) fn symbols_by_ids(&self, ids: Vec<String>) -> Result<Vec<Symbol>> {
        ids.into_iter()
            .filter_map(|id| self.row_to_symbol(&id).transpose())
            .collect()
    }
}
