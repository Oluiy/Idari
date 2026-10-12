//! Naming the design patterns a codebase already follows, so a team can
//! keep following them. Every finding rests on what the code *does* (what
//! it declares, constructs, calls and holds), never on names like
//! `FooFactory`: names are what people call things, edges are facts.
//!
//! Findings are grouped the way the Gang of Four catalogue groups them:
//!
//! | Category    | Pattern   | Module         | Evidence (short)                                   |
//! |-------------|-----------|----------------|----------------------------------------------------|
//! | Creational  | Factory   | `family.rs`    | one function/table builds most of a family         |
//! | Creational  | Singleton | `singleton.rs` | a type created in exactly one module-level place   |
//! | Creational  | Builder   | `builder.rs`   | 2+ methods returning their own type                |
//! | Structural  | Adapter   | `adapter.rs`   | implements an interface by forwarding to one field |
//! | Structural  | Facade    | `facade.rs`    | one type fronting 3+ modules for outside callers   |
//! | Behavioural | Strategy  | `family.rs`    | 2-3+ types implementing one interface              |
//! | Behavioural | Observer  | `observer.rs`  | holds a list of an interface, adds to it, calls it |
//! | Behavioural | Command   | `dispatch.rs`  | one caller routing to same-named handlers          |
//! | Idiom       | tables, RAII | `idioms.rs` | rows of data; language cleanup hooks               |
//!
//! Each module's doc comment spells out its exact rule and thresholds.
//! A wrongly named pattern does more harm than a missing one, so every
//! rule needs structural evidence and a threshold, never a name alone.
//!
//! To add a pattern: write `<name>.rs` with a `pub struct` for the finding
//! and a `pub(super) fn detect(cx: &Ctx) -> Vec<...>`, add a field to
//! `Patterns`, call it in `detect_with`, and render it in
//! `render::patterns` under its category.

mod adapter;
mod builder;
mod context;
mod dispatch;
mod facade;
mod family;
mod idioms;
mod observer;
mod singleton;

#[cfg(test)]
mod patterns_tests;

use anyhow::Result;
use serde::Serialize;

// Imported here (not only in the submodules) so `patterns_tests.rs`'s `use super::*`
// sees them.
#[allow(unused_imports)]
use crate::graph::{Confidence, Edge, EdgeKind, Symbol, SymbolKind};
use crate::store::Store;

use context::Ctx;

pub use adapter::Adapter;
pub use builder::Builder;
pub use dispatch::{Dispatch, DispatchVia};
pub use facade::Facade;
pub use family::{Convention, Pattern, PatternKind};
pub use idioms::{DataTable, Resource};
pub use observer::Observer;
pub use singleton::Singleton;

/// The Gang of Four's three groups, plus idioms that aren't GoF patterns
/// but are just as useful to follow (data tables, RAII).
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// How objects get created: Factory, Singleton, Builder.
    Creational,
    /// How types are composed: Adapter, Facade.
    Structural,
    /// How objects share work: Strategy, Observer, Command.
    Behavioural,
    Idiom,
}

impl Category {
    /// The heading shown for this category.
    pub fn as_str(&self) -> &'static str {
        match self {
            Category::Creational => "Creational",
            Category::Structural => "Structural",
            Category::Behavioural => "Behavioural",
            Category::Idiom => "Idioms",
        }
    }
}

/// Every finding, one list per pattern.
#[derive(Serialize, Clone, Default)]
pub struct Patterns {
    /// Strategy families (Behavioural), each with its Factory (Creational).
    pub families: Vec<Pattern>,
    pub singletons: Vec<Singleton>,
    pub builders: Vec<Builder>,
    pub adapters: Vec<Adapter>,
    pub facades: Vec<Facade>,
    pub observers: Vec<Observer>,
    /// Command dispatch (Behavioural).
    pub dispatch: Vec<Dispatch>,
    pub tables: Vec<DataTable>,
    pub resources: Vec<Resource>,
}

/// Every pattern in the indexed code.
pub fn detect_in_store(store: &Store, include_tests: bool) -> Result<Patterns> {
    Ok(detect_with(
        &store.all_symbols()?,
        &store.all_edges()?,
        &store.all_dynamic_calls()?,
        include_tests,
    ))
}

/// Detection from symbols and edges alone (no untyped-receiver calls, so
/// Observer's "notify" step can only be seen through resolved calls).
/// Used by the unit tests, which build symbols and edges by hand.
#[cfg(test)]
pub fn detect(symbols: &[Symbol], edges: &[Edge], include_tests: bool) -> Patterns {
    detect_with(symbols, edges, &[], include_tests)
}

/// Every pattern among these symbols and edges (no database: testable).
pub fn detect_with(
    symbols: &[Symbol],
    edges: &[Edge],
    dynamic_calls: &[(String, String)],
    include_tests: bool,
) -> Patterns {
    let cx = Ctx::new(symbols, edges, dynamic_calls, include_tests);
    let memberships = family::memberships(&cx);
    let families = family::families(&cx, &memberships);
    Patterns {
        singletons: singleton::detect(&cx),
        builders: builder::detect(&cx),
        adapters: adapter::detect(&cx, &memberships),
        facades: facade::detect(&cx),
        observers: observer::detect(&cx, &families),
        dispatch: dispatch::detect(&cx),
        tables: idioms::data_tables(&cx),
        resources: idioms::resources(&cx),
        families,
    }
}
