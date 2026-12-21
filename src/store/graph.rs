//! Where the `GraphStore` trait is implemented. Everything that reads or
//! writes the symbol graph goes through here, so this is the only file that
//! knows the graph lives in SQLite. Import-binding persistence is delegated to
//! `imports.rs` to keep this file about symbols and edges.

use anyhow::{Context, Result};
use rusqlite::params;

use crate::graph::{Confidence, Edge, EdgeKind, GraphStore, ImportBinding, Span, Symbol, SymbolId};

use super::Store;

/// Which end of an edge a lookup is anchored on.
enum Direction {
    /// Edges pointing *at* the symbol — its callers.
    Incoming,
    /// Edges leaving the symbol — its callees.
    Outgoing,
}

impl Store {
    /// Shared body of `callers`/`callees`: the two differ only in which
    /// column is the anchor and which is the "other" symbol.
    fn edges_for(&self, id: &SymbolId, dir: Direction) -> Result<Vec<(Edge, Symbol)>> {
        // The call site (`via`) is stored as a file id + line; joined back to
        // a path here so callers can say *where* the call is, not only who
        // makes it.
        let sql = match dir {
            Direction::Incoming => {
                "SELECT e.src, e.kind, e.confidence, f.path, e.via_line
                 FROM edges e LEFT JOIN files f ON f.id = e.via_file WHERE e.dst = ?1"
            }
            Direction::Outgoing => {
                "SELECT e.dst, e.kind, e.confidence, f.path, e.via_line
                 FROM edges e LEFT JOIN files f ON f.id = e.via_file WHERE e.src = ?1"
            }
        };
        let mut stmt = self.conn.prepare_cached(sql)?;
        let rows = stmt
            .query_map(params![id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<u32>>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut out = Vec::new();
        for (other, kind, confidence, via_file, via_line) in rows {
            let via = via_file.zip(via_line).map(|(file, line)| Span {
                file,
                start_line: line,
                start_col: 0,
                end_line: line,
                end_col: 0,
            });
            let Some(sym) = self.row_to_symbol(&other)? else {
                continue;
            };
            let (src, dst) = match dir {
                Direction::Incoming => (other, id.clone()),
                Direction::Outgoing => (id.clone(), other),
            };
            out.push((
                Edge {
                    src,
                    dst,
                    kind: EdgeKind::from_str(&kind),
                    confidence: Confidence::from_str(&confidence),
                    via,
                },
                sym,
            ));
        }
        Ok(out)
    }

    /// The ids a one-parameter query returns.
    fn ids_where(&self, sql: &str, value: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(sql)?;
        let ids = stmt
            .query_map(params![value], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }
}

impl GraphStore for Store {
    fn upsert_symbol(&self, symbol: &Symbol) -> Result<()> {
        let attrs_json = serde_json::to_string(&symbol.attrs)?;
        self.conn.execute(
            "INSERT INTO symbols(id, name, qualified, module_path, kind, arity, param_hash,
                                  container, visibility, signature, doc, attrs, effects)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(id) DO UPDATE SET
                name=excluded.name, qualified=excluded.qualified, module_path=excluded.module_path,
                kind=excluded.kind, arity=excluded.arity, param_hash=excluded.param_hash,
                container=excluded.container, visibility=excluded.visibility,
                signature=excluded.signature, doc=excluded.doc, attrs=excluded.attrs,
                effects=excluded.effects",
            params![
                symbol.id,
                symbol.name,
                symbol.qualified,
                symbol.module_path,
                symbol.kind.as_str(),
                symbol.arity.map(|a| a as i64),
                symbol.param_hash,
                symbol.container,
                symbol.visibility.as_str(),
                symbol.signature,
                symbol.doc,
                attrs_json,
                symbol.effects.to_db_string(),
            ],
        )?;

        // Deletes only *this file's* prior span for the symbol, not every
        // span it has — a C# `partial class` accumulates one span per file
        // across separate `upsert_symbol` calls, and a wholesale delete here
        // would wipe a sibling file's span every time one piece is
        // re-indexed. `clear_file` is scoped the same way for that reason.
        for span in &symbol.spans {
            let file_id = self
                .file_id(&span.file)?
                .with_context(|| format!("span references unindexed file {}", span.file))?;
            self.conn.execute(
                "DELETE FROM spans WHERE symbol_id = ?1 AND file_id = ?2",
                params![symbol.id, file_id],
            )?;
            self.conn.execute(
                "INSERT INTO spans(symbol_id, file_id, start_line, start_col, end_line, end_col)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    symbol.id,
                    file_id,
                    span.start_line,
                    span.start_col,
                    span.end_line,
                    span.end_col
                ],
            )?;
        }
        Ok(())
    }

    fn upsert_edge(&self, edge: &Edge) -> Result<()> {
        let (via_file, via_line) = match &edge.via {
            Some(span) => (self.file_id(&span.file)?, Some(span.start_line)),
            None => (None, None),
        };
        self.conn.execute(
            "INSERT INTO edges(src, dst, kind, confidence, via_file, via_line) VALUES (?1,?2,?3,?4,?5,?6)",
            params![edge.src, edge.dst, edge.kind.as_str(), edge.confidence.as_str(), via_file, via_line],
        )?;
        Ok(())
    }

    fn clear_file(&self, file: &str) -> Result<()> {
        let Some(file_id) = self.file_id(file)? else {
            return Ok(());
        };
        // Symbols whose *only* span is in this file are fully removed
        // (cascades to their spans/edges); a symbol with spans elsewhere
        // too (partial class) just loses this file's span.
        // Every query here is index-backed (spans by file and by symbol,
        // edges by via_file): this runs once per changed file, so a scan
        // of a whole table here made a full index of 1k files take minutes.
        // Edges of a deleted symbol go by `ON DELETE CASCADE`.
        self.conn.execute(
            "DELETE FROM symbols WHERE id IN (
                SELECT s.symbol_id FROM spans s WHERE s.file_id = ?1
                AND NOT EXISTS (
                    SELECT 1 FROM spans o WHERE o.symbol_id = s.symbol_id AND o.file_id != ?1
                )
             )",
            params![file_id],
        )?;
        self.conn
            .execute("DELETE FROM spans WHERE file_id = ?1", params![file_id])?;
        self.conn
            .execute("DELETE FROM edges WHERE via_file = ?1", params![file_id])?;
        Ok(())
    }

    fn find_by_name(&self, name: &str) -> Result<Vec<Symbol>> {
        let ids = self.ids_where("SELECT id FROM symbols WHERE name = ?1", name)?;
        self.symbols_by_ids(ids)
    }

    fn get(&self, id: &SymbolId) -> Result<Option<Symbol>> {
        self.row_to_symbol(id)
    }

    fn callers(&self, id: &SymbolId) -> Result<Vec<(Edge, Symbol)>> {
        self.edges_for(id, Direction::Incoming)
    }

    fn callees(&self, id: &SymbolId) -> Result<Vec<(Edge, Symbol)>> {
        self.edges_for(id, Direction::Outgoing)
    }

    fn symbols_named_in_module(&self, module_path: &str, name: &str) -> Result<Vec<Symbol>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id FROM symbols WHERE module_path = ?1 AND name = ?2")?;
        let ids = stmt
            .query_map(params![module_path, name], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.symbols_by_ids(ids)
    }

    fn upsert_import_binding(&self, binding: &ImportBinding) -> Result<()> {
        self.insert_import_binding(binding)
    }

    fn clear_imports_of_file(&self, file: &str) -> Result<()> {
        self.delete_imports_of_file(file)
    }

    fn find_import_binding(&self, file: &str, local_name: &str) -> Result<Option<ImportBinding>> {
        self.import_binding_for(file, local_name)
    }

    fn wildcard_imports_of(&self, file: &str) -> Result<Vec<ImportBinding>> {
        self.wildcard_bindings_of(file)
    }
}
