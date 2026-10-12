//! Side effects traced through helper functions. `saveProgress` calling
//! `writeFile`, which calls `fs.writeFileSync`, writes files, even though
//! only `writeFile` makes the call syntactically. Nearly every codebase
//! routes disk, network and database access through helpers like that, so
//! reporting direct calls alone misses most real side effects.
//!
//! Only `Exact` call edges are followed: an effect is claimed only through
//! calls Idari is certain about, never through a `[likely]` or `[guess]`
//! match. Each effect records where it comes from (the nearest function
//! that performs it directly), so the claim can be checked.

use std::collections::{HashSet, VecDeque};

use anyhow::Result;
use serde::Serialize;

use crate::graph::{Confidence, EdgeKind, GraphStore, Symbol, SymbolKind};

/// How many calls deep an effect is followed. Deep enough for real helper
/// chains (handler -> service -> repository -> driver), bounded so a large
/// call graph stays fast.
const MAX_DEPTH: usize = 6;

/// One side effect a function has, and the helper that performs it when it isn't the function
/// itself.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct EffectSource {
    pub effect: &'static str,
    /// The function that performs it directly, when it isn't this one.
    pub via: Option<String>,
}

/// `sym`'s own effects first, then each further effect found through its
/// exact callees, attributed to the nearest function performing it.
pub fn traced_effects(store: &dyn GraphStore, sym: &Symbol) -> Result<Vec<EffectSource>> {
    traced(store, sym, Confidence::Exact)
}

/// Like `traced_effects`, but also through `[likely]` calls, and from an
/// interface method on to its implementations (`_repo.Save()` reaches
/// `Repo.Save`). For overviews (`tour`) that label the result as likely;
/// never for `explain`'s or `changes`' effect claims.
pub fn likely_effects(store: &dyn GraphStore, sym: &Symbol) -> Result<Vec<EffectSource>> {
    traced(store, sym, Confidence::Likely)
}

/// A symbol's own effects plus those reached through calls at least `min` sure.
fn traced(store: &dyn GraphStore, sym: &Symbol, min: Confidence) -> Result<Vec<EffectSource>> {
    let mut out: Vec<EffectSource> = sym
        .effects
        .labels()
        .into_iter()
        .map(|effect| EffectSource { effect, via: None })
        .collect();

    let mut seen = HashSet::from([sym.id.clone()]);
    let mut queue = VecDeque::from([(sym.id.clone(), 0usize)]);
    while let Some((id, depth)) = queue.pop_front() {
        if depth >= MAX_DEPTH {
            continue;
        }
        for (edge, callee) in store.callees(&id)? {
            let followed = edge.kind == EdgeKind::Calls && edge.confidence >= min;
            if !followed {
                continue;
            }
            let mut targets = vec![callee];
            if min < Confidence::Exact {
                let implementations = implementations_of(store, &targets[0])?;
                targets.extend(implementations);
            }
            for callee in targets {
                if !seen.insert(callee.id.clone()) {
                    continue;
                }
                for effect in callee.effects.labels() {
                    if !out.iter().any(|e| e.effect == effect) {
                        out.push(EffectSource {
                            effect,
                            via: Some(callee.qualified.clone()),
                        });
                    }
                }
                queue.push_back((callee.id.clone(), depth + 1));
            }
        }
    }
    Ok(out)
}

/// For a method declared on an interface: the same-named methods of the
/// types implementing it. Empty for anything else.
pub fn implementations_of(store: &dyn GraphStore, method: &Symbol) -> Result<Vec<Symbol>> {
    let Some(owner) = method.container.as_ref() else {
        return Ok(Vec::new());
    };
    if !store
        .get(owner)?
        .is_some_and(|o| o.kind == SymbolKind::Interface)
    {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for (edge, implementer) in store.callers(owner)? {
        if !matches!(edge.kind, EdgeKind::Implements | EdgeKind::Extends)
            || implementer.kind == SymbolKind::Interface
        {
            continue;
        }
        out.extend(
            store
                .find_by_name(&method.name)?
                .into_iter()
                .filter(|m| m.container.as_deref() == Some(implementer.id.as_str())),
        );
    }
    Ok(out)
}
