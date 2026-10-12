//! **Adapter** (Structural): a type that makes something fit an interface
//! it doesn't speak, by forwarding each call to a wrapped object.
//!
//! Rule: a type implementing interface/base `I` (declared, or a Go method
//! set match) where at least `MIN_METHODS` (2) of its methods that
//! implement `I` exist, and all of them forward to one and the same field
//! (the `delegates:<field>` attribute, see `lang::shapes`: every call they
//! make on their own fields goes through that one field). That field holds
//! the *adaptee*.
//!
//! Confidence follows the membership: `Exact` for a declared
//! implementation, `Likely` for a Go method-set match.

use std::collections::HashSet;

use serde::Serialize;

use crate::graph::Confidence;

use super::context::{Ctx, SymbolRef};
use super::family::Memberships;

/// Fewest interface methods an adapter must forward.
const MIN_METHODS: usize = 2;

/// A type that implements an interface by forwarding to another type.
#[derive(Serialize, Clone)]
pub struct Adapter {
    pub at: SymbolRef,
    /// The interface it adapts to.
    pub target: SymbolRef,
    /// The field holding what it adapts (`client`).
    pub adaptee_field: String,
    pub confidence: Confidence,
}

/// Finds adapters among the interface implementations.
pub(super) fn detect(cx: &Ctx, memberships: &Memberships) -> Vec<Adapter> {
    let mut out = Vec::new();
    for (base_id, (members, confidence)) in memberships {
        let Some(base) = cx.get(base_id) else {
            continue;
        };
        // The methods `I` asks for; when it lists none (a TS interface of
        // properties, an external base), every member method counts.
        let required: HashSet<&str> = cx
            .methods(base_id)
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        for member_id in members {
            let Some(member) = cx.get(member_id) else {
                continue;
            };
            let implementing: Vec<_> = cx
                .methods(member_id)
                .iter()
                .filter(|m| required.is_empty() || required.contains(m.name.as_str()))
                .collect();
            if implementing.len() < MIN_METHODS {
                continue;
            }
            let fields: HashSet<&str> = implementing
                .iter()
                .map(|m| {
                    m.attrs
                        .iter()
                        .find_map(|a| a.name.strip_prefix("delegates:"))
                        .unwrap_or("")
                })
                .collect();
            // Every implementing method forwards, and all to one field.
            if let [field] = fields.into_iter().collect::<Vec<_>>()[..] {
                if !field.is_empty() {
                    out.push(Adapter {
                        at: SymbolRef::of(member),
                        target: SymbolRef::of(base),
                        adaptee_field: field.to_string(),
                        confidence: *confidence,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.at.qualified.cmp(&b.at.qualified));
    out
}
