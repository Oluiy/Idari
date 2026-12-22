//! `idari map`: an architecture overview built from the already-persisted
//! graph: hotspots (the code the most other code depends on), possibly-dead
//! code (nothing depends on it), and modules that import each other in a loop.
//!
//! Unlike the rest of `query/`, this takes a concrete `&Store` rather than
//! `&dyn GraphStore`: `fan_in_counts`/`module_edges` are aggregate SQL
//! queries with no equivalent on the trait, and `map` is a leaf feature
//! with one consumer, not a seam anything else needs to swap through
//! (same pragmatic call `src/index.rs` already makes for its own
//! orchestration).
//!
mod cycles;
mod unused;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::graph::{Symbol, SymbolKind};
use crate::store::Store;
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

    let hotspots = hotspots(&symbols, &fan_in, &is_test);
    let (largest_files, median_file_lines) = file_sizes(&symbols, root, include_tests);
    let edges = store.all_edges()?;
    let patterns =
        patterns::detect_with(&symbols, &edges, &store.all_dynamic_calls()?, include_tests);
    let dead = unused::possibly_unused(
        store,
        root,
        &symbols,
        &edges,
        &patterns.families,
        &fan_in,
        is_test,
    )?;
    let (local_cycles, cycles) = cycles::split_cycles(&store.module_edges()?);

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

/// The code the most other code uses, most-used first. Data members (a
/// DTO's properties) are left out: they aren't load-bearing.
fn hotspots(
    symbols: &[Symbol],
    fan_in: &HashMap<String, i64>,
    is_test: &impl Fn(&Symbol) -> bool,
) -> Vec<(Symbol, i64)> {
    let mut hotspots: Vec<(Symbol, i64)> = symbols
        .iter()
        .filter(|s| {
            !matches!(
                s.kind,
                SymbolKind::Module | SymbolKind::Property | SymbolKind::Field
            ) && !is_test(s)
        })
        .map(|s| (s.clone(), fan_in.get(&s.id).copied().unwrap_or(0)))
        .filter(|(_, n)| *n > 0)
        .collect();
    hotspots.sort_by_key(|(_, uses)| std::cmp::Reverse(*uses));
    hotspots.truncate(HOTSPOT_LIMIT);
    hotspots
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
