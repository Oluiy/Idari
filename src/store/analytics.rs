//! Whole-graph aggregate queries for `idari map` (src/query/map.rs) and the
//! web UI's graph view. Kept as concrete `Store` methods rather than added
//! to `GraphStore`: these are leaf features with one consumer each, not a
//! seam other layers need to swap.

use std::collections::HashMap;

use anyhow::{Context, Result};

use crate::graph::{Confidence, Edge, EdgeKind, Symbol, SymbolId};

use super::Store;

impl Store {
    /// Every symbol in the index. Fine as one query for v1-scale repos;
    /// revisit if a real repo's symbol count ever makes this slow.
    pub fn all_symbols(&self) -> Result<Vec<Symbol>> {
        let mut stmt = self.conn.prepare("SELECT id FROM symbols")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.symbols_by_ids(ids)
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
    pub fn all_edges(&self) -> Result<Vec<Edge>> {
        let mut stmt = self
            .conn
            .prepare("SELECT src, dst, kind, confidence FROM edges")?;
        let rows = stmt.query_map([], |r| {
            Ok(Edge {
                src: r.get(0)?,
                dst: r.get(1)?,
                kind: EdgeKind::from_str(&r.get::<_, String>(2)?),
                confidence: Confidence::from_str(&r.get::<_, String>(3)?),
                via: None,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()
            .context("listing all edges")
    }
}
