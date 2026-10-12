//! Pattern conformance: does the new code follow the patterns the codebase
//! already used *before* this change?
//!
//! The patterns are detected on the **old** commit (what the team has
//! established), then every edge that exists only in the **new** graph is
//! checked against them. Old edges are never reported: this is about what
//! the change introduced.
//!
//! | Check              | Warns when new code...                                   |
//! |--------------------|----------------------------------------------------------|
//! | Factory bypass     | constructs a family member directly, not via its factory |
//! | Singleton bypass   | creates another instance of a shared single instance     |
//! | Facade bypass      | (a former facade client) calls a subsystem behind it     |
//! | New family member  | adds an implementation the factory doesn't build (warn), |
//! |                    | or one it does (note)                                    |
//!
//! Test code never triggers a finding (tests construct things freely).
//! To add a check: write a `fn <check>(cx: &Compare) -> Vec<Finding>` and
//! call it from `check`.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde::Serialize;

use crate::graph::{Edge, EdgeKind, Symbol};
use crate::query::patterns::{self, Patterns};
use crate::store::Store;
use crate::testcode::is_test_code;

use super::facts::SymbolFact;

/// How much a finding matters: goes against a pattern, or just extends one.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The change goes against an established pattern.
    Warning,
    /// The change extends a pattern correctly; worth knowing.
    Note,
}

/// One note about how a change fits the codebase's existing patterns.
#[derive(Serialize, Clone)]
pub struct Finding {
    pub severity: Severity,
    /// Which pattern it concerns: "factory", "singleton", "facade", ...
    pub pattern: &'static str,
    pub message: String,
    /// `file:line` of the new code, when known.
    pub at: Option<String>,
}

/// The two graphs side by side, with the old patterns and the new edges.
/// (The lifetime ties `new_edges` to the symbol/edge lists loaded in
/// `check`.)
struct Compare<'a> {
    old: Patterns,
    new: Patterns,
    /// Edges only in the new graph, with both ends resolved to symbols.
    new_edges: Vec<(&'a Edge, &'a Symbol, &'a Symbol)>,
    /// Every edge of the new graph, resolved (for "does the factory build
    /// this member *now*", which may use an edge that already existed).
    new_all: Vec<(&'a Edge, &'a Symbol, &'a Symbol)>,
}

/// Compares the old and new code's patterns and reports how the added code fits them.
pub(super) fn check(old: &Store, new: &Store, added: &[SymbolFact]) -> Result<Vec<Finding>> {
    let old_symbols = old.all_symbols()?;
    let new_symbols = new.all_symbols()?;
    let old_edges = old.all_edges()?;
    let new_edge_list = new.all_edges()?;

    // Symbol ids differ between the two graphs only when a symbol moved or
    // changed shape, so edges are compared by qualified name + kind.
    let old_by_id: HashMap<&str, &Symbol> =
        old_symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let new_by_id: HashMap<&str, &Symbol> =
        new_symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let old_keys: HashSet<(&str, &str, EdgeKind)> = old_edges
        .iter()
        .filter_map(|e| {
            let (src, dst) = (
                old_by_id.get(e.src.as_str())?,
                old_by_id.get(e.dst.as_str())?,
            );
            Some((src.qualified.as_str(), dst.qualified.as_str(), e.kind))
        })
        .collect();
    let new_all: Vec<(&Edge, &Symbol, &Symbol)> = new_edge_list
        .iter()
        .filter_map(|e| {
            Some((
                e,
                *new_by_id.get(e.src.as_str())?,
                *new_by_id.get(e.dst.as_str())?,
            ))
        })
        .collect();
    let new_edges = new_all
        .iter()
        .filter(|(e, src, dst)| {
            !old_keys.contains(&(src.qualified.as_str(), dst.qualified.as_str(), e.kind))
        })
        .filter(|(_, src, _)| !is_test(src))
        .copied()
        .collect();

    let cx = Compare {
        old: patterns::detect_in_store(old, false)?,
        new: patterns::detect_in_store(new, false)?,
        new_edges,
        new_all,
    };
    let mut out = factory_bypass(&cx);
    out.extend(singleton_bypass(&cx));
    out.extend(facade_bypass(&cx));
    out.extend(new_members(&cx, added));
    out.sort_by_key(|f| f.severity != Severity::Warning); // warnings first
    Ok(out)
}

/// Whether a symbol is test code (left out of findings).
fn is_test(s: &Symbol) -> bool {
    s.spans
        .first()
        .is_some_and(|sp| is_test_code(&sp.file, &s.qualified))
}

/// An edge's call site as `file:line`, if it has one.
fn site(e: &Edge) -> Option<String> {
    e.via
        .as_ref()
        .map(|v| format!("{}:{}", v.file, v.start_line))
}

/// Is `edge` a construction of `target` (the type, or one of its methods
/// such as `new`)?
fn constructs(edge: &Edge, dst: &Symbol, target: &str) -> bool {
    let reaches = dst.qualified == target
        || dst
            .qualified
            .rsplit_once('.')
            .is_some_and(|(owner, _)| owner == target);
    reaches && matches!(edge.kind, EdgeKind::Instantiates | EdgeKind::Calls)
}

/// New code building a family member itself instead of going through the
/// family's factory.
fn factory_bypass(cx: &Compare) -> Vec<Finding> {
    let mut out = Vec::new();
    for family in &cx.old.families {
        let Some(factory) = &family.factory else {
            continue;
        };
        for member in &family.members {
            for (e, src, dst) in &cx.new_edges {
                let inside = src.qualified == factory.at.qualified
                    || src.qualified.starts_with(&format!("{}.", member.qualified));
                if !inside && constructs(e, dst, &member.qualified) {
                    out.push(Finding {
                        severity: Severity::Warning,
                        pattern: "factory",
                        message: format!(
                            "`{}` creates `{}` directly; `{}` implementations are built by `{}`",
                            src.name, member.name, family.base.name, factory.at.name
                        ),
                        at: site(e),
                    });
                }
            }
        }
    }
    out
}

/// New code creating a second instance of a type the codebase shared one of.
fn singleton_bypass(cx: &Compare) -> Vec<Finding> {
    let mut out = Vec::new();
    for s in &cx.old.singletons {
        let allowed: Vec<&str> = std::iter::once(s.instance.qualified.as_str())
            .chain(s.constructor.as_ref().map(|c| c.qualified.as_str()))
            .collect();
        for (e, src, dst) in &cx.new_edges {
            if !allowed.contains(&src.qualified.as_str()) && constructs(e, dst, &s.class.qualified)
            {
                out.push(Finding {
                    severity: Severity::Warning,
                    pattern: "singleton",
                    message: format!(
                        "`{}` creates another `{}`; the codebase shares one, `{}`",
                        src.name, s.class.name, s.instance.name
                    ),
                    at: site(e),
                });
            }
        }
    }
    out
}

/// A caller that used to go through a facade now calls a subsystem behind
/// it directly.
fn facade_bypass(cx: &Compare) -> Vec<Finding> {
    let mut out = Vec::new();
    for f in &cx.old.facades {
        let clients: HashSet<&str> = f.clients.iter().map(|c| c.qualified.as_str()).collect();
        for (e, src, dst) in &cx.new_edges {
            let into_subsystem = f.subsystems.contains(&dst.module_path);
            if e.kind == EdgeKind::Calls
                && clients.contains(src.qualified.as_str())
                && into_subsystem
            {
                out.push(Finding {
                    severity: Severity::Warning,
                    pattern: "facade",
                    message: format!(
                        "`{}` now calls `{}` in {} directly instead of going through `{}`",
                        src.name, dst.name, dst.module_path, f.at.name
                    ),
                    at: site(e),
                });
            }
        }
    }
    out
}

/// Does `factory` construct `member` in the new graph, directly or through
/// a one-member constructor (Go's `NewX()`)?
fn builds(cx: &Compare, factory: &str, member: &str) -> bool {
    let direct = |src: &str| {
        cx.new_all
            .iter()
            .any(|(e, s, d)| s.qualified == src && constructs(e, d, member))
    };
    direct(factory)
        || cx.new_all.iter().any(|(e, s, d)| {
            s.qualified == factory && e.kind == EdgeKind::Calls && direct(&d.qualified)
        })
}

/// Added types that joined a family: a warning when its factory doesn't
/// build them yet (a new implementation nothing constructs never runs).
fn new_members(cx: &Compare, added: &[SymbolFact]) -> Vec<Finding> {
    let added: HashSet<&str> = added.iter().map(|f| f.qualified.as_str()).collect();
    let mut out = Vec::new();
    for family in &cx.new.families {
        // The factory the team established (old graph) is the one a new
        // member must be wired into. The new graph's own factory can't be
        // used: a forgotten member drops it below the factory threshold.
        let factory = cx
            .old
            .families
            .iter()
            .find(|old| old.base.qualified == family.base.qualified)
            .and_then(|old| old.factory.as_ref())
            .or(family.factory.as_ref());
        for m in family
            .members
            .iter()
            .filter(|m| added.contains(m.qualified.as_str()))
        {
            let (severity, wiring) = match factory {
                Some(f) if builds(cx, &f.at.qualified, &m.qualified) => {
                    (Severity::Note, format!(" — `{}` builds it", f.at.name))
                }
                Some(f) => (
                    Severity::Warning,
                    format!(
                        " — `{}` doesn't build it yet ({}:{}), so it never runs",
                        f.at.name, f.at.file, f.at.line
                    ),
                ),
                None => (Severity::Note, String::new()),
            };
            out.push(Finding {
                severity,
                pattern: "strategy",
                message: format!(
                    "`{}` is a new `{}` implementation (now {}){wiring}",
                    m.name,
                    family.base.name,
                    family.members.len()
                ),
                at: Some(format!("{}:{}", m.file, m.line)),
            });
        }
    }
    out
}
