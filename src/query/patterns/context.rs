//! What every pattern detector reads, computed once: the symbols and edges,
//! and indexes over them (by id, methods per type, edges into a symbol).
//! Kept apart from `mod.rs` so a detector depends only on this, never on
//! the module that runs all the detectors.

use std::collections::HashMap;

use serde::Serialize;

use crate::graph::{Edge, Symbol, SymbolKind};
use crate::testcode::is_test_code;

/// A symbol as a finding refers to it: enough to print and to find it.
#[derive(Serialize, Clone, Debug)]
pub struct SymbolRef {
    pub name: String,
    pub qualified: String,
    pub file: String,
    pub line: u32,
}

impl SymbolRef {
    /// The short reference a pattern report uses for a symbol.
    pub(super) fn of(s: &Symbol) -> Self {
        let (file, line) = s
            .spans
            .first()
            .map_or((String::new(), 0), |sp| (sp.file.clone(), sp.start_line));
        SymbolRef {
            name: s.name.clone(),
            qualified: s.qualified.clone(),
            file,
            line,
        }
    }
}

/// Everything a detector reads, computed once and shared.
pub(super) struct Ctx<'a> {
    pub(super) symbols: &'a [Symbol],
    pub(super) edges: &'a [Edge],
    pub(super) by_id: HashMap<&'a str, &'a Symbol>,
    /// Owner type id -> its methods.
    pub(super) methods_of: HashMap<&'a str, Vec<&'a Symbol>>,
    /// Method name -> ids of every type defining a method by that name.
    /// A name with one owner is unambiguous even through an untyped
    /// receiver (`svc.Place()` can only be `Service.Place`).
    method_owners: HashMap<&'a str, Vec<&'a str>>,
    /// Untyped-receiver calls: `(caller id, method name)` (see
    /// `store::mentions`). Calls Idari couldn't tie to one target.
    pub(super) dynamic_calls: &'a [(String, String)],
    /// Target id -> edges pointing at it, so a detector asking "who
    /// reaches X" doesn't scan every edge per question.
    edges_into: HashMap<&'a str, Vec<&'a Edge>>,
    include_tests: bool,
}

impl<'a> Ctx<'a> {
    /// Indexes the symbols and edges every detector needs to look up.
    pub(super) fn new(
        symbols: &'a [Symbol],
        edges: &'a [Edge],
        dynamic_calls: &'a [(String, String)],
        include_tests: bool,
    ) -> Self {
        let mut methods_of: HashMap<&str, Vec<&Symbol>> = HashMap::new();
        let mut method_owners: HashMap<&str, Vec<&str>> = HashMap::new();
        for s in symbols.iter().filter(|s| s.kind == SymbolKind::Method) {
            if let Some(owner) = s.container.as_deref() {
                methods_of.entry(owner).or_default().push(s);
                method_owners
                    .entry(s.name.as_str())
                    .or_default()
                    .push(owner);
            }
        }
        let mut edges_into: HashMap<&str, Vec<&Edge>> = HashMap::new();
        for e in edges {
            edges_into.entry(e.dst.as_str()).or_default().push(e);
        }
        Ctx {
            symbols,
            edges,
            by_id: symbols.iter().map(|s| (s.id.as_str(), s)).collect(),
            methods_of,
            method_owners,
            dynamic_calls,
            edges_into,
            include_tests,
        }
    }

    /// Edges pointing at `id`.
    pub(super) fn edges_into(&self, id: &str) -> &[&'a Edge] {
        self.edges_into.get(id).map_or(&[], Vec::as_slice)
    }

    /// False for test code, unless `--include-tests`.
    pub(super) fn keep(&self, s: &Symbol) -> bool {
        self.include_tests
            || !s
                .spans
                .first()
                .is_some_and(|sp| is_test_code(&sp.file, &s.qualified))
    }

    /// The methods a type declares.
    pub(super) fn methods(&self, owner: &str) -> &[&'a Symbol] {
        self.methods_of.get(owner).map_or(&[], Vec::as_slice)
    }

    /// Callers reaching `owner`'s methods through an untyped receiver,
    /// counted only for method names no other type defines (and that
    /// aren't common library names like `Close`): the same rule `explain`
    /// uses to attribute such calls.
    pub(super) fn untyped_callers_of(&self, owner: &str) -> Vec<&'a Symbol> {
        let names: Vec<&str> = self
            .methods(owner)
            .iter()
            .map(|m| m.name.as_str())
            .filter(|n| {
                self.method_owners.get(n).is_some_and(|o| o.len() == 1)
                    && !crate::index::is_common_method_name(n)
            })
            .collect();
        self.dynamic_calls
            .iter()
            .filter(|(_, name)| names.contains(&name.as_str()))
            .filter_map(|(src, _)| self.get(src))
            .collect()
    }

    /// The symbol an edge end points at, when it's in the index.
    pub(super) fn get(&self, id: &str) -> Option<&'a Symbol> {
        self.by_id.get(id).copied()
    }
}
