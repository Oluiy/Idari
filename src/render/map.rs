//! `idari map` rendering. See `render/mod.rs`'s doc comment for why this
//! is a separate file, and `changes.rs`/`style.rs` for the shared
//! truncation/color/short-name conventions this follows too.

use std::collections::BTreeMap;

use anyhow::Result;

use crate::graph::SymbolKind;
use crate::query::map::MapResult;

use super::style::{
    short_qualified, styled, truncate, COUNT, DIM, HEADING, KIND, NAME, PATH, REMOVED,
};

/// How many trailing name segments a shortened name keeps.
const KEEP_SEGMENTS: usize = 3;
/// How many import cycles are listed.
const CYCLE_LIMIT: usize = 10;

/// The map as JSON.
pub fn map_json(result: &MapResult) -> Result<String> {
    Ok(serde_json::to_string_pretty(result)?)
}

/// The map as text: hotspots, possibly-unused code, cycles, patterns, largest files.
pub fn map_dev(result: &MapResult) -> String {
    let mut out = format!(
        "{} files, hotspots and possibly-dead code below.\n\n",
        result.total_files
    );

    out.push_str(&format!(
        "{} (highest fan-in, top {}):\n",
        styled(HEADING, "hotspots"),
        result.hotspots.len()
    ));
    for (s, n) in &result.hotspots {
        // Right-aligned count column so the list reads as a table even
        // once qualified names vary wildly in length (a fixed-width name
        // column doesn't work here — `short_qualified` output length isn't
        // fixed, so the count is the one column worth aligning).
        // A function is *called*; a type is *used* (constructed, declared,
        // listed), so "44 callers" on a type would misdescribe it.
        let noun = match s.kind {
            SymbolKind::Function | SymbolKind::Method => "callers",
            _ => "uses   ",
        };
        out.push_str(&format!(
            "  {} {noun}  {} {}\n",
            styled(COUNT, &format!("{n:>4}")),
            styled(KIND, s.kind.as_str()),
            styled(NAME, &short_qualified(&s.qualified, KEEP_SEGMENTS))
        ));
    }
    if result.hotspots.is_empty() {
        out.push_str("  (none — index may be empty or unresolved)\n");
    }

    if !result.largest_files.is_empty() {
        out.push_str(&format!(
            "\n{} (median file here: {} lines):\n",
            styled(HEADING, "largest files"),
            result.median_file_lines
        ));
        for f in &result.largest_files {
            out.push_str(&format!(
                "  {} lines  {:>4} symbols  {}{}\n",
                styled(COUNT, &format!("{:>6}", f.lines)),
                f.symbols,
                styled(PATH, &f.path),
                outlier_note(f.lines, result.median_file_lines)
            ));
        }
    }

    out.push_str(&super::patterns::patterns_section(&result.patterns));

    out.push_str(&format!(
        "{} ({}, no detected callers):\n",
        styled(HEADING, "possibly dead code"),
        result.dead.len()
    ));
    if result.dead.is_empty() {
        out.push_str("  (none found)\n");
    } else {
        // The caveat is repeated here, not left to `--help`: the list reads
        // as "safe to delete" at a glance, and a live HTTP handler wired up
        // by a route string looks identical to genuinely dead code. Anyone
        // acting on this list is reading *here*, not the help text.
        out.push_str(
            "  don't delete from this list on sight. Idari only sees calls written in the code,\n\
             \x20 so anything invoked by name at runtime lands here while being very much alive:\n\
             \x20 HTTP handlers registered by route string, CLI/DI/reflection lookups, and\n\
             \x20 public API meant for callers outside this repo. (Test code is left out; add\n\
             \x20 --include-tests to see it.)\n\n",
        );
        // Grouped by module rather than one flat list: 25 dead symbols
        // scattered across a large repo's unrelated namespaces read as
        // noise; the same 25 clustered under the handful of modules they
        // actually belong to reads as a handful of places worth a look.
        // Sorted by module path (BTreeMap) so related namespaces land
        // next to each other, not in discovery order.
        let mut by_module: BTreeMap<&str, Vec<&crate::graph::Symbol>> = BTreeMap::new();
        for s in &result.dead {
            by_module.entry(s.module_path.as_str()).or_default().push(s);
        }
        for (module, symbols) in &by_module {
            let header = if module.is_empty() {
                "(top level)"
            } else {
                module
            };
            out.push_str(&format!("  {}\n", styled(PATH, header)));
            for s in symbols {
                let loc = s
                    .spans
                    .first()
                    .map(|sp| {
                        let file_name = sp.file.rsplit('/').next().unwrap_or(&sp.file);
                        format!("{file_name}:{}", sp.start_line)
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "    {} {} {}\n",
                    styled(KIND, s.kind.as_str()),
                    styled(NAME, &s.name),
                    styled(DIM, &loc)
                ));
            }
        }
    }

    out.push_str(&format!(
        "\n{} ({}):\n",
        styled(HEADING, "import cycles"),
        result.cycles.len()
    ));
    if result.cycles.is_empty() {
        out.push_str("  (none found)\n");
    } else {
        // Self-contained, same reasoning as explain's `[likely]`/`[guess]`
        // legend: a reader shouldn't need ARCHITECTURE.md open to know
        // what "A -> B -> A" means or how sure Idari is about it.
        out.push_str(
            "  each line is a loop of modules that depend on each other — A calls into B, which\n\
             \x20 (directly or indirectly) calls back into A. Built only from confidently-resolved\n\
             \x20 calls, never a [guess]/[likely] one, so a reported cycle is worth investigating.\n\n",
        );
        let (shown, hidden) = truncate(&result.cycles, CYCLE_LIMIT);
        for cycle in shown {
            let modules: Vec<String> = cycle.iter().map(|m| styled(NAME, m)).collect();
            out.push_str(&format!("  {}\n", modules.join(&styled(REMOVED, " -> "))));
        }
        if hidden > 0 {
            out.push_str(&format!(
                "  … and {hidden} more (see --json for the full list)\n"
            ));
        }
    }
    if !result.local_cycles.is_empty() {
        out.push_str(&styled(
            DIM,
            &format!(
                "  (plus {} loop(s) inside a single folder, e.g. a tree walker and the handlers it\n   \
                 calls back into. Usually intended, not an architecture problem; see --json.)\n",
                result.local_cycles.len()
            ),
        ));
    }
    out
}

/// Flag a file that's far bigger than is normal *for this codebase*. A
/// fixed line limit would misfire, since 800 lines is typical in some
/// projects and extreme in others.
fn outlier_note(lines: usize, median: usize) -> String {
    /// A file this many times the median size is flagged.
    const OUTLIER_RATIO: usize = 3;
    if median > 0 && lines >= median * OUTLIER_RATIO {
        styled(
            DIM,
            &format!("  ({}× the median, may be doing too much)", lines / median),
        )
    } else {
        String::new()
    }
}

/// The map as a short plain-language paragraph.
pub fn map_novice(result: &MapResult) -> String {
    let mut out = format!("This codebase has {} files. ", result.total_files);
    out.push_str(&match result.hotspots.first() {
        Some((s, n)) => format!(
            "The most relied-upon part is `{}`, used in {n} places. ",
            s.name
        ),
        None => "No part of it stands out as especially relied-upon yet. ".to_string(),
    });
    if let Some(f) = result
        .largest_files
        .first()
        .filter(|f| result.median_file_lines > 0 && f.lines >= result.median_file_lines * 3)
    {
        out.push_str(&format!(
            "`{}` is much bigger than a typical file here ({} lines vs. about {}), which often means it does too many jobs. ",
            f.path, f.lines, result.median_file_lines
        ));
    }
    if let Some(p) = result.patterns.families.first() {
        out.push_str(&format!(
            "It has {} interchangeable versions of `{}`, so adding another one follows a set recipe: {}. ",
            p.members.len(),
            p.base.name,
            super::patterns::recipe(p)
        ));
    }
    if !result.cycles.is_empty() {
        out.push_str(&format!(
            "{} group(s) of files depend on each other in a loop, which can make changes harder to reason about. ",
            result.cycles.len()
        ));
    }
    if !result.dead.is_empty() {
        out.push_str(&format!("{} part(s) of the code don't appear to be used anywhere else — worth checking if they're still needed.", result.dead.len()));
    }
    out.push('\n');
    out
}
