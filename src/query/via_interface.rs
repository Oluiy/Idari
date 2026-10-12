//! Callers of an implementation, through the interface it implements.
//!
//! Code calls services through their interface (`IPaymentService.Pay`,
//! injected by DI), so the call edge lands on the interface method and the
//! class's own method shows "callers (0)". A call to `I.Pay` runs whichever
//! implementation is registered; for `explain` of `PaymentService.Pay`,
//! those callers are shown too, `[likely]`, with the interface named.

use anyhow::Result;

use crate::graph::{Confidence, EdgeKind, GraphStore, Symbol, SymbolKind};
use crate::store::Store;

use super::untyped::UntypedCallers;

/// Callers of the interface method this method implements: they reach it at runtime.
pub fn interface_callers(store: &Store, method: &Symbol) -> Result<Option<UntypedCallers>> {
    let Some(owner) = method.container.as_ref() else {
        return Ok(None);
    };
    if method.kind != SymbolKind::Method {
        return Ok(None);
    }
    let bases: Vec<Symbol> = store
        .callees(owner)?
        .into_iter()
        .filter(|(e, _)| matches!(e.kind, EdgeKind::Implements | EdgeKind::Extends))
        .map(|(_, base)| base)
        .collect();

    let mut callers = Vec::new();
    let mut via = Vec::new();
    for base in &bases {
        let same_named = store
            .find_by_name(&method.name)?
            .into_iter()
            .filter(|m| m.container.as_deref() == Some(base.id.as_str()));
        for base_method in same_named {
            let found = store.callers(&base_method.id)?;
            if !found.is_empty() && !via.contains(&base.name) {
                via.push(base.name.clone());
            }
            for (mut edge, caller) in found {
                if edge.kind != EdgeKind::Calls {
                    continue;
                }
                edge.dst = method.id.clone();
                edge.confidence = edge.confidence.min(Confidence::Likely);
                callers.push((edge, caller));
            }
        }
    }
    if callers.is_empty() {
        return Ok(None);
    }
    let names: Vec<String> = via.iter().map(|b| format!("`{b}`")).collect();
    Ok(Some(UntypedCallers {
        callers,
        reason: format!(
            "called through interface {}: whichever implementation is registered runs",
            names.join(", ")
        ),
    }))
}
