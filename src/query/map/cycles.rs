//! Modules that import each other in a loop.
//!
//! A plain depth-first search: it finds *one* loop per tangled group of
//! modules, not every possible loop through it. Knowing a loop exists, and
//! seeing one path through it, is what answers "is this layered or
//! tangled"; listing every loop in a tangle adds noise.

use std::collections::{HashMap, HashSet};

/// Loops in the `(from, to)` module edges, split into
/// `(inside one folder, across folders)`.
pub(super) fn split_cycles(edges: &[(String, String)]) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    find_cycles(edges)
        .into_iter()
        .partition(|c| within_one_folder(c))
}

/// Whether a cycle stays inside one folder: every module in it has the
/// same parent (`lang::rust::walker` and `lang::rust::refs`), or is that
/// parent itself (`query::patterns` and `query::patterns::facade`).
fn within_one_folder(cycle: &[String]) -> bool {
    let parent = |m: &str| -> String {
        m.rfind(['.', '/', ':'])
            .map_or(String::new(), |i| m[..i].trim_end_matches(':').to_string())
    };
    let parents: HashSet<String> = cycle.iter().map(|m| parent(m)).collect();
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
