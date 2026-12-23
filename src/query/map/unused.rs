//! Possibly-unused code: functions, methods and classes nothing seems to use.
//!
//! A guess, not a proof. Being wrong here means someone deletes live code,
//! so any sign of use keeps a symbol off the list.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;

use crate::graph::{Edge, EdgeKind, Symbol, SymbolKind, Visibility};
use crate::store::{MentionKind, Store};

use super::super::html_handlers::names_called_from_html;
use super::super::patterns;

/// How many possibly-unused symbols are listed.
const DEAD_LIMIT: usize = 25;

/// Symbols with no detected use. Skips shapes something outside the code
/// calls: `main`, a framework or test runner, a decorated entry point (a
/// route, a CLI command). `is_test` drops test code unless asked for.
pub(super) fn possibly_unused(
    store: &Store,
    root: &Path,
    symbols: &[Symbol],
    edges: &[Edge],
    families: &[patterns::Pattern],
    fan_in: &HashMap<String, i64>,
    is_test: impl Fn(&Symbol) -> bool,
) -> Result<Vec<Symbol>> {
    // Uses that can't be pinned to one target but prove a name is used:
    // `h.Store.Get()` / `New().With()` / an interface call (no receiver
    // type), and a type named in a declaration (`var x Foo`, a field).
    // Being wrong here means deleting live code, so any such mention keeps
    // a symbol off the list.
    let mut called_names = store.mentioned(MentionKind::Call)?;
    // `onclick="loadMoreFeed()"` in an HTML file calls it too.
    called_names.extend(names_called_from_html(root));
    let type_names = store.mentioned(MentionKind::Type)?;
    // Framework-wired (`AddScoped<IFoo, Foo>()`, `UseMiddleware<T>()`):
    // created and called by the framework, never by visible code.
    let registered = store.mentioned(MentionKind::Registered)?;
    let dispatched = dispatched_methods(symbols, edges, families, fan_in, &called_names);
    let by_id: HashMap<&str, &Symbol> = symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let owner_of = |s: &Symbol| s.container.as_deref().and_then(|c| by_id.get(c).copied());
    let method_used = |s: &Symbol| {
        fan_in.get(&s.id).copied().unwrap_or(0) > 0
            || called_names.contains(&s.name)
            || dispatched.contains(&s.id)
    };
    // A type whose methods are used is used, even if never named
    // (a static class of extension methods: `services.AddApi()`).
    let owners_in_use: HashSet<&str> = symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Method && method_used(s))
        .filter_map(|s| s.container.as_deref())
        .collect();
    // Python's `__all__ = ["Source", ...]`: names a module exports on
    // purpose, its public API, often for code outside this repo.
    let exported: HashSet<&str> = symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Module)
        .flat_map(|s| {
            s.attrs
                .iter()
                .filter_map(crate::lang::conventions::exported_name)
        })
        .collect();
    let mentioned = |s: &Symbol| {
        exported.contains(s.name.as_str())
            || match s.kind {
                SymbolKind::Function | SymbolKind::Method => {
                    let owner = owner_of(s);
                    // A constructor runs whenever its type is created; the type's
                    // own line covers it.
                    let constructor = owner.is_some_and(|o| o.name == s.name);
                    let framework_called = owner.is_some_and(|o| registered.contains(&o.name))
                        && s.visibility == Visibility::Public;
                    method_used(s) || constructor || framework_called
                }
                _ => {
                    type_names.contains(&s.name)
                        || registered.contains(&s.name)
                        || owners_in_use.contains(s.id.as_str())
                }
            }
    };

    Ok(symbols
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                SymbolKind::Function | SymbolKind::Method | SymbolKind::Class
            ) && fan_in.get(&s.id).copied().unwrap_or(0) == 0
                && !mentioned(s)
                && s.attrs.iter().all(|a| a.is_informational())
                && !s.name.eq_ignore_ascii_case("main") // C#/Java spell it `Main`
                && s.name != "default" // `export default`: always for whoever loads the module
                && !(s.name.starts_with("__") && s.name.ends_with("__"))
                && !is_test(s)
        })
        .take(DEAD_LIMIT)
        .cloned()
        .collect())
}

/// Methods reached through an interface or base class: `_repo.Get()`
/// resolves to `IRepo.Get`, never to `Repo.Get`, so without this every
/// implementation of a called interface method looks dead. A used method on
/// a base counts as a use of the same-named method on every type declaring
/// that base (one implementation or many), and on Go types matching it by
/// method set (via the families).
fn dispatched_methods(
    symbols: &[Symbol],
    edges: &[Edge],
    families: &[patterns::Pattern],
    fan_in: &HashMap<String, i64>,
    called_names: &HashSet<String>,
) -> HashSet<String> {
    let mut methods_of: HashMap<&str, Vec<&Symbol>> = HashMap::new();
    for s in symbols.iter().filter(|s| s.kind == SymbolKind::Method) {
        if let Some(owner) = s.container.as_deref() {
            methods_of.entry(owner).or_default().push(s);
        }
    }
    let methods = |owner: &str| methods_of.get(owner).map_or(&[][..], Vec::as_slice);
    let used =
        |m: &Symbol| fan_in.get(&m.id).copied().unwrap_or(0) > 0 || called_names.contains(&m.name);

    // (implementing type id, base id): declared, plus Go's method-set matches.
    let id_of: HashMap<&str, &str> = symbols
        .iter()
        .map(|s| (s.qualified.as_str(), s.id.as_str()))
        .collect();
    let declared = edges
        .iter()
        .filter(|e| matches!(e.kind, EdgeKind::Implements | EdgeKind::Extends))
        .map(|e| (e.src.as_str(), e.dst.as_str()));
    let id_of = &id_of;
    let structural = families.iter().flat_map(|f| {
        let base = id_of.get(f.base.qualified.as_str()).copied();
        f.members
            .iter()
            .filter_map(move |m| Some((*id_of.get(m.qualified.as_str())?, base?)))
    });

    let mut out = HashSet::new();
    for (member, base) in declared.chain(structural) {
        let called: HashSet<&str> = methods(base)
            .iter()
            .filter(|m| used(m))
            .map(|m| m.name.as_str())
            .collect();
        out.extend(
            methods(member)
                .iter()
                .filter(|m| called.contains(m.name.as_str()))
                .map(|m| m.id.clone()),
        );
    }
    out
}
