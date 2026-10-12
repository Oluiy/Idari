//! **Facade** (Structural): one simple front for several subsystems, so
//! callers use it instead of reaching into each one.
//!
//! Rule, all four must hold:
//! 1. a type with `MIN_METHODS` (3)+ methods,
//! 2. whose methods call (resolved calls) into `MIN_SUBSYSTEMS` (3)+
//!    modules other than its own,
//! 3. used by `MIN_CLIENTS` (2)+ callers from other modules,
//! 4. most of which (more than half) do *not* also call those subsystems
//!    directly: they go through the front, which is the whole point.
//!
//! Always `Likely`: "front" is an interpretation of the call graph, and a
//! large orchestrating type can look the same.

use std::collections::HashSet;

use serde::Serialize;

use crate::graph::{Confidence, EdgeKind, SymbolKind};

use super::context::{Ctx, SymbolRef};

/// Fewest public methods a facade has.
const MIN_METHODS: usize = 3;
/// Fewest modules it calls into.
const MIN_SUBSYSTEMS: usize = 3;
/// Fewest callers it has.
const MIN_CLIENTS: usize = 2;

/// A type that gives one simple entry into several modules.
#[derive(Serialize, Clone)]
pub struct Facade {
    pub at: SymbolRef,
    /// Module paths it fronts.
    pub subsystems: Vec<String>,
    /// Callers from other modules that go through it.
    pub clients: Vec<SymbolRef>,
    pub confidence: Confidence,
}

/// Finds facades: types many callers use to reach several modules.
pub(super) fn detect(cx: &Ctx) -> Vec<Facade> {
    let resolved =
        |kind: EdgeKind, c: Confidence| kind == EdgeKind::Calls && c != Confidence::Guess;
    let mut out = Vec::new();
    for class in cx
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Class && cx.keep(s))
    {
        let methods = cx.methods(&class.id);
        if methods.len() < MIN_METHODS {
            continue;
        }
        let method_ids: HashSet<&str> = methods.iter().map(|m| m.id.as_str()).collect();

        // (2) modules its methods call into.
        let subsystems: HashSet<&str> = cx
            .edges
            .iter()
            .filter(|e| resolved(e.kind, e.confidence) && method_ids.contains(e.src.as_str()))
            .filter_map(|e| cx.get(&e.dst))
            .map(|t| t.module_path.as_str())
            .filter(|m| *m != class.module_path)
            .collect();
        if subsystems.len() < MIN_SUBSYSTEMS {
            continue;
        }

        // (3) callers from other modules: resolved calls, plus calls through
        // a variable (`svc.Place()`) when the method name is this type's alone.
        let mut seen = HashSet::new();
        let clients: Vec<&crate::graph::Symbol> = cx
            .edges
            .iter()
            .filter(|e| resolved(e.kind, e.confidence) && method_ids.contains(e.dst.as_str()))
            .filter_map(|e| cx.get(&e.src))
            .chain(cx.untyped_callers_of(&class.id))
            .filter(|c| c.module_path != class.module_path && cx.keep(c))
            .filter(|c| seen.insert(c.id.as_str()))
            .collect();
        if clients.len() < MIN_CLIENTS {
            continue;
        }

        // (4) clients that bypass it, calling a subsystem themselves.
        let bypassing = clients
            .iter()
            .filter(|c| {
                cx.edges.iter().any(|e| {
                    e.src == c.id
                        && resolved(e.kind, e.confidence)
                        && cx
                            .get(&e.dst)
                            .is_some_and(|t| subsystems.contains(t.module_path.as_str()))
                })
            })
            .count();
        if bypassing * 2 > clients.len() {
            continue;
        }

        let mut subsystems: Vec<String> = subsystems.into_iter().map(str::to_string).collect();
        subsystems.sort();
        let mut clients: Vec<SymbolRef> = clients.into_iter().map(SymbolRef::of).collect();
        clients.sort_by(|a, b| a.qualified.cmp(&b.qualified));
        out.push(Facade {
            at: SymbolRef::of(class),
            subsystems,
            clients,
            confidence: Confidence::Likely,
        });
    }
    out.sort_by(|a, b| a.at.qualified.cmp(&b.at.qualified));
    out
}
