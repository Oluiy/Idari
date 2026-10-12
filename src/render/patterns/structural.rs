//! Structural: how types are composed. Adapter, Facade.

use crate::query::patterns::{Adapter, Facade, Patterns};

use super::{confidence_tag, location, preview};

/// The structural section: adapters and facades.
pub(super) fn render(p: &Patterns) -> String {
    let mut out = String::new();
    for a in &p.adapters {
        out.push_str(&adapter_block(a));
    }
    for f in &p.facades {
        out.push_str(&facade_block(f));
    }
    out
}

/// How to add another adapter like this one.
pub(super) fn adapter_recipe(a: &Adapter) -> String {
    format!(
        "implement `{}` and forward each method to the wrapped object, like `{}` does",
        a.target.name, a.at.name
    )
}

/// One adapter: what it wraps and the interface it adapts to.
fn adapter_block(a: &Adapter) -> String {
    format!(
        "  adapter: `{}` adapts its `{}` field to `{}` {}{}\n    to adapt another: {}\n\n",
        a.at.name,
        a.adaptee_field,
        a.target.name,
        location(&a.at.file, a.at.line),
        confidence_tag(a.confidence),
        adapter_recipe(a)
    )
}

/// How to use this facade.
pub(super) fn facade_recipe(f: &Facade) -> String {
    format!(
        "call `{}`, not {} directly; add new operations to it",
        f.at.name,
        f.subsystems.join(", ")
    )
}

/// One facade: the modules it fronts and who calls it.
fn facade_block(f: &Facade) -> String {
    let subsystems: Vec<&str> = f.subsystems.iter().map(String::as_str).collect();
    let clients: Vec<&str> = f.clients.iter().map(|c| c.name.as_str()).collect();
    format!(
        "  facade: `{}` fronts {} for {} caller(s) {}{}\n    callers: {}\n    to use it: {}\n\n",
        f.at.name,
        preview(&subsystems),
        f.clients.len(),
        location(&f.at.file, f.at.line),
        confidence_tag(f.confidence),
        preview(&clients),
        facade_recipe(f)
    )
}
