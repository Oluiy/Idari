//! Callers reached through a receiver whose type Idari can't see:
//! `provider.ImageGeneration(...)`, `h.Store.TopExpensive()`,
//! `New(...).WithSettings(...)`. The index keeps those calls as
//! `(caller, method name, line)` without a target. `explain` shows them as
//! callers only when the name can mean just one thing, and says how it
//! decided:
//!
//! - the name belongs to one interface family (the interface and its
//!   implementations): the call reaches the family, so it's shown on the
//!   interface method and on every implementation, `[likely]`;
//! - or it's the only method in the project with that name, and not a name
//!   so common (`Close`, `Get`) that a library type could share it:
//!   `[likely]`.
//!
//! Anything else stays out: a name-only match is a guess, and a wrong
//! caller in `explain` misleads more than a missing one.

use std::collections::HashSet;

use anyhow::Result;

use crate::graph::{Confidence, Edge, EdgeKind, GraphStore, Span, Symbol, SymbolKind};
use crate::lang::conventions;
use crate::store::Store;

use crate::lang::conventions::is_common_method_name as is_common;

use super::patterns::Patterns;

/// Callers found through a receiver of unknown type, and why they count.
pub struct UntypedCallers {
    pub callers: Vec<(Edge, Symbol)>,
    /// Why these were accepted, for the reader: "via interface `Provider`"
    /// or "the only method named `TopExpensive`".
    pub reason: String,
}

/// Calls to this symbol's name through an untyped receiver, when the name can only mean this
/// symbol.
pub fn untyped_callers(
    store: &Store,
    symbol: &Symbol,
    patterns: &Patterns,
) -> Result<Option<UntypedCallers>> {
    let callable = match symbol.kind {
        SymbolKind::Method => true,
        SymbolKind::Function => symbol
            .spans
            .first()
            .and_then(|sp| conventions::lang_of(&sp.file))
            .is_none_or(conventions::free_function_callable_as_method),
        _ => false,
    };
    if !callable {
        return Ok(None);
    }
    let calls = store.dynamic_callers(&symbol.name)?;
    if calls.is_empty() {
        return Ok(None);
    }

    let same_named: Vec<Symbol> = store
        .find_by_name(&symbol.name)?
        .into_iter()
        .filter(|s| s.kind == SymbolKind::Method)
        .collect();
    let owners: HashSet<&str> = same_named
        .iter()
        .filter_map(|s| s.container.as_deref())
        .collect();

    let reason = if let Some(base) = family_covering(store, &owners, patterns)? {
        format!("via interface `{base}`: every method with this name belongs to its family")
    } else if same_named.len() <= 1 && !is_common(&symbol.name) {
        format!(
            "receiver untyped, but `{}` is the only method with this name",
            symbol.name
        )
    } else {
        return Ok(None);
    };

    let mut callers = Vec::new();
    for (src, file, line) in calls {
        if let Some(caller) = store.get(&src)? {
            callers.push((
                Edge {
                    src,
                    dst: symbol.id.clone(),
                    kind: EdgeKind::Calls,
                    confidence: Confidence::Likely,
                    via: Some(Span {
                        file,
                        start_line: line,
                        start_col: 0,
                        end_line: line,
                        end_col: 0,
                    }),
                },
                caller,
            ));
        }
    }
    Ok((!callers.is_empty()).then_some(UntypedCallers { callers, reason }))
}

/// The base of the one family whose interface + members own every one of
/// `owners`, if there is one.
fn family_covering(
    store: &Store,
    owners: &HashSet<&str>,
    patterns: &Patterns,
) -> Result<Option<String>> {
    if owners.is_empty() {
        return Ok(None);
    }
    // Findings name symbols by qualified name, so compare on that.
    let mut owner_names = HashSet::new();
    for id in owners {
        if let Some(s) = store.get(&id.to_string())? {
            owner_names.insert(s.qualified);
        }
    }
    Ok(patterns
        .families
        .iter()
        .find(|family| {
            let names: HashSet<&str> = std::iter::once(&family.base)
                .chain(&family.members)
                .map(|r| r.qualified.as_str())
                .collect();
            owner_names.iter().all(|o| names.contains(o.as_str()))
        })
        .map(|family| family.base.name.clone()))
}
