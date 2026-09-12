//! Read-side traversal: callers, callees, blast radius. Depends only on the
//! `GraphStore` trait (DIP, ARCHITECTURE.md §7) — testable with an
//! in-memory store and no SQLite in the test binary. `map` is the one
//! exception (see its own module doc) since it's a leaf feature that
//! genuinely needs `Store`-specific aggregate queries.

pub mod map;

use std::collections::HashSet;

use anyhow::Result;
use serde::Serialize;

use crate::graph::{Edge, GraphStore, Symbol, SymbolId};

#[derive(Serialize)]
pub struct ExplainMatch {
    pub symbol: Symbol,
    pub callers: Vec<(Edge, Symbol)>,
    pub callees: Vec<(Edge, Symbol)>,
}

#[derive(Serialize)]
pub struct ExplainResult {
    pub query: String,
    pub matches: Vec<ExplainMatch>,
}

/// Bare-name lookup. Ambiguous names return every candidate rather than
/// guessing which one the user meant (ARCHITECTURE.md §4.1) — the caller
/// (render/) is responsible for presenting all of them clearly, never
/// silently picking the first.
pub fn explain(store: &dyn GraphStore, name: &str) -> Result<ExplainResult> {
    let mut matches = Vec::new();
    for symbol in store.find_by_name(name)? {
        let callers = store.callers(&symbol.id)?;
        let callees = store.callees(&symbol.id)?;
        matches.push(ExplainMatch {
            symbol,
            callers,
            callees,
        });
    }
    Ok(ExplainResult {
        query: name.to_string(),
        matches,
    })
}

/// Every symbol transitively reachable from `id` via outgoing edges, up to
/// `max_depth` hops — the "what breaks if I change this" question
/// `--level architect` answers. Depth-capped rather than just dedup-capped:
/// a hub symbol's blast radius can otherwise reach a large fraction of the
/// codebase, which stops being useful information past a few hops.
pub fn blast_radius(store: &dyn GraphStore, id: &SymbolId, max_depth: u32) -> Result<Vec<Symbol>> {
    let mut seen: HashSet<SymbolId> = HashSet::new();
    seen.insert(id.clone());
    let mut frontier = vec![id.clone()];
    let mut out = Vec::new();
    for _ in 0..max_depth {
        let mut next = Vec::new();
        for cur in &frontier {
            for (_, callee) in store.callees(cur)? {
                if seen.insert(callee.id.clone()) {
                    next.push(callee.id.clone());
                    out.push(callee);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    Ok(out)
}
