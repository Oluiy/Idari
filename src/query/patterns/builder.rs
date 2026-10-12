//! **Builder** (Creational): an object configured step by step through
//! chained calls, then finished (`New().WithSettings(s).Register(app)`).
//!
//! Rule: a type with `MIN_CHAINABLE` (2)+ methods that return the type
//! itself (the `fluent` attribute, see `lang::shapes`: `-> Self`,
//! `*Builder`, `return this`). Its other methods are the *finishers*
//! (`Register`, `build`), where the chain ends. The function that creates
//! it, if one does, is where a chain starts.

use serde::Serialize;

use crate::graph::{EdgeKind, SymbolKind};

use super::context::{Ctx, SymbolRef};

/// Fewest methods returning the builder itself.
const MIN_CHAINABLE: usize = 2;

/// A type set up step by step through chainable methods, then built.
#[derive(Serialize, Clone)]
pub struct Builder {
    pub at: SymbolRef,
    /// Methods returning the builder, so calls chain (`WithSettings`).
    pub chainable: Vec<String>,
    /// Methods that end the chain (`Register`, `build`).
    pub finishers: Vec<String>,
    /// Where a chain usually starts (`New`), when something creates it.
    pub created_by: Option<SymbolRef>,
}

/// Finds builders: types with chainable setters and a build method.
pub(super) fn detect(cx: &Ctx) -> Vec<Builder> {
    let mut out: Vec<Builder> = cx
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Class && cx.keep(s))
        .filter_map(|class| {
            let methods = cx.methods(&class.id);
            let fluent = |m: &&&crate::graph::Symbol| m.attrs.iter().any(|a| a.name == "fluent");
            let mut chainable: Vec<String> = methods
                .iter()
                .filter(fluent)
                .map(|m| m.name.clone())
                .collect();
            if chainable.len() < MIN_CHAINABLE {
                return None;
            }
            chainable.sort();
            let mut finishers: Vec<String> = methods
                .iter()
                .filter(|m| !fluent(m))
                .map(|m| m.name.clone())
                .collect();
            finishers.sort();
            let created_by = cx
                .edges
                .iter()
                .filter(|e| e.kind == EdgeKind::Instantiates && e.dst == class.id)
                .filter_map(|e| cx.get(&e.src))
                .find(|s| s.kind == SymbolKind::Function && cx.keep(s))
                .map(SymbolRef::of);
            Some(Builder {
                at: SymbolRef::of(class),
                chainable,
                finishers,
                created_by,
            })
        })
        .collect();
    out.sort_by(|a, b| a.at.qualified.cmp(&b.at.qualified));
    out
}
