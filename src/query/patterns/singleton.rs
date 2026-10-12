//! **Singleton** (Creational): a type the whole program shares one
//! instance of.
//!
//! Rule: a type with at least one method whose *every* construction
//! (`Instantiates` edge, or a call to the type itself, as Python does)
//! comes from one place, and that place is either:
//! - **eager**: a module-level constant or variable (`var defaultClient =
//!   &Client{}`, `settings = Settings()`, `export const db = new Db()`,
//!   `static CONFIG: Lazy<Config> = ...`). One hop through a constructor is
//!   allowed: if the only construction is in `NewClient()` and its only
//!   caller is `var client = NewClient()`, the instance is `client`; or
//! - **lazy**: a function that creates it on first use (tagged `lazy-init`
//!   by `lang::bodies`: `sync.Once`, `OnceLock`, `get_or_init`, or a nil
//!   check then assignment, as in `getInstance()`). The instance is then
//!   obtained through that function.
//!
//! Test code is ignored, so a test building its own instance doesn't hide a
//! real singleton.

use std::collections::HashSet;

use serde::Serialize;

use crate::graph::{EdgeKind, Symbol, SymbolKind};

use super::context::{Ctx, SymbolRef};

/// A type with exactly one shared instance.
#[derive(Serialize, Clone)]
pub struct Singleton {
    /// The type with a single shared instance.
    pub class: SymbolRef,
    /// Where to get it: the module-level constant holding it (eager), or
    /// the function creating it on first use (lazy).
    pub instance: SymbolRef,
    /// The constructor function it's built through, when there is one.
    pub constructor: Option<SymbolRef>,
    /// Created on first use, through `instance` (a function).
    pub lazy: bool,
}

/// Finds singletons: a static instance of a type, used from several places.
pub(super) fn detect(cx: &Ctx) -> Vec<Singleton> {
    let mut out: Vec<Singleton> = cx
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Class && cx.keep(s) && !cx.methods(&s.id).is_empty())
        .filter_map(|class| {
            let [only] = constructors_of(cx, &class.id)[..] else {
                return None;
            };
            if only.kind.is_value() {
                return Some(Singleton {
                    class: SymbolRef::of(class),
                    instance: SymbolRef::of(only),
                    constructor: None,
                    lazy: false,
                });
            }
            // Lazy: the one place it's made creates it on first use.
            if only.attrs.iter().any(|a| a.name == "lazy-init") {
                return Some(Singleton {
                    class: SymbolRef::of(class),
                    instance: SymbolRef::of(only),
                    constructor: None,
                    lazy: true,
                });
            }
            // One hop: `var client = NewClient()` with `NewClient` the only
            // place a `Client` is made.
            let [holder] = callers_of(cx, &only.id)[..] else {
                return None;
            };
            (only.kind == SymbolKind::Function && holder.kind.is_value()).then(|| Singleton {
                class: SymbolRef::of(class),
                instance: SymbolRef::of(holder),
                constructor: Some(SymbolRef::of(only)),
                lazy: false,
            })
        })
        .collect();
    out.sort_by(|a, b| a.class.qualified.cmp(&b.class.qualified));
    out
}

/// Distinct non-test symbols that construct `class`.
fn constructors_of<'a>(cx: &Ctx<'a>, class: &str) -> Vec<&'a Symbol> {
    distinct_sources(cx, class, |kind| {
        matches!(kind, EdgeKind::Instantiates | EdgeKind::Calls)
    })
}

/// Distinct non-test symbols that call `function`.
fn callers_of<'a>(cx: &Ctx<'a>, function: &str) -> Vec<&'a Symbol> {
    distinct_sources(cx, function, |kind| kind == EdgeKind::Calls)
}

/// The different symbols with an edge into `dst`.
fn distinct_sources<'a>(
    cx: &Ctx<'a>,
    dst: &str,
    kind_ok: impl Fn(EdgeKind) -> bool,
) -> Vec<&'a Symbol> {
    let mut seen = HashSet::new();
    cx.edges
        .iter()
        .filter(|e| e.dst == dst && kind_ok(e.kind))
        .filter_map(|e| cx.get(&e.src))
        .filter(|s| cx.keep(s) && s.id != dst && seen.insert(s.id.as_str()))
        .collect()
}
