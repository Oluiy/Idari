//! `idari map`: an architecture overview built from the already-persisted
//! graph — hotspots (highest fan-in), possibly-dead code (zero fan-in), and
//! module-level import cycles.
//!
//! Unlike the rest of `query/`, this takes a concrete `&Store` rather than
//! `&dyn GraphStore`: `fan_in_counts`/`module_edges` are aggregate SQL
//! queries with no equivalent on the trait, and `map` is a leaf feature
//! with one consumer, not a seam anything else needs to swap through
//! (same pragmatic call `src/index.rs` already makes for its own
//! orchestration).
//!
//! Cycle detection is a plain DFS with a recursion stack, not a full
//! Tarjan's-SCC implementation: it finds *one* cycle per strongly-connected
//! component rather than every elementary cycle in it. That's a documented
//! simplification, not a silent gap — for the purpose this serves ("is my
//! module graph layered or tangled"), knowing a cycle exists and seeing one
//! concrete path through it is what matters; enumerating every cycle in a
//! tangled component adds noise, not clarity.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::graph::{EdgeKind, Symbol, SymbolKind};
use crate::store::{MentionKind, Store};
use crate::testcode::is_test_code;

use super::patterns::{self, Patterns};

/// Everything `idari map` shows: hotspots, possibly-unused code, cycles, patterns, file sizes.
#[derive(Serialize)]
pub struct MapResult {
    pub total_symbols: usize,
    pub total_files: usize,
    pub hotspots: Vec<(Symbol, i64)>,
    pub dead: Vec<Symbol>,
    /// Loops between modules in different folders: an architecture problem.
    pub cycles: Vec<Vec<String>>,
    /// Loops inside one folder (sibling files, or a module and its own
    /// submodules): usually intended, e.g. a tree walker and the handlers
    /// it dispatches to calling each other. Shown apart, not as problems.
    pub local_cycles: Vec<Vec<String>>,
    /// Biggest files first. "This file is doing too much" is often the
    /// single most useful fact about an unfamiliar codebase.
    pub largest_files: Vec<FileSize>,
    /// Median lines per file, so a reader can tell whether 400 lines is
    /// normal here or an outlier.
    pub median_file_lines: usize,
    pub patterns: Patterns,
}

/// One file's line count, for the largest-files list.
#[derive(Serialize)]
pub struct FileSize {
    pub path: String,
    pub lines: usize,
    pub symbols: usize,
}

/// How many hotspots are listed.
const HOTSPOT_LIMIT: usize = 10;
/// How many possibly-unused symbols are listed.
const DEAD_LIMIT: usize = 25;
/// How many of the largest files are listed.
const LARGEST_FILES_LIMIT: usize = 5;

/// `root` is the repo root, used to read line counts from disk. The index
/// stores symbols but not file lengths, and a file's last symbol can end
/// well before the file does.
pub fn build_map(store: &Store, root: &Path, include_tests: bool) -> Result<MapResult> {
    let symbols = store.all_symbols()?;
    let fan_in = store.fan_in_counts()?;
    let total_files = symbols
        .iter()
        .flat_map(|s| s.spans.iter().map(|sp| sp.file.clone()))
        .collect::<HashSet<_>>()
        .len();

    // Test fixtures dominate both lists below on any repo with real test
    // coverage (a helper called from 20 test cases outranks the code it's
    // actually testing; a test function has no caller by definition) —
    // excluded by default, `--include-tests` opts back in.
    let is_test = |s: &Symbol| {
        !include_tests
            && s.spans
                .first()
                .is_some_and(|sp| is_test_code(&sp.file, &s.qualified))
    };

    let mut hotspots: Vec<(Symbol, i64)> = symbols
        .iter()
        // Data members (a DTO's properties) aren't load-bearing code.
        .filter(|s| {
            !matches!(
                s.kind,
                SymbolKind::Module | SymbolKind::Property | SymbolKind::Field
            ) && !is_test(s)
        })
        .map(|s| (s.clone(), fan_in.get(&s.id).copied().unwrap_or(0)))
        .filter(|(_, n)| *n > 0)
        .collect();
    hotspots.sort_by_key(|(_, fan_in)| std::cmp::Reverse(*fan_in));
    hotspots.truncate(HOTSPOT_LIMIT);

    let (largest_files, median_file_lines) = file_sizes(&symbols, root, include_tests);
    let edges = store.all_edges()?;
    let patterns =
        patterns::detect_with(&symbols, &edges, &store.all_dynamic_calls()?, include_tests);

    // "Dead" is a heuristic, not a proof (ARCHITECTURE.md §4.3's honesty
    // rule applies here too): zero *detected* callers, excluding shapes
    // that are routinely invoked by something Idari can't see edges from
    // — a framework, a test runner, `if __name__ == "__main__":` calling
    // convention (name == "main"), or a decorated entry point (a route,
    // a CLI command) whose caller is the framework, not project code.
    // Uses that can't be pinned to one target but prove a name is used:
    // `h.Store.Get()` / `New().With()` / an interface call (no receiver
    // type), and a type named in a declaration (`var x Foo`, a field).
    // Being wrong here means deleting live code, so any such mention keeps
    // a symbol off the list.
    let mut called_names = store.mentioned(MentionKind::Call)?;
    // `onclick="loadMoreFeed()"` in an HTML file calls it too.
    called_names.extend(super::html_handlers::names_called_from_html(root));
    let type_names = store.mentioned(MentionKind::Type)?;
    // Framework-wired (`AddScoped<IFoo, Foo>()`, `UseMiddleware<T>()`):
    // created and called by the framework, never by visible code.
    let registered = store.mentioned(MentionKind::Registered)?;
    let dispatched =
        dispatched_methods(&symbols, &edges, &patterns.families, &fan_in, &called_names);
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
                        && s.visibility == crate::graph::Visibility::Public;
                    method_used(s) || constructor || framework_called
                }
                _ => {
                    type_names.contains(&s.name)
                        || registered.contains(&s.name)
                        || owners_in_use.contains(s.id.as_str())
                }
            }
    };

    let dead: Vec<Symbol> = symbols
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
        .collect();

    let (local_cycles, cycles): (Vec<_>, Vec<_>) = find_cycles(&store.module_edges()?)
        .into_iter()
        .partition(|c| within_one_folder(c));

    Ok(MapResult {
        total_symbols: hotspots.len().max(dead.len()),
        total_files,
        hotspots,
        dead,
        cycles,
        local_cycles,
        largest_files,
        median_file_lines,
        patterns,
    })
}

/// Methods reached through an interface or base class: `_repo.Get()`
/// resolves to `IRepo.Get`, never to `Repo.Get`, so without this every
/// implementation of a called interface method looks dead. A used method on
/// a base counts as a use of the same-named method on every type declaring
/// that base (one implementation or many), and on Go types matching it by
/// method set (via the families).
fn dispatched_methods(
    symbols: &[Symbol],
    edges: &[crate::graph::Edge],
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

/// The largest files by line count, plus the median across every file.
/// Files that can't be read are skipped. That's normal if the index is
/// older than the working tree.
fn file_sizes(symbols: &[Symbol], root: &Path, include_tests: bool) -> (Vec<FileSize>, usize) {
    let mut per_file: HashMap<&str, usize> = HashMap::new();
    for s in symbols {
        for sp in &s.spans {
            let count = per_file.entry(sp.file.as_str()).or_default();
            if s.kind != SymbolKind::Module {
                *count += 1;
            }
        }
    }

    let mut sizes: Vec<FileSize> = per_file
        .into_iter()
        .filter(|(path, _)| include_tests || !is_test_code(path, ""))
        .filter_map(|(path, symbols)| {
            let content = std::fs::read_to_string(root.join(path)).ok()?;
            Some(FileSize {
                path: path.to_string(),
                lines: content.lines().count(),
                symbols,
            })
        })
        .collect();
    sizes.sort_by_key(|f| std::cmp::Reverse(f.lines));

    let median = sizes.get(sizes.len() / 2).map_or(0, |f| f.lines);
    sizes.truncate(LARGEST_FILES_LIMIT);
    (sizes, median)
}

/// Whether a cycle stays inside one folder: every module in it has the
/// same parent (`lang::rust::walker` and `lang::rust::refs`), or is that
/// parent itself (`query::patterns` and `query::patterns::facade`).
fn within_one_folder(cycle: &[String]) -> bool {
    let parent = |m: &str| -> String {
        m.rfind(['.', '/', ':'])
            .map_or(String::new(), |i| m[..i].trim_end_matches(':').to_string())
    };
    let parents: std::collections::HashSet<String> = cycle.iter().map(|m| parent(m)).collect();
    if parents.len() == 1 {
        return true;
    }
    // A module plus its children: the shortest one is the others' parent.
    let Some(top) = cycle.iter().min_by_key(|m| m.len()) else {
        return false;
    };
    cycle.iter().all(|m| m == top || parent(m) == *top)
}

/// Module import cycles in the `(from, to)` edges, each listed once.
fn find_cycles(edges: &[(String, String)]) -> Vec<Vec<String>> {
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for (src, dst) in edges {
        adjacency
            .entry(src.as_str())
            .or_default()
            .push(dst.as_str());
    }

    let mut visited: HashSet<&str> = HashSet::new();
    let mut cycles = Vec::new();
    let mut seen_signatures: HashSet<Vec<String>> = HashSet::new();

    for &start in adjacency.keys() {
        if visited.contains(start) {
            continue;
        }
        let mut stack: Vec<&str> = Vec::new();
        let mut on_stack: HashSet<&str> = HashSet::new();
        dfs(
            start,
            &adjacency,
            &mut visited,
            &mut stack,
            &mut on_stack,
            &mut cycles,
            &mut seen_signatures,
        );
    }
    cycles
}

/// Depth-first search step for `find_cycles`: records a cycle when it reaches a module on the path.
fn dfs<'a>(
    node: &'a str,
    adjacency: &HashMap<&'a str, Vec<&'a str>>,
    visited: &mut HashSet<&'a str>,
    stack: &mut Vec<&'a str>,
    on_stack: &mut HashSet<&'a str>,
    cycles: &mut Vec<Vec<String>>,
    seen_signatures: &mut HashSet<Vec<String>>,
) {
    visited.insert(node);
    stack.push(node);
    on_stack.insert(node);

    if let Some(neighbors) = adjacency.get(node) {
        for &next in neighbors {
            if on_stack.contains(next) {
                // Back-edge: extract the cycle from `next`'s position onward.
                let start_idx = stack.iter().position(|&n| n == next).unwrap_or(0);
                let mut cycle: Vec<String> =
                    stack[start_idx..].iter().map(|s| s.to_string()).collect();
                let mut signature = cycle.clone();
                signature.sort();
                if seen_signatures.insert(signature) {
                    cycle.push(next.to_string()); // close the loop for display
                    cycles.push(cycle);
                }
            } else if !visited.contains(next) {
                dfs(
                    next,
                    adjacency,
                    visited,
                    stack,
                    on_stack,
                    cycles,
                    seen_signatures,
                );
            }
        }
    }

    stack.pop();
    on_stack.remove(node);
}
