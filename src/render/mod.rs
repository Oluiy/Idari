//! Audience-tiered rendering (ARCHITECTURE.md §8). All prose here is
//! deterministic string formatting over graph facts already computed by
//! `src/query/`; nothing here inspects source code or makes a judgment
//! call the query layer didn't already make.

use anyhow::Result;
use clap::ValueEnum;

use crate::changes::ChangeReport;
use crate::graph::{Confidence, Edge, Symbol, SymbolKind};
use crate::query::map::MapResult;
use crate::query::ExplainResult;

/// The three audiences from the plan's "serving every seniority level"
/// section — `dev` is the default. Chosen as three, not five: seniority
/// isn't a five-point scale in terms of *which facts are needed*, it's
/// three questions ("what's this for" / "where is it, what calls it" /
/// "what breaks if I change it").
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum Level {
    Novice,
    #[default]
    Dev,
    Architect,
}

pub fn explain_json(result: &ExplainResult) -> Result<String> {
    Ok(serde_json::to_string_pretty(result)?)
}

pub fn explain_dev(result: &ExplainResult) -> String {
    if result.matches.is_empty() {
        return format!("No symbol named `{}` found in the index.\n", result.query);
    }

    let mut out = String::new();
    if result.matches.len() > 1 {
        out.push_str(&format!(
            "{} symbols named `{}` — showing all, none picked for you:\n\n",
            result.matches.len(),
            result.query
        ));
    }

    for m in &result.matches {
        let s = &m.symbol;
        let loc = s
            .spans
            .first()
            .map(|sp| format!("{}:{}", sp.file, sp.start_line))
            .unwrap_or_else(|| "<no span>".to_string());
        out.push_str(&format!("## {} `{}`\n", s.kind.as_str(), s.qualified));
        out.push_str(&format!("  at {loc}\n"));
        if let Some(sig) = &s.signature {
            out.push_str(&format!("  signature: {sig}\n"));
        }
        if let Some(doc) = &s.doc {
            if !doc.is_empty() {
                out.push_str(&format!("  doc: {doc}\n"));
            }
        }
        if !s.effects.is_empty() {
            out.push_str(&format!("  effects: {}\n", effects_list(s)));
        }
        if s.spans.len() > 1 {
            out.push_str(&format!(
                "  spans across {} files (partial/merged definition)\n",
                s.spans.len()
            ));
        }

        out.push_str(&format!("  callees ({}):\n", m.callees.len()));
        for (edge, target) in &m.callees {
            out.push_str(&edge_line(edge, target));
        }
        if m.callees.is_empty() {
            out.push_str("    (none resolved)\n");
        }

        out.push_str(&format!("  callers ({}):\n", m.callers.len()));
        for (edge, source) in &m.callers {
            out.push_str(&edge_line(edge, source));
        }
        if m.callers.is_empty() {
            out.push_str("    (none resolved)\n");
        }
        out.push('\n');
    }
    out
}

fn effects_list(s: &Symbol) -> String {
    let e = &s.effects;
    let mut parts = Vec::new();
    if e.io {
        parts.push("file I/O");
    }
    if e.net {
        parts.push("network");
    }
    if e.db {
        parts.push("database");
    }
    if e.env {
        parts.push("environment");
    }
    if e.process {
        parts.push("subprocess");
    }
    if e.global_mut {
        parts.push("mutates globals");
    }
    parts.join(", ")
}

/// Confidence is never hidden (ARCHITECTURE.md §4.3) — `exact` is the only
/// tier rendered silently; `likely`/`guess` are always tagged inline.
fn edge_line(edge: &Edge, other: &Symbol) -> String {
    let loc = other
        .spans
        .first()
        .map(|sp| format!("{}:{}", sp.file, sp.start_line))
        .unwrap_or_else(|| "<no span>".to_string());
    let tag = match edge.confidence {
        Confidence::Exact => String::new(),
        Confidence::Likely => " [likely]".to_string(),
        Confidence::Guess => " [guess]".to_string(),
    };
    format!(
        "    {} {} ({}) at {loc}{tag}\n",
        edge.kind.as_str(),
        other.qualified,
        other.kind.as_str()
    )
}

// ---------------------------------------------------------------------
// explain — novice and architect tiers (`dev` is above, from Phase 2)
// ---------------------------------------------------------------------

fn kind_word(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Function => "a function",
        SymbolKind::Method => "a method",
        SymbolKind::Class => "a class",
        SymbolKind::Interface => "an interface",
        SymbolKind::Enum => "an enum",
        SymbolKind::Const => "a constant",
        SymbolKind::Module => "a file",
        SymbolKind::TypeAlias => "a type",
    }
}

fn effects_sentence(s: &Symbol) -> String {
    let e = &s.effects;
    let mut parts = Vec::new();
    if e.io {
        parts.push("reads or writes files");
    }
    if e.net {
        parts.push("makes network calls");
    }
    if e.db {
        parts.push("talks to a database");
    }
    if e.env {
        parts.push("reads environment variables");
    }
    if e.process {
        parts.push("runs other programs");
    }
    if e.global_mut {
        parts.push("changes shared state");
    }
    match parts.len() {
        0 => String::new(),
        1 => parts[0].to_string(),
        _ => format!(
            "{}, and {}",
            parts[..parts.len() - 1].join(", "),
            parts[parts.len() - 1]
        ),
    }
}

/// Full words, no jargon, no file:line noise — for a non-technical
/// stakeholder asking "what is this for," not "where exactly is it."
pub fn explain_novice(result: &ExplainResult) -> String {
    if result.matches.is_empty() {
        return format!(
            "I couldn't find anything named `{}` in this codebase.\n",
            result.query
        );
    }
    let mut out = String::new();
    for m in &result.matches {
        let s = &m.symbol;
        let loc = s
            .spans
            .first()
            .map(|sp| sp.file.as_str())
            .unwrap_or("an unknown file");
        out.push_str(&format!(
            "`{}` is {} defined in `{}`.\n",
            s.name,
            kind_word(s.kind),
            loc
        ));
        out.push_str(&match m.callers.len() {
            0 => "Nothing else in the codebase calls it directly — it may be a starting point (like a page or a button action), or it may not be used anymore.\n".to_string(),
            1 => "One other part of the codebase uses it.\n".to_string(),
            n => format!("{n} other parts of the codebase use it.\n"),
        });
        if !m.callees.is_empty() {
            out.push_str(&format!(
                "It relies on {} other part{} of the codebase to do its job.\n",
                m.callees.len(),
                if m.callees.len() == 1 { "" } else { "s" }
            ));
        }
        let effects = effects_sentence(s);
        if !effects.is_empty() {
            out.push_str(&format!("It {effects}.\n"));
        }
        out.push('\n');
    }
    out
}

/// Everything `dev` shows, plus blast radius — the "what breaks if I
/// change this" question a senior/principal engineer is actually asking.
/// `blast_radii` is index-aligned with `result.matches`, computed by the
/// caller via `query::blast_radius` (kept out of `render/` so this stays
/// a pure formatter, per the module doc's rule).
pub fn explain_architect(result: &ExplainResult, blast_radii: &[Vec<Symbol>]) -> String {
    let mut out = explain_dev(result);
    for blast in blast_radii {
        if blast.is_empty() {
            continue;
        }
        let mut files: Vec<&str> = blast
            .iter()
            .filter_map(|s| s.spans.first().map(|sp| sp.file.as_str()))
            .collect();
        files.sort_unstable();
        files.dedup();
        out.push_str(&format!(
            "  blast radius: {} symbols across {} file(s) within 3 hops\n",
            blast.len(),
            files.len()
        ));
        out.push_str(&format!("    {}\n\n", files.join(", ")));
    }
    out
}

// ---------------------------------------------------------------------
// changes
// ---------------------------------------------------------------------

pub fn changes_json(report: &ChangeReport) -> Result<String> {
    Ok(serde_json::to_string_pretty(report)?)
}

pub fn changes_dev(report: &ChangeReport) -> String {
    let mut out = format!("Structural changes since {}:\n\n", report.since);
    let mut any = false;

    for (label, dirs) in [
        ("new top-level directories", &report.new_top_level_dirs),
        (
            "removed top-level directories",
            &report.removed_top_level_dirs,
        ),
    ] {
        if !dirs.is_empty() {
            any = true;
            out.push_str(&format!("{label}: {}\n", dirs.join(", ")));
        }
    }
    if any {
        out.push('\n');
    }

    if !report.moved.is_empty() {
        any = true;
        out.push_str(&format!("moved ({}):\n", report.moved.len()));
        for (fact, old_file) in &report.moved {
            out.push_str(&format!(
                "  {} `{}`: {old_file} -> {}\n",
                fact.kind.as_str(),
                fact.qualified,
                fact.file
            ));
        }
        out.push('\n');
    }

    if !report.added.is_empty() {
        any = true;
        out.push_str(&format!("added ({}):\n", report.added.len()));
        for fact in &report.added {
            let attrs = if fact.attrs.is_empty() {
                String::new()
            } else {
                format!(
                    " [{}]",
                    fact.attrs
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            out.push_str(&format!(
                "  {} `{}` in {}{attrs}\n",
                fact.kind.as_str(),
                fact.qualified,
                fact.file
            ));
        }
        out.push('\n');
    }

    if !report.removed.is_empty() {
        any = true;
        out.push_str(&format!("removed ({}):\n", report.removed.len()));
        for fact in &report.removed {
            out.push_str(&format!(
                "  {} `{}` (was in {})\n",
                fact.kind.as_str(),
                fact.qualified,
                fact.file
            ));
        }
        out.push('\n');
    }

    if !report.new_effects.is_empty() {
        any = true;
        out.push_str("new side effects on existing code:\n");
        for (fact, gained) in &report.new_effects {
            out.push_str(&format!(
                "  `{}` now {}\n",
                fact.qualified,
                gained.join(", ")
            ));
        }
        out.push('\n');
    }

    for (label, deps) in [
        ("new external dependencies", &report.new_external_deps),
        (
            "removed external dependencies",
            &report.removed_external_deps,
        ),
    ] {
        if !deps.is_empty() {
            any = true;
            out.push_str(&format!("{label}: {}\n", deps.join(", ")));
        }
    }

    if !any {
        out.push_str("No structural changes detected.\n");
    }
    out
}

// ---------------------------------------------------------------------
// map
// ---------------------------------------------------------------------

pub fn map_json(result: &MapResult) -> Result<String> {
    Ok(serde_json::to_string_pretty(result)?)
}

pub fn map_dev(result: &MapResult) -> String {
    let mut out = format!(
        "{} files, hotspots and possibly-dead code below.\n\n",
        result.total_files
    );

    out.push_str(&format!(
        "hotspots (highest fan-in, top {}):\n",
        result.hotspots.len()
    ));
    for (s, n) in &result.hotspots {
        out.push_str(&format!(
            "  {n:>4} callers  {} `{}`\n",
            s.kind.as_str(),
            s.qualified
        ));
    }
    if result.hotspots.is_empty() {
        out.push_str("  (none — index may be empty or unresolved)\n");
    }

    out.push_str(&format!("\npossibly dead code ({}, no detected callers — entry points and dynamically-invoked code will show up here too):\n", result.dead.len()));
    for s in &result.dead {
        let loc = s
            .spans
            .first()
            .map(|sp| format!("{}:{}", sp.file, sp.start_line))
            .unwrap_or_default();
        out.push_str(&format!(
            "  {} `{}` at {loc}\n",
            s.kind.as_str(),
            s.qualified
        ));
    }
    if result.dead.is_empty() {
        out.push_str("  (none found)\n");
    }

    out.push_str(&format!("\nimport cycles ({}):\n", result.cycles.len()));
    for cycle in &result.cycles {
        out.push_str(&format!("  {}\n", cycle.join(" -> ")));
    }
    if result.cycles.is_empty() {
        out.push_str("  (none found)\n");
    }
    out
}

pub fn map_novice(result: &MapResult) -> String {
    let mut out = format!("This codebase has {} files. ", result.total_files);
    out.push_str(&match result.hotspots.first() {
        Some((s, n)) => format!(
            "The most relied-upon part is `{}`, used in {n} places. ",
            s.name
        ),
        None => "No part of it stands out as especially relied-upon yet. ".to_string(),
    });
    if !result.cycles.is_empty() {
        out.push_str(&format!("{} group(s) of files depend on each other in a loop, which can make changes harder to reason about. ", result.cycles.len()));
    }
    if !result.dead.is_empty() {
        out.push_str(&format!("{} part(s) of the code don't appear to be used anywhere else — worth checking if they're still needed.", result.dead.len()));
    }
    out.push('\n');
    out
}
