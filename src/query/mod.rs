//! Reading the graph: who calls what, and what a change would reach.
//! Talks only to the `GraphStore` trait, never to SQLite directly, so these
//! tests run against an in-memory store with no database involved. `map` is the one
//! exception (see its own module doc) since it's a leaf feature that
//! genuinely needs `Store`-specific aggregate queries.

pub mod effects;
pub mod html_handlers;
pub mod http;
pub mod map;
pub mod patterns;
pub mod tour;
pub mod untyped;
pub mod via_interface;

use std::collections::HashSet;

use anyhow::Result;
use serde::Serialize;

use crate::graph::{Edge, GraphStore, Symbol, SymbolId};
use crate::store::Store;

/// One symbol `explain` found: callers, callees, effects and HTTP links.
#[derive(Serialize)]
pub struct ExplainMatch {
    pub symbol: Symbol,
    pub callers: Vec<(Edge, Symbol)>,
    pub callees: Vec<(Edge, Symbol)>,
    /// Its own effects plus those reached through certain calls, each with
    /// where it comes from (see `effects.rs`).
    pub effects: Vec<effects::EffectSource>,
    /// When some of `callers` came through a receiver Idari couldn't type
    /// (see `untyped.rs`), how they were attributed to this symbol.
    pub untyped_callers_reason: Option<String>,
    /// The route attribute (`HttpGet`, `router.get`) when this is an HTTP
    /// endpoint: the web framework calls it, even with no callers in code.
    pub route: Option<String>,
    /// Frontend calls reaching this route handler over HTTP, matched by
    /// URL (`http.rs`): never edges, always shown tagged `[http]`.
    pub http_callers: Vec<http::HttpLink>,
    /// Routes this symbol's own HTTP requests reach.
    pub http_calls: Vec<http::HttpLink>,
}

/// Every symbol with the searched name (never just the first).
#[derive(Serialize)]
pub struct ExplainResult {
    pub query: String,
    pub matches: Vec<ExplainMatch>,
    /// Patterns, when attributing untyped callers needed them: kept so
    /// the pattern-role lines don't detect them a second time.
    #[serde(skip)]
    pub patterns: Option<patterns::Patterns>,
}

/// Bare-name lookup. Ambiguous names return every candidate rather than
/// guessing which one the user meant (ARCHITECTURE.md §4.1) — the caller
/// (render/) is responsible for presenting all of them clearly, never
/// silently picking the first.
pub fn explain(store: &Store, name: &str) -> Result<ExplainResult> {
    let mut matches = Vec::new();
    let mut families = None; // computed once, only if some match needs it
    let http = http::report(store)?;
    for symbol in store.find_by_name(name)? {
        let mut callers = store.callers(&symbol.id)?;
        let callees = store.callees(&symbol.id)?;
        let effects = effects::traced_effects(store, &symbol)?;

        let mut untyped_callers_reason = None;
        if let Some(found) = via_interface::interface_callers(store, &symbol)? {
            callers.extend(found.callers);
            untyped_callers_reason = Some(found.reason);
        }
        if !store.dynamic_callers(&symbol.name)?.is_empty() {
            if families.is_none() {
                families = Some(patterns::detect_in_store(store, false)?);
            }
            let found = untyped::untyped_callers(store, &symbol, families.as_ref().unwrap())?;
            if let Some(found) = found {
                callers.extend(found.callers);
                untyped_callers_reason = Some(match untyped_callers_reason {
                    Some(first) => format!("{first}; {}", found.reason),
                    None => found.reason,
                });
            }
        }
        let route = symbol
            .attrs
            .iter()
            .find(|a| a.is_route())
            .map(|a| a.name.clone());
        let (http_callers, http_calls) = http.for_symbol(&symbol.id);
        matches.push(ExplainMatch {
            route,
            http_callers,
            http_calls,
            symbol,
            callers,
            callees,
            effects,
            untyped_callers_reason,
        });
    }
    Ok(ExplainResult {
        query: name.to_string(),
        matches,
        patterns: families,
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
