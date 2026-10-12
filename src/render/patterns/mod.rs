//! Wording for design patterns, shared by `map` (the full list), `explain`
//! (one symbol's role) and `changes` (new members, conformance). Everything
//! describing a pattern lives here, so a wording change is made once.
//!
//! Layout, one file per Gang of Four category (see `query::patterns`):
//! - `creational.rs`  — Factory, Singleton, Builder
//! - `structural.rs`  — Adapter, Facade
//! - `behavioural.rs` — Strategy families, Observer, Command dispatch
//! - `idioms.rs`      — data tables, scoped resources (RAII)
//! - `roles.rs`       — `explain`'s "what role does this symbol play"
//!
//! Every finding ends with the step a developer should follow ("to add
//! one", "to use it"): the point is keeping the codebase consistent.

mod behavioural;
mod creational;
mod idioms;
mod roles;
mod structural;

use crate::graph::Confidence;
use crate::query::patterns::{Category, Patterns};

use super::style::{names, styled, DIM, GUESS, HEADING, LIKELY, PATH, PATTERN, RECIPE};

pub use behavioural::recipe;
pub use roles::role_of;

/// How many names to list inline before summarising the rest.
const PREVIEW: usize = 6;

/// `map`'s section: every finding, grouped Creational / Structural /
/// Behavioural / Idioms. A category with nothing found is left out.
pub fn patterns_section(p: &Patterns) -> String {
    let groups = [
        (
            Category::Creational,
            creational::render(p),
            "how objects get created",
        ),
        (
            Category::Structural,
            structural::render(p),
            "how types are composed",
        ),
        (
            Category::Behavioural,
            behavioural::render(p),
            "how objects share work",
        ),
        (
            Category::Idiom,
            idioms::render(p),
            "conventions worth keeping",
        ),
    ];
    let found: Vec<_> = groups
        .iter()
        .filter(|(_, body, _)| !body.is_empty())
        .collect();

    let mut out = format!("\n{} ({}):\n", styled(HEADING, "design patterns"), count(p));
    if found.is_empty() {
        out.push_str("  (none found — see `query::patterns` for what each pattern needs)\n\n");
        return out;
    }
    out.push_str(
        "  inferred from what the code declares, constructs, calls and holds, never from\n\
         \x20 naming style. Each ends with how to follow the pattern when you change code.\n\n",
    );
    for (category, body, blurb) in found {
        out.push_str(&format!(
            "  {} {}\n",
            styled(HEADING, &category.as_str().to_uppercase()),
            styled(DIM, &format!("— {blurb}"))
        ));
        out.push_str(&decorate(body));
    }
    out
}

/// One `explain` line: "pattern (Foo): <role>", the advice part ("To add
/// one: …") in the RECIPE colour and names in the NAME colour.
pub fn role_line(symbol: &str, role: &str) -> String {
    let (what, advice) = match role.split_once(". To ") {
        Some((what, rest)) => (what, Some(rest)),
        None => (role, None),
    };
    let mut line = format!(
        "{} {}",
        styled(PATTERN, &format!("pattern ({symbol}):")),
        names(what)
    );
    if let Some(rest) = advice {
        let (label, how) = rest.split_once(": ").unwrap_or((rest, ""));
        line.push_str(&format!(
            ". {} {}",
            styled(RECIPE, &format!("To {label}:")),
            names(how)
        ));
    }
    line
}

/// Colours a category's findings by their shared layout, so each renderer
/// writes plain text: a finding's first line starts `  <pattern>:`
/// (PATTERN colour), its advice line starts `    to …:` (RECIPE colour),
/// and every `name` in backticks gets the NAME colour.
fn decorate(body: &str) -> String {
    body.lines()
        .map(|line| {
            let indent = line.len() - line.trim_start().len();
            let text = line.trim_start();
            let decorated = match text.split_once(": ") {
                Some((label, rest)) if indent == 2 && !label.contains('`') => {
                    format!("{}: {}", styled(PATTERN, label), names(rest))
                }
                Some((label, rest)) if indent == 4 && label.starts_with("to ") => {
                    format!("{} {}", styled(RECIPE, &format!("{label}:")), names(rest))
                }
                _ => names(text),
            };
            format!("{}{decorated}\n", " ".repeat(indent))
        })
        .collect()
}

/// How many patterns were found in total.
fn count(p: &Patterns) -> usize {
    let factories = p.families.iter().filter(|f| f.factory.is_some()).count();
    p.families.len()
        + factories
        + p.singletons.len()
        + p.builders.len()
        + p.adapters.len()
        + p.facades.len()
        + p.observers.len()
        + p.dispatch.len()
        + p.tables.len()
        + usize::from(!p.resources.is_empty())
}

/// The first few names, with "+N more" after.
pub(super) fn preview(names: &[&str]) -> String {
    let more = names.len().saturating_sub(PREVIEW);
    let mut list = names[..names.len().min(PREVIEW)].join(", ");
    if more > 0 {
        list.push_str(&format!(", … and {more} more"));
    }
    list
}

/// A location as `(file:line)`, coloured as a path.
pub(super) fn location(file: &str, line: u32) -> String {
    styled(PATH, &format!("({file}:{line})"))
}

/// ` [likely]` / ` [guess]`, or nothing for exact.
pub(super) fn confidence_tag(c: Confidence) -> String {
    match c {
        Confidence::Exact => String::new(),
        Confidence::Likely => format!(" {}", styled(LIKELY, "[likely]")),
        Confidence::Guess => format!(" {}", styled(GUESS, "[guess]")),
    }
}
