//! **Strategy** (Behavioural) and **Factory** (Creational): interchangeable
//! implementations of one interface, and the one place that picks which.
//!
//! Rules:
//! - A *family* is an interface/trait (Strategy) or base class (Hierarchy)
//!   with `MIN_FAMILY` (3) implementers, from `Implements`/`Extends` edges,
//!   which are declared in the syntax (`impl T for X`, `class X(Base)`). A
//!   family of `MIN_CORROBORATED_FAMILY` (2) counts only with a factory or
//!   a registry list: two implementations alone may be coincidence.
//! - Go declares nothing, so its families come from method sets: a struct
//!   whose methods cover all of an interface's (2+) methods. `Likely`.
//! - The *factory* is the function or lookup table outside the family that
//!   builds or holds at least half of it (and `MIN_ARMS` for families of 3+),
//!   directly or through a one-member constructor (Go's `NewX()`). Its
//!   confidence is the weakest edge it rests on.
//! - The *registry* is whatever holds or takes a list of the base
//!   (`Collects` edges); a constant list is where a new member is added.
//! - The *convention* is where members live (one file / one folder each).
//! - An interface family is only a Strategy when something swaps members:
//!   a factory or registry, or calls to the interface's methods. Otherwise
//!   (a data-only `IEntity`, an interface kept for DI) it's reported as a
//!   *shared interface* under Idioms: a shape to follow, not a pattern.
//! - Implementations matched only by name (`Guess` edges) don't count.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::graph::{Confidence, EdgeKind, Symbol, SymbolKind};
use crate::lang::conventions;

use super::context::{Ctx, SymbolRef};

/// Fewest members for a family seen from structure alone.
const MIN_FAMILY: usize = 3;
/// Fewest members when a factory or registry confirms it.
const MIN_CORROBORATED_FAMILY: usize = 2;
/// Fewest branches for a switch/match to count as choosing a member.
const MIN_ARMS: usize = 3;
/// One-method Go interfaces (`Close()`, `String()`) match far too loosely.
const MIN_STRUCTURAL_METHODS: usize = 2;

/// What kind of family: swappable strategies, a class hierarchy, or a shared interface.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum PatternKind {
    /// Interchangeable implementations of one interface/trait, swapped at
    /// a real point: a factory or registry picks one, or code calls the
    /// interface's methods and whichever implementation is there runs.
    Strategy,
    /// Subclasses of one concrete/base class.
    Hierarchy,
    /// Many types sharing one interface that nothing swaps between: a
    /// data-only contract (`IEntity { Id }`) or an interface kept for
    /// dependency injection. A shape to follow, not the Strategy pattern.
    SharedInterface,
}

impl PatternKind {
    /// The name shown for this kind.
    pub fn as_str(&self) -> &'static str {
        match self {
            PatternKind::Strategy => "strategy family",
            PatternKind::Hierarchy => "class hierarchy",
            PatternKind::SharedInterface => "shared interface",
        }
    }
}

/// Where a family's members are picked or created.
#[derive(Serialize, Clone)]
pub struct Factory {
    pub at: SymbolRef,
    /// How many of the family's members it constructs or calls into.
    pub arms: usize,
    /// Members it never reaches: often a new implementation someone forgot
    /// to wire in, or one deliberately built somewhere else.
    pub missing: Vec<String>,
    pub confidence: Confidence,
}

/// A family of types sharing one base, with where they're chosen and how to add one.
#[derive(Serialize, Clone)]
pub struct Pattern {
    pub kind: PatternKind,
    pub base: SymbolRef,
    pub members: Vec<SymbolRef>,
    /// `Exact` when members declare it, `Likely` when matched by method set.
    pub membership: Confidence,
    pub factory: Option<Factory>,
    /// Functions/types holding or taking a list of the base: the registry.
    pub collected_by: Vec<SymbolRef>,
    /// The constant listing the members, when there is one: where a new
    /// member must be added, or it never runs.
    pub registered_in: Option<SymbolRef>,
    /// Where members live, when they follow one layout rule.
    pub convention: Option<Convention>,
}

/// Where a family's members live on disk, so "add one" can say where.
#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(tag = "layout", content = "dir", rename_all = "snake_case")]
pub enum Convention {
    /// Each member is its own file directly in this directory.
    FilePerMember(String),
    /// Each member has its own subdirectory (module/package) under this one.
    ModulePerMember(String),
}

/// Base id -> (member ids, how sure). Every implementation relationship,
/// even a single one: Adapter needs "implements I" regardless of family
/// size. Declared edges are `Exact`; Go method-set matches `Likely`.
pub(super) type Memberships<'a> = HashMap<&'a str, (HashSet<&'a str>, Confidence)>;

/// Every base type with the types that implement or extend it.
pub(super) fn memberships<'a>(cx: &Ctx<'a>) -> Memberships<'a> {
    let mut out: Memberships = HashMap::new();
    for e in cx.edges {
        if !matches!(e.kind, EdgeKind::Implements | EdgeKind::Extends)
            || e.confidence == Confidence::Guess
        {
            continue;
        }
        let (Some(member), Some(base)) = (cx.get(&e.src), cx.get(&e.dst)) else {
            continue;
        };
        // An interface extending an interface (`ICurrencyRepository :
        // IRepository`) is a narrower contract, not an implementation.
        let widens = member.kind == SymbolKind::Interface;
        if cx.keep(member) && cx.keep(base) && member.id != base.id && !widens {
            out.entry(base.id.as_str())
                .or_insert_with(|| (HashSet::new(), Confidence::Exact))
                .0
                .insert(member.id.as_str());
        }
    }
    for (base, members) in go_structural(cx, &out) {
        out.insert(base, (members, Confidence::Likely));
    }
    out
}

/// Turns memberships into families, keeping only those with real evidence.
pub(super) fn families(cx: &Ctx, memberships: &Memberships) -> Vec<Pattern> {
    let consts: HashSet<&str> = cx
        .symbols
        .iter()
        .filter(|s| s.kind.is_value())
        .map(|s| s.qualified.as_str())
        .collect();
    let called_names: HashSet<&str> = cx.dynamic_calls.iter().map(|(_, n)| n.as_str()).collect();
    // Types declaring properties/fields. An interface with those and no
    // methods is data-only; one with no members Idari sees (a TS interface
    // of function-typed properties) might not be.
    let has_data_members: HashSet<&str> = cx
        .symbols
        .iter()
        .filter(|s| matches!(s.kind, SymbolKind::Property | SymbolKind::Field))
        .filter_map(|s| s.container.as_deref())
        .collect();
    let mut patterns: Vec<Pattern> = memberships
        .iter()
        .filter(|(_, (members, _))| members.len() >= MIN_CORROBORATED_FAMILY)
        .filter_map(|(base_id, (members, membership))| {
            let base = cx.get(base_id)?;
            // A data-only interface (`IEntity { Id }`) has no behaviour to
            // choose between: code creating several entity types isn't a
            // factory of it.
            let data_only = base.kind == SymbolKind::Interface
                && cx.methods(&base.id).is_empty()
                && has_data_members.contains(base.id.as_str());
            let factory = if data_only {
                None
            } else {
                find_factory(cx, members)
            };
            let collected_by = collectors_of(cx, base_id);
            let registered_in = collected_by
                .iter()
                .find(|c| consts.contains(c.qualified.as_str()))
                .cloned();
            let corroborated = factory.is_some() || !collected_by.is_empty();
            if members.len() < MIN_FAMILY && !corroborated {
                return None;
            }
            let mut member_syms: Vec<&Symbol> =
                members.iter().filter_map(|id| cx.get(id)).collect();
            member_syms.sort_by(|a, b| a.qualified.cmp(&b.qualified));
            let chosen = factory.is_some() || !collected_by.is_empty();
            Some(Pattern {
                membership: *membership,
                kind: match base.kind {
                    SymbolKind::Interface if chosen || called_through(cx, base, &called_names) => {
                        PatternKind::Strategy
                    }
                    SymbolKind::Interface => PatternKind::SharedInterface,
                    _ => PatternKind::Hierarchy,
                },
                base: SymbolRef::of(base),
                convention: convention(&member_syms),
                factory,
                collected_by,
                registered_in,
                members: member_syms.into_iter().map(SymbolRef::of).collect(),
            })
        })
        .collect();
    patterns.sort_by(|a, b| {
        b.members
            .len()
            .cmp(&a.members.len())
            .then_with(|| a.base.qualified.cmp(&b.base.qualified))
    });
    patterns
}

/// Is one of the interface's methods called through the interface
/// (a resolved call, or by name on an untyped receiver)? That call is where
/// implementations get swapped. An interface with no methods (`IEntity`)
/// never is.
fn called_through(cx: &Ctx, base: &Symbol, called_names: &HashSet<&str>) -> bool {
    cx.methods(&base.id).iter().any(|m| {
        called_names.contains(m.name.as_str())
            || cx
                .edges_into(&m.id)
                .iter()
                .any(|e| e.kind == EdgeKind::Calls)
    })
}

/// Who holds or takes a list of `base`.
fn collectors_of(cx: &Ctx, base: &str) -> Vec<SymbolRef> {
    let mut seen = HashSet::new();
    let mut out: Vec<SymbolRef> = cx
        .edges_into(base)
        .iter()
        .filter(|e| e.kind == EdgeKind::Collects)
        .filter_map(|e| cx.get(&e.src))
        .filter(|s| cx.keep(s) && seen.insert(s.id.as_str()))
        .map(SymbolRef::of)
        .collect();
    out.sort_by(|a, b| a.qualified.cmp(&b.qualified));
    out
}

/// Go interfaces with no declared implementers: struct types whose methods
/// cover all of the interface's methods. Go files only (elsewhere
/// implementations are declared), interfaces of `MIN_STRUCTURAL_METHODS`+.
fn go_structural<'a>(cx: &Ctx<'a>, declared: &Memberships) -> HashMap<&'a str, HashSet<&'a str>> {
    // Only where the language doesn't declare implementations (Go).
    let by_method_set = |s: &Symbol| {
        s.spans
            .first()
            .and_then(|sp| conventions::lang_of(&sp.file))
            .is_some_and(conventions::implements_by_method_set)
    };
    let names = |owner: &str| -> HashSet<&str> {
        cx.methods(owner).iter().map(|m| m.name.as_str()).collect()
    };
    let types: Vec<&Symbol> = cx
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Class && by_method_set(s) && cx.keep(s))
        .collect();

    let mut out = HashMap::new();
    for iface in cx.symbols.iter().filter(|s| {
        s.kind == SymbolKind::Interface
            && by_method_set(s)
            && cx.keep(s)
            && !declared.contains_key(s.id.as_str())
    }) {
        let required = names(&iface.id);
        if required.len() < MIN_STRUCTURAL_METHODS {
            continue;
        }
        let members: HashSet<&str> = types
            .iter()
            .filter(|t| required.is_subset(&names(&t.id)))
            .map(|t| t.id.as_str())
            .collect();
        if !members.is_empty() {
            out.insert(iface.id.as_str(), members);
        }
    }
    out
}

/// The function or table that picks among these members, if any.
fn find_factory(cx: &Ctx, members: &HashSet<&str>) -> Option<Factory> {
    // A lookup table holding the members (`CHECKERS = {rust: ...}`) is
    // where one gets picked too, so it counts as a chooser.
    let building = |e: &crate::graph::Edge| {
        matches!(
            e.kind,
            EdgeKind::Calls | EdgeKind::Instantiates | EdgeKind::Registers
        )
    };
    // A member building its siblings isn't the family's factory.
    let outside_caller = |id: &str| {
        cx.get(id).filter(|caller| {
            let inside_family = members.contains(caller.id.as_str())
                || caller
                    .container
                    .as_deref()
                    .is_some_and(|c| members.contains(c));
            !inside_family && cx.keep(caller)
        })
    };

    // caller id -> (distinct members reached, weakest confidence used).
    // Only edges into a member or one of its methods can reach it.
    let mut reach: HashMap<&str, (HashSet<&str>, Confidence)> = HashMap::new();
    for &member in members {
        let targets =
            std::iter::once(member).chain(cx.methods(member).iter().map(|m| m.id.as_str()));
        for e in targets
            .flat_map(|t| cx.edges_into(t))
            .filter(|e| building(e))
        {
            if let Some(caller) = outside_caller(&e.src) {
                let entry = reach
                    .entry(caller.id.as_str())
                    .or_insert_with(|| (HashSet::new(), Confidence::Exact));
                entry.0.insert(member);
                entry.1 = entry.1.min(e.confidence);
            }
        }
    }

    // One hop through constructor functions: Go's `NewAnthropicProvider()`
    // builds exactly one member, so calling it counts as building it.
    let constructors: Vec<(&str, &str, Confidence)> = reach
        .iter()
        .filter(|(_, (hit, _))| hit.len() == 1)
        .filter_map(|(id, (hit, c))| hit.iter().next().map(|m| (*id, *m, *c)))
        .collect();
    for (ctor, member, ctor_conf) in constructors {
        for e in cx.edges_into(ctor).iter().filter(|e| building(e)) {
            if let Some(caller) = outside_caller(&e.src) {
                let entry = reach
                    .entry(caller.id.as_str())
                    .or_insert_with(|| (HashSet::new(), Confidence::Exact));
                entry.0.insert(member);
                entry.1 = entry.1.min(e.confidence).min(ctor_conf);
            }
        }
    }

    reach
        .into_iter()
        // A factory resting on name-only (`Guess`) edges is a guess about a
        // guess: not reported.
        .filter(|(_, (hit, confidence))| {
            *confidence != Confidence::Guess
                && hit.len() >= MIN_ARMS.min(members.len())
                && hit.len() * 2 >= members.len()
        })
        .max_by(|(a_id, (a, _)), (b_id, (b, _))| a.len().cmp(&b.len()).then(b_id.cmp(a_id)))
        .and_then(|(id, (hit, confidence))| {
            let mut missing: Vec<String> = members
                .difference(&hit)
                .filter_map(|m| cx.get(m).map(|s| s.name.clone()))
                .collect();
            missing.sort();
            Some(Factory {
                at: SymbolRef::of(cx.get(id)?),
                arms: hit.len(),
                missing,
                confidence,
            })
        })
}

/// A layout rule every member follows, or `None`. Requires one file per
/// member; anything looser isn't a convention worth telling someone to copy.
fn convention(members: &[&Symbol]) -> Option<Convention> {
    let files: Vec<&str> = members
        .iter()
        .filter_map(|s| s.spans.first().map(|sp| sp.file.as_str()))
        .collect();
    let distinct: HashSet<&str> = files.iter().copied().collect();
    if files.len() != members.len() || distinct.len() != files.len() {
        return None;
    }
    let parent = |p: &str| {
        p.rsplit_once('/')
            .map_or(String::new(), |(d, _)| d.to_string())
    };
    let single = |set: HashSet<String>| {
        (set.len() == 1)
            .then(|| set.into_iter().next().unwrap_or_default())
            .filter(|d| !d.is_empty())
    };

    let dirs: Vec<String> = files.iter().map(|f| parent(f)).collect();
    if let Some(dir) = single(dirs.iter().cloned().collect()) {
        return Some(Convention::FilePerMember(dir));
    }
    // Every member in its own directory, all side by side
    // (src/lang/go/mod.rs, src/lang/rust/mod.rs, ...).
    let distinct_dirs: HashSet<&String> = dirs.iter().collect();
    if distinct_dirs.len() == dirs.len() {
        return single(dirs.iter().map(|d| parent(d)).collect()).map(Convention::ModulePerMember);
    }
    None
}
