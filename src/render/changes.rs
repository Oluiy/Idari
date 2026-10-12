//! `idari changes` rendering. Split out of `render/mod.rs` alongside
//! `map.rs` once both grew real formatting logic (truncation, color) —
//! see that module's doc comment for the shared rules.
//!
//! Sections come in order of *risk*, not of size: a changed signature with
//! live callers, a new side effect, or a new dependency is what a reviewer
//! must see; a long list of additions is context and comes last.

use anyhow::Result;

use crate::changes::{ChangeReport, Severity, SymbolFact};
use crate::graph::SymbolKind;
use crate::query::effects::EffectSource;

use super::explain::effect_list;
use super::style::{
    names, short_qualified, styled, truncate, ADDED, ATTENTION, EFFECT, HEADING, KIND, MOVED, NAME,
    PATH, PATTERN, REMOVED,
};

/// Per-category cap before a list gets an "N more" note instead of
/// printing every row — a real repo's first `idari changes` against a big
/// diff can easily have 100+ additions, and a wall of them is exactly the
/// "no one will want to read this" problem this exists to avoid. `--json`
/// always has the full list; this is only about what's worth putting on a
/// human's screen.
const LIST_LIMIT: usize = 15;

/// How many trailing qualified-name segments to keep in list rows — see
/// `style::short_qualified`'s doc comment for why this differs from
/// `explain`'s always-full-name display.
const KEEP_SEGMENTS: usize = 3;

/// Call sites listed per changed signature before summarising.
const CALLER_LIMIT: usize = 5;

/// The change report as JSON.
pub fn changes_json(report: &ChangeReport) -> Result<String> {
    Ok(serde_json::to_string_pretty(report)?)
}

/// The change report as text, most important section first.
pub fn changes_dev(report: &ChangeReport) -> String {
    let sections = [
        review_first(report),
        effects_section(
            &report.gained_effects,
            "existing code gained side effects",
            "now",
        ),
        conformance(report),
        signature_changes(report),
        dependencies(report),
        effects_section(&report.new_code_effects, "new code with side effects", ""),
        removed(report),
        moved(report),
        layout(report),
        added(report),
    ];
    let body: String = sections.concat();
    let mut out = format!(
        "{}\n\n",
        styled(
            HEADING,
            &format!("Structural changes since {}", report.since)
        )
    );
    if body.is_empty() {
        // Say what *was* seen, so "nothing" doesn't read as "broken".
        match report.edited_files.len() {
            0 => out.push_str("No structural changes detected.\n"),
            n => out.push_str(&format!(
                "No structural changes: the working tree differs from {} only in \
                 non-structural edits ({n} file{}: {}).\n\
                 (Comments, strings, formatting, or body edits that add no symbol, \
                 side effect, dependency or signature change.)\n",
                report.since,
                if n == 1 { "" } else { "s" },
                report.edited_files.join(", ")
            )),
        }
    } else {
        out.push_str(&body);
    }
    out
}

/// What changes the app's behaviour from the outside, before any detail:
/// new HTTP endpoints, rewired startup (DI, middleware and its order,
/// routes), and changed config files. In a symbol list these are buried
/// under DTO properties; here they come first.
fn review_first(report: &ChangeReport) -> String {
    let mut out = String::new();
    if !report.new_endpoints.is_empty() {
        out.push_str(&format!(
            "{} ({}):\n",
            styled(ATTENTION, "new HTTP endpoints"),
            report.new_endpoints.len()
        ));
        for e in &report.new_endpoints {
            let routes: Vec<&str> = e
                .attrs
                .iter()
                .filter(|a| a.is_route())
                .map(|a| a.name.as_str())
                .collect();
            out.push_str(&format!(
                "  [{}] {} {}\n",
                routes.join(", "),
                styled(NAME, &short(e)),
                styled(PATH, &e.file)
            ));
        }
        out.push('\n');
    }
    for w in &report.wiring {
        out.push_str(&format!(
            "{} in {}:\n",
            styled(ATTENTION, "startup wiring changed"),
            styled(PATH, &w.file)
        ));
        for line in &w.added {
            out.push_str(&format!("  {} {line}\n", styled(ADDED, "+")));
        }
        for line in &w.removed {
            out.push_str(&format!("  {} {line}\n", styled(REMOVED, "-")));
        }
        if let Some((before, after)) = &w.reordered {
            out.push_str(&format!(
                "  {} middleware reordered, was: {}\n                          now: {}\n",
                styled(MOVED, "~"),
                before.join(" → "),
                after.join(" → ")
            ));
        }
        out.push('\n');
    }
    if !report.other_changed_files.is_empty() {
        out.push_str(&format!(
            "{} ({}): {}\n\n",
            styled(ATTENTION, "config and other non-source files changed"),
            report.other_changed_files.len(),
            report.other_changed_files.join(", ")
        ));
    }
    out
}

/// New code checked against the patterns the old code followed. Warnings
/// (the change goes against a pattern) come before notes (it extends one).
fn conformance(report: &ChangeReport) -> String {
    if report.conformance.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "{} ({}):\n",
        styled(REMOVED, "pattern conformance"),
        report.conformance.len()
    );
    for f in &report.conformance {
        let mark = match f.severity {
            Severity::Warning => styled(REMOVED, "warning"),
            Severity::Note => styled(ADDED, "note"),
        };
        let at =
            f.at.as_deref()
                .map(|a| format!(" {}", styled(PATH, &format!("({a})"))))
                .unwrap_or_default();
        out.push_str(&format!(
            "  {mark} {} {}{at}\n",
            styled(PATTERN, &format!("[{}]", f.pattern)),
            names(&f.message)
        ));
    }
    out.push('\n');
    out
}

/// A symbol's name shortened to its last few segments.
fn short(fact: &SymbolFact) -> String {
    short_qualified(&fact.qualified, KEEP_SEGMENTS)
}

/// The "changed signatures" section: before, after, and the callers to re-check.
fn signature_changes(report: &ChangeReport) -> String {
    if report.signature_changes.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "{} ({}) — check every caller still passes the right arguments:\n",
        styled(REMOVED, "changed signatures"),
        report.signature_changes.len()
    );
    // Changes with live callers first: those are the ones that can break.
    let mut changes: Vec<_> = report.signature_changes.iter().collect();
    changes.sort_by_key(|c| std::cmp::Reverse(c.callers.len()));
    for c in changes {
        out.push_str(&format!(
            "  {} {} in {}\n",
            styled(KIND, c.symbol.kind.as_str()),
            styled(NAME, &short(&c.symbol)),
            styled(PATH, &c.symbol.file)
        ));
        out.push_str(&format!(
            "    {} {}\n    {}  {}\n",
            styled(REMOVED, "before:"),
            c.before.as_deref().unwrap_or("?"),
            styled(ADDED, "after:"),
            c.after.as_deref().unwrap_or("?")
        ));
        if !c.callers.is_empty() {
            let (shown, hidden) = truncate(&c.callers, CALLER_LIMIT);
            let more = if hidden > 0 {
                format!(", … and {hidden} more")
            } else {
                String::new()
            };
            let sites: Vec<String> = shown.iter().map(|s| styled(PATH, s)).collect();
            out.push_str(&format!(
                "    {} to re-check: {}{more}\n",
                styled(ATTENTION, &format!("{} caller(s)", c.callers.len())),
                sites.join(", ")
            ));
        }
    }
    out.push('\n');
    out
}

/// One list of `(symbol, effects)` under `heading`. `verb` reads "now" for
/// code that existed before ("`save` now file I/O"), empty for new code.
fn effects_section(list: &[(SymbolFact, Vec<EffectSource>)], heading: &str, verb: &str) -> String {
    if list.is_empty() {
        return String::new();
    }
    let mut out = format!("{} ({}):\n", styled(EFFECT, heading), list.len());
    let (shown, hidden) = truncate(list, LIST_LIMIT);
    for (fact, effects) in shown {
        let joiner = if verb.is_empty() {
            ":".to_string()
        } else {
            format!(" {verb}")
        };
        out.push_str(&format!(
            "  {}{joiner} {}\n",
            styled(NAME, &short(fact)),
            styled(EFFECT, &effect_list(effects))
        ));
    }
    push_more_note(&mut out, hidden);
    out.push('\n');
    out
}

/// The "dependencies" section: external packages added and removed.
fn dependencies(report: &ChangeReport) -> String {
    let mut out = String::new();
    for (label, deps) in [
        ("new external dependencies", &report.new_external_deps),
        (
            "removed external dependencies",
            &report.removed_external_deps,
        ),
    ] {
        if !deps.is_empty() {
            out.push_str(&format!(
                "{}: {}\n",
                styled(ATTENTION, label),
                styled(NAME, &deps.join(", "))
            ));
        }
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// The "removed" section.
fn removed(report: &ChangeReport) -> String {
    if report.removed.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "{} ({}):\n",
        styled(REMOVED, "removed"),
        report.removed.len()
    );
    let (shown, hidden) = truncate(&report.removed, LIST_LIMIT);
    for fact in shown {
        out.push_str(&format!(
            "  {} {} (was in {})\n",
            styled(KIND, fact.kind.as_str()),
            styled(NAME, &short(fact)),
            styled(PATH, &fact.file)
        ));
    }
    push_more_note(&mut out, hidden);
    out.push('\n');
    out
}

/// The "moved" section: symbols that changed file, reported once rather than as removed + added.
fn moved(report: &ChangeReport) -> String {
    if report.moved.is_empty() {
        return String::new();
    }
    let mut out = format!("{} ({}):\n", styled(MOVED, "moved"), report.moved.len());
    let (shown, hidden) = truncate(&report.moved, LIST_LIMIT);
    for (fact, old_file) in shown {
        out.push_str(&format!(
            "  {} {}: {} -> {}\n",
            styled(KIND, fact.kind.as_str()),
            styled(NAME, &short(fact)),
            styled(PATH, old_file),
            styled(PATH, &fact.file)
        ));
    }
    push_more_note(&mut out, hidden);
    out.push('\n');
    out
}

/// Directory and symbol-less file changes. Files that contributed *no*
/// symbols (pure re-exports, config) are listed here so a whole new file
/// never goes unmentioned; files with symbols are named under `added`.
fn layout(report: &ChangeReport) -> String {
    let mut out = String::new();
    for (label, items) in [
        ("new top-level directories", &report.new_top_level_dirs),
        (
            "removed top-level directories",
            &report.removed_top_level_dirs,
        ),
        (
            "new files (no top-level symbols detected)",
            &report.new_files,
        ),
        (
            "removed files (no top-level symbols detected)",
            &report.removed_files,
        ),
        (
            "new test files (symbols hidden; --include-tests to show)",
            &report.new_test_files,
        ),
        (
            "removed test files (symbols hidden; --include-tests to show)",
            &report.removed_test_files,
        ),
    ] {
        if !items.is_empty() {
            out.push_str(&format!("{label}: {}\n", items.join(", ")));
        }
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Grouped by file, not one flat interleaved list: a new file's worth of
/// symbols reads as one clear fact ("this file is new, here's what's in
/// it"). New files sort first — they're usually the more significant fact.
fn added(report: &ChangeReport) -> String {
    if report.added.is_empty() {
        return String::new();
    }
    let mut out = format!("{} ({}):\n", styled(ADDED, "added"), report.added.len());
    let mut by_file: Vec<(&str, Vec<&SymbolFact>)> = Vec::new();
    for fact in &report.added {
        match by_file.iter_mut().find(|(f, _)| *f == fact.file) {
            Some((_, v)) => v.push(fact),
            None => by_file.push((&fact.file, vec![fact])),
        }
    }
    let new_file_set: std::collections::HashSet<&str> = report
        .entirely_new_files
        .iter()
        .map(String::as_str)
        .collect();
    by_file.sort_by_key(|(file, facts)| {
        (!new_file_set.contains(file), std::cmp::Reverse(facts.len()))
    });

    let (shown, hidden_files) = truncate(&by_file, LIST_LIMIT);
    for (file, facts) in shown {
        let tag = if new_file_set.contains(file) {
            styled(ADDED, " — NEW FILE")
        } else {
            String::new()
        };
        out.push_str(&format!(
            "  {}{tag} ({}):\n",
            styled(PATH, file),
            facts.len()
        ));
        for line in added_lines(facts) {
            out.push_str(&format!("    {line}\n"));
        }
    }
    if hidden_files > 0 {
        out.push_str(&format!(
            "  … and {hidden_files} more file(s) (see --json for the full list)\n"
        ));
    }
    out.push('\n');
    out
}

/// One file's added symbols, most telling first. A new type whose added
/// members are only properties/fields (a DTO) is one line, "data type `X`
/// (22 properties)", not 22 lines; its members aren't listed.
fn added_lines(facts: &[&SymbolFact]) -> Vec<String> {
    let member_of = |m: &SymbolFact, owner: &SymbolFact| {
        m.qualified
            .strip_prefix(&owner.qualified)
            .is_some_and(|rest| rest.starts_with('.') && !rest[1..].contains('.'))
    };
    let is_data_member =
        |f: &SymbolFact| matches!(f.kind, SymbolKind::Property | SymbolKind::Field);
    let mut data_types: Vec<(&SymbolFact, usize)> = Vec::new();
    let mut collapsed: Vec<&str> = Vec::new();
    for ty in facts.iter().filter(|f| f.kind == SymbolKind::Class) {
        let members: Vec<&&SymbolFact> = facts.iter().filter(|m| member_of(m, ty)).collect();
        if !members.is_empty() && members.iter().all(|m| is_data_member(m)) {
            data_types.push((ty, members.len()));
            collapsed.push(&ty.qualified);
            collapsed.extend(members.iter().map(|m| m.qualified.as_str()));
        }
    }

    let mut lines = Vec::new();
    for fact in facts
        .iter()
        .filter(|f| !collapsed.contains(&f.qualified.as_str()))
    {
        let attrs = if fact.attrs.is_empty() {
            String::new()
        } else {
            let names: Vec<&str> = fact.attrs.iter().map(|a| a.name.as_str()).collect();
            format!(" [{}]", names.join(", "))
        };
        lines.push(format!(
            "{} {}{attrs}",
            styled(KIND, fact.kind.as_str()),
            styled(NAME, &short(fact))
        ));
    }
    for (ty, n) in data_types {
        lines.push(format!(
            "data type {} ({n} {})",
            styled(NAME, &short(ty)),
            if n == 1 { "property" } else { "properties" }
        ));
    }
    lines
}

/// Adds "(+N more)" when a list was cut short.
fn push_more_note(out: &mut String, hidden: usize) {
    if hidden > 0 {
        out.push_str(&format!(
            "  … and {hidden} more (see --json for the full list)\n"
        ));
    }
}
