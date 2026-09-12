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

use anyhow::Result;
use serde::Serialize;

use crate::graph::{Symbol, SymbolKind};
use crate::store::Store;

#[derive(Serialize)]
pub struct MapResult {
    pub total_symbols: usize,
    pub total_files: usize,
    pub hotspots: Vec<(Symbol, i64)>,
    pub dead: Vec<Symbol>,
    pub cycles: Vec<Vec<String>>,
}

const HOTSPOT_LIMIT: usize = 10;
const DEAD_LIMIT: usize = 25;

pub fn build_map(store: &Store) -> Result<MapResult> {
    let symbols = store.all_symbols()?;
    let fan_in = store.fan_in_counts()?;
    let total_files = symbols
        .iter()
        .flat_map(|s| s.spans.iter().map(|sp| sp.file.clone()))
        .collect::<HashSet<_>>()
        .len();

    let mut hotspots: Vec<(Symbol, i64)> = symbols
        .iter()
        .filter(|s| s.kind != SymbolKind::Module)
        .map(|s| (s.clone(), fan_in.get(&s.id).copied().unwrap_or(0)))
        .filter(|(_, n)| *n > 0)
        .collect();
    hotspots.sort_by_key(|(_, fan_in)| std::cmp::Reverse(*fan_in));
    hotspots.truncate(HOTSPOT_LIMIT);

    // "Dead" is a heuristic, not a proof (ARCHITECTURE.md §4.3's honesty
    // rule applies here too): zero *detected* callers, excluding shapes
    // that are routinely invoked by something Idari can't see edges from
    // — a framework, a test runner, `if __name__ == "__main__":` calling
    // convention (name == "main"), or a decorated entry point (a route,
    // a CLI command) whose caller is the framework, not project code.
    let dead: Vec<Symbol> = symbols
        .into_iter()
        .filter(|s| {
            matches!(
                s.kind,
                SymbolKind::Function | SymbolKind::Method | SymbolKind::Class
            ) && fan_in.get(&s.id).copied().unwrap_or(0) == 0
                && s.attrs.is_empty()
                && s.name != "main"
                && !(s.name.starts_with("__") && s.name.ends_with("__"))
        })
        .take(DEAD_LIMIT)
        .collect();

    let cycles = find_cycles(&store.module_edges()?);

    Ok(MapResult {
        total_symbols: hotspots.len().max(dead.len()),
        total_files,
        hotspots,
        dead,
        cycles,
    })
}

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
