//! `idari explain` rendering, one function per audience tier.

use anyhow::Result;

use crate::graph::{Confidence, Edge, Symbol, SymbolKind};
use crate::query::effects::EffectSource;
use crate::query::ExplainResult;

use super::style::{styled, DIM, EFFECT, GUESS, HEADING, HTTP, KIND, LIKELY, NAME, PATH};

/// Plain-language phrase for an `EffectSet::labels` label (novice view).
fn phrase(label: &str) -> &'static str {
    match label {
        "file I/O" => "reads or writes files",
        "network" => "makes network calls",
        "database" => "talks to a database",
        "environment" => "reads environment variables",
        "subprocess" => "runs other programs",
        _ => "changes shared state",
    }
}

/// `file I/O (via fsWrite.writeFile), subprocess`: each effect, and for one
/// that comes from a helper, the helper that performs it.
pub(super) fn effect_list(effects: &[EffectSource]) -> String {
    let parts: Vec<String> = effects
        .iter()
        .map(|e| match &e.via {
            Some(via) => format!("{} (via {})", e.effect, short_via(via)),
            None => e.effect.to_string(),
        })
        .collect();
    parts.join(", ")
}

/// `src/util/fsWrite.writeFile` -> `fsWrite.writeFile`; `crate::a::b.f` ->
/// `b.f`. Enough to find it; `explain` on that name gives the rest.
fn short_via(qualified: &str) -> &str {
    let after_path = qualified.rsplit('/').next().unwrap_or(qualified);
    after_path.rsplit("::").next().unwrap_or(after_path)
}

/// Where a symbol is defined, as `file:line`.
fn location(s: &Symbol) -> String {
    s.spans
        .first()
        .map(|sp| format!("{}:{}", sp.file, sp.start_line))
        .unwrap_or_else(|| "<no span>".to_string())
}

/// The explain result as JSON.
pub fn explain_json(result: &ExplainResult) -> Result<String> {
    Ok(serde_json::to_string_pretty(result)?)
}

/// The explain result as text: signature, callers, callees, effects, HTTP links.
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

    let mut any_uncertain = false;
    for m in &result.matches {
        let s = &m.symbol;
        out.push_str(&format!(
            "## {} {}\n",
            styled(KIND, s.kind.as_str()),
            styled(NAME, &format!("`{}`", s.qualified))
        ));
        out.push_str(&format!("  at {}\n", styled(PATH, &location(s))));
        if let Some(sig) = &s.signature {
            out.push_str(&format!("  {} {sig}\n", styled(DIM, "signature:")));
        }
        if let Some(doc) = s.doc.as_deref().filter(|d| !d.is_empty()) {
            out.push_str(&format!("  {} {doc}\n", styled(DIM, "doc:")));
        }
        if !m.effects.is_empty() {
            out.push_str(&format!(
                "  {} {}\n",
                styled(DIM, "effects:"),
                styled(EFFECT, &effect_list(&m.effects))
            ));
        }
        if s.spans.len() > 1 {
            out.push_str(&format!(
                "  spans across {} files (partial/merged definition)\n",
                s.spans.len()
            ));
        }

        for (title, edges) in [("callees", &m.callees), ("callers", &m.callers)] {
            out.push_str(&format!(
                "  {} ({}):\n",
                styled(HEADING, title),
                edges.len()
            ));
            for (edge, other) in edges {
                any_uncertain |= edge.confidence != Confidence::Exact;
                out.push_str(&edge_line(edge, other, title == "callers"));
            }
            if edges.is_empty() {
                out.push_str("    (none resolved)\n");
            }
            // Callers matched through an untyped receiver say how, so the
            // reader can judge the [likely] tag instead of taking it on faith.
            if let (true, Some(reason)) = (title == "callers", &m.untyped_callers_reason) {
                out.push_str(&format!(
                    "    {}\n",
                    styled(LIKELY, &format!("([likely] callers: {reason})"))
                ));
            }
        }
        for (title, links, incoming) in [
            ("called over HTTP by", &m.http_callers, true),
            ("calls over HTTP", &m.http_calls, false),
        ] {
            if links.is_empty() {
                continue;
            }
            any_uncertain = true;
            out.push_str(&format!(
                "  {} ({}):\n",
                styled(HEADING, title),
                links.len()
            ));
            for link in links {
                out.push_str(&super::routes::link_line(link, incoming));
            }
        }
        out.push('\n');
    }

    // Self-contained: a reader shouldn't need ARCHITECTURE.md to know what
    // these tags mean. Only shown when one actually appears above.
    if any_uncertain {
        out.push_str("how sure Idari is about each line above:\n");
        out.push_str("  untagged = followed a real import or definition — trust it\n  ");
        out.push_str(&format!(
            "{} = matched via an import or other context clue, not textually certain\n  ",
            styled(LIKELY, "[likely]")
        ));
        out.push_str(&format!(
            "{} = matched only by name — could well be the wrong one\n",
            styled(GUESS, "[guess]")
        ));
        out.push_str(&format!(
            "  {} = a frontend call matched to a backend route by its URL, not followed through code\n",
            styled(HTTP, "[http]")
        ));
        out.push_str("  confirm one for good with `idari pin` — it never has to guess it again\n");
    }
    out
}

/// Confidence is never hidden (ARCHITECTURE.md §4.3): `exact` renders
/// silently; `likely`/`guess` are always tagged, and colored as a second,
/// redundant signal — the text must still carry the meaning when color is
/// stripped (piped output, `NO_COLOR`).
///
/// A caller's location is the *call site* (`edge.via`), because "where is
/// this called?" is the question being asked; a callee's is where it's
/// defined, which is where you'd go to read it.
fn edge_line(edge: &Edge, other: &Symbol, is_caller: bool) -> String {
    let tag = match edge.confidence {
        Confidence::Exact => String::new(),
        Confidence::Likely => format!(" {}", styled(LIKELY, "[likely]")),
        Confidence::Guess => format!(" {}", styled(GUESS, "[guess]")),
    };
    let at = match (&edge.via, is_caller) {
        (Some(via), true) => format!("{}:{}", via.file, via.start_line),
        _ => location(other),
    };
    format!(
        "    {} {} ({}) at {}{tag}\n",
        styled(DIM, edge.kind.as_str()),
        styled(NAME, &other.qualified),
        styled(KIND, other.kind.as_str()),
        styled(PATH, &at),
    )
}

/// A symbol kind in plain words ("a function"), for the novice view.
fn kind_word(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Function => "a function",
        SymbolKind::Method => "a method",
        SymbolKind::Class => "a class",
        SymbolKind::Interface => "an interface",
        SymbolKind::Enum => "an enum",
        SymbolKind::Const => "a constant",
        SymbolKind::Property => "a property",
        SymbolKind::Field => "a field",
        SymbolKind::Module => "a file",
        SymbolKind::TypeAlias => "a type",
    }
}

/// "a", "a and b", "a, b, and c".
fn join_phrases(parts: &[&str]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// Full words, no jargon, no file:line noise — for a non-technical reader
/// asking "what is this for," not "where exactly is it."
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
        let file = s
            .spans
            .first()
            .map(|sp| sp.file.as_str())
            .unwrap_or("an unknown file");
        out.push_str(&format!(
            "`{}` is {} defined in `{file}`.\n",
            s.name,
            kind_word(s.kind)
        ));
        if !m.http_callers.is_empty() {
            out.push_str("The website or app's frontend calls it over the web (matched by its web address, so worth checking).\n");
        }
        out.push_str(&match m.callers.len() + m.http_callers.len() {
            0 => "Nothing else in the codebase calls it directly — it may be a starting point (like a page or a button action), or it may not be used anymore.\n".to_string(),
            1 => "One other part of the codebase uses it.\n".to_string(),
            n => format!("{n} other parts of the codebase use it.\n"),
        });
        if !m.callees.is_empty() {
            let n = m.callees.len();
            out.push_str(&format!(
                "It relies on {n} other part{} of the codebase to do its job.\n",
                if n == 1 { "" } else { "s" }
            ));
        }
        let phrases: Vec<_> = m.effects.iter().map(|e| phrase(e.effect)).collect();
        if !phrases.is_empty() {
            out.push_str(&format!("It {}.\n", join_phrases(&phrases)));
        }
        out.push('\n');
    }
    out
}

/// Everything `dev` shows, plus blast radius — "what breaks if I change
/// this". `blast_radii` is index-aligned with `result.matches`, computed
/// by the caller so this stays a pure formatter.
pub fn explain_architect(result: &ExplainResult, blast_radii: &[Vec<Symbol>]) -> String {
    let mut out = explain_dev(result);
    for blast in blast_radii.iter().filter(|b| !b.is_empty()) {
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
