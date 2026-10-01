//! Whole-graph aggregate queries for `idari map` (src/query/map.rs) and the
//! web UI's graph view. Kept as concrete `Store` methods rather than added
//! to `GraphStore`: these are leaf features with one consumer each, not a
//! seam other layers need to swap.

use std::collections::HashMap;

use anyhow::{Context, Result};

use crate::graph::{Confidence, Edge, EdgeKind, Span, Symbol, SymbolId};

use super::rows::{symbol_from_row, SYMBOL_COLUMNS};
use super::Store;

impl Store {
    /// Every symbol in the index, in two queries (symbols, then all spans)
    /// rather than two per symbol: pattern detection loads the whole graph
    /// on every `explain`, so this must stay fast on 10k+ symbols.
    pub fn all_symbols(&self) -> Result<Vec<Symbol>> {
        let mut spans: HashMap<String, Vec<Span>> = HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT s.symbol_id, f.path, s.start_line, s.start_col, s.end_line, s.end_col
             FROM spans s JOIN files f ON f.id = s.file_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Span {
                    file: r.get(1)?,
                    start_line: r.get(2)?,
                    start_col: r.get(3)?,
                    end_line: r.get(4)?,
                    end_col: r.get(5)?,
                },
            ))
        })?;
        for row in rows {
            let (id, span) = row?;
            spans.entry(id).or_default().push(span);
        }
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT id, {SYMBOL_COLUMNS} FROM symbols"))?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            symbol_from_row(r, 1, id)
        })?;
        rows.map(|row| {
            let mut s = row?;
            s.spans = spans.remove(&s.id).unwrap_or_default();
            Ok(s)
        })
        .collect()
    }

    /// Fan-in per symbol (how many edges point at it) — one aggregate query
    /// rather than N `callers()` calls.
    pub fn fan_in_counts(&self) -> Result<HashMap<SymbolId, i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT dst, COUNT(*) FROM edges GROUP BY dst")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()
            .context("counting fan-in")
    }

    /// Distinct (source module, destination module) pairs — the graph
    /// `map`'s cycle detector walks. `Exact`-confidence edges only: a
    /// reported *architectural cycle* ("these two services depend on each
    /// other") is a big claim, and a `[guess]` edge is exactly the kind of
    /// cross-module false positive that fabricates one (two services each
    /// defining an `IRepository`, cross-matched by name). `explain` still
    /// shows guesses, clearly tagged, because a single symbol-level maybe is
    /// a small claim.
    pub fn module_edges(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT s.module_path, d.module_path
             FROM edges e
             JOIN symbols s ON s.id = e.src
             JOIN symbols d ON d.id = e.dst
             WHERE s.module_path != d.module_path AND e.confidence = 'exact'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()
            .context("listing module edges")
    }

    /// Every edge, raw — what the web UI's graph view renders. The UI caps
    /// how many it draws (web/graph.js).
    /// Every edge, with its call site (`via`) so a finding can point at the
    /// exact line (`changes`' pattern-conformance checks need that).
    pub fn all_edges(&self) -> Result<Vec<Edge>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.src, e.dst, e.kind, e.confidence, f.path, e.via_line
             FROM edges e LEFT JOIN files f ON f.id = e.via_file",
        )?;
        let rows = stmt.query_map([], |r| {
            let via = r
                .get::<_, Option<String>>(4)?
                .zip(r.get::<_, Option<u32>>(5)?)
                .map(|(file, line)| crate::graph::Span {
                    file,
                    start_line: line,
                    start_col: 0,
                    end_line: line,
                    end_col: 0,
                });
            Ok(Edge {
                src: r.get(0)?,
                dst: r.get(1)?,
                kind: EdgeKind::from_str(&r.get::<_, String>(2)?),
                confidence: Confidence::from_str(&r.get::<_, String>(3)?),
                via,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()
            .context("listing all edges")
    }
}
