//! **Command** dispatch (Behavioural): one place routing a request to one
//! of several handlers.
//!
//! Rules:
//! - *By calls*: one function calling `MIN_HANDLERS` (3)+ free functions
//!   that share a name, each in its own module, all under one parent
//!   (`main` -> `commands::index::run`, `commands::map::run`, ...). Free
//!   functions only, which keeps it distinct from a Strategy family (whose
//!   members are methods on types).
//! - *By table*: a lookup table (`COMMANDS = {"index": index.run, ...}`)
//!   whose entries resolve to `MIN_HANDLERS`+ functions or strategy
//!   objects (`Registers` edges, see `lang/tables.rs`). Entries that
//!   resolve to nothing callable never count, so a config object can't
//!   pass as a dispatch table.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::graph::{Confidence, EdgeKind, Symbol, SymbolKind};

use super::context::{Ctx, SymbolRef};

/// Fewest handlers for something to count as dispatch.
const MIN_HANDLERS: usize = 3;

/// One place that picks which handler runs, by name or key.
#[derive(Serialize, Clone)]
pub struct Dispatch {
    /// The dispatching function, or the table (constant) holding handlers.
    pub at: SymbolRef,
    pub via: DispatchVia,
    /// The name every handler shares (`run`), when they share one.
    pub handler: Option<String>,
    pub handlers: Vec<SymbolRef>,
    /// The module every handler's module sits under (`crate::commands`),
    /// when they're laid out one module each under one parent.
    pub parent: Option<String>,
    pub confidence: Confidence,
}

/// How dispatch happens: a call per handler, or a lookup table.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum DispatchVia {
    /// Direct calls, one per handler.
    Calls,
    /// A table of handler references, called by key.
    Table,
}

/// Finds dispatch through calls and through tables.
pub(super) fn detect(cx: &Ctx) -> Vec<Dispatch> {
    let mut out = by_calls(cx);
    out.extend(by_table(cx));
    out
}

/// Functions calling several same-named handlers on different types.
fn by_calls(cx: &Ctx) -> Vec<Dispatch> {
    // caller -> handler name -> (distinct targets, weakest confidence)
    type Groups<'a> = HashMap<&'a str, (HashMap<&'a str, &'a Symbol>, Confidence)>;
    let mut by_caller: HashMap<&str, Groups> = HashMap::new();
    for e in cx.edges.iter().filter(|e| e.kind == EdgeKind::Calls) {
        let (Some(caller), Some(target)) = (cx.get(&e.src), cx.get(&e.dst)) else {
            continue;
        };
        if target.kind != SymbolKind::Function || !cx.keep(caller) || !cx.keep(target) {
            continue;
        }
        let group = by_caller
            .entry(caller.id.as_str())
            .or_default()
            .entry(target.name.as_str())
            .or_insert_with(|| (HashMap::new(), Confidence::Exact));
        group.0.insert(target.id.as_str(), target);
        group.1 = group.1.min(e.confidence);
    }

    let mut out: Vec<Dispatch> = by_caller
        .into_iter()
        .filter_map(|(caller, groups)| {
            groups
                .into_iter()
                .filter_map(|(name, (targets, confidence))| {
                    if targets.len() < MIN_HANDLERS {
                        return None;
                    }
                    let parent = layout(&targets)?; // one module each, one parent
                    Some(Dispatch {
                        at: SymbolRef::of(cx.get(caller)?),
                        via: DispatchVia::Calls,
                        handler: Some(name.to_string()),
                        handlers: sorted_refs(&targets),
                        parent: Some(parent),
                        confidence,
                    })
                })
                .max_by_key(|d| d.handlers.len())
        })
        .collect();
    out.sort_by(|a, b| {
        b.handlers
            .len()
            .cmp(&a.handlers.len())
            .then_with(|| a.at.qualified.cmp(&b.at.qualified))
    });
    out
}

/// Tables (constants) holding several handlers.
fn by_table(cx: &Ctx) -> Vec<Dispatch> {
    // Objects implementing an interface (`const rustChecker: Checker = {..}`)
    // are strategies too: `CHECKERS[name].run()` dispatches just the same.
    let implementers: HashSet<&str> = cx
        .edges
        .iter()
        .filter(|e| matches!(e.kind, EdgeKind::Implements | EdgeKind::Extends))
        .map(|e| e.src.as_str())
        .collect();
    let mut tables: HashMap<&str, (HashMap<&str, &Symbol>, Confidence)> = HashMap::new();
    for e in cx.edges.iter().filter(|e| e.kind == EdgeKind::Registers) {
        let (Some(table), Some(target)) = (cx.get(&e.src), cx.get(&e.dst)) else {
            continue;
        };
        let callable = matches!(target.kind, SymbolKind::Function | SymbolKind::Method);
        let strategy = implementers.contains(target.id.as_str());
        if !(callable || strategy) || !cx.keep(table) || !cx.keep(target) {
            continue;
        }
        let entry = tables
            .entry(table.id.as_str())
            .or_insert_with(|| (HashMap::new(), Confidence::Exact));
        entry.0.insert(target.id.as_str(), target);
        entry.1 = entry.1.min(e.confidence);
    }

    tables
        .into_iter()
        .filter(|(_, (targets, _))| targets.len() >= MIN_HANDLERS)
        .filter_map(|(table, (targets, confidence))| {
            let names: HashSet<&str> = targets.values().map(|t| t.name.as_str()).collect();
            Some(Dispatch {
                at: SymbolRef::of(cx.get(table)?),
                via: DispatchVia::Table,
                handler: (names.len() == 1)
                    .then(|| names.into_iter().next().unwrap_or_default().to_string()),
                handlers: sorted_refs(&targets),
                parent: layout(&targets),
                confidence,
            })
        })
        .collect()
}

/// The shared parent module when handlers sit one module each under it.
fn layout(targets: &HashMap<&str, &Symbol>) -> Option<String> {
    let modules: HashSet<&str> = targets.values().map(|t| t.module_path.as_str()).collect();
    let parents: HashSet<&str> = modules.iter().map(|m| parent_module(m)).collect();
    let one_module_each = modules.len() == targets.len();
    (one_module_each && parents.len() == 1)
        .then(|| parents.into_iter().next().unwrap_or_default().to_string())
        .filter(|p| !p.is_empty())
}

/// The targets as references, sorted by name.
fn sorted_refs(targets: &HashMap<&str, &Symbol>) -> Vec<SymbolRef> {
    let mut refs: Vec<SymbolRef> = targets.values().map(|t| SymbolRef::of(t)).collect();
    refs.sort_by(|a, b| a.qualified.cmp(&b.qualified));
    refs
}

/// `crate::commands::index` -> `crate::commands`; `pkg.sub.mod` ->
/// `pkg.sub`; `internal/proxy` -> `internal`.
pub(super) fn parent_module(module: &str) -> &str {
    ["::", ".", "/"]
        .iter()
        .filter_map(|sep| module.rfind(sep))
        .max()
        .map_or("", |i| &module[..i])
}
