//! Idioms: conventions worth keeping that aren't Gang of Four patterns.
//! Shared interfaces, data tables and scoped resources (RAII).

use crate::query::patterns::{DataTable, PatternKind, Patterns, Resource};

use super::behavioural::family_block;
use super::{confidence_tag, location, preview};

/// The idioms section: shared interfaces, data tables and scoped resources.
pub(super) fn render(p: &Patterns) -> String {
    let mut out = String::new();
    // Many types sharing one interface nothing swaps between (`IEntity`):
    // a shape new types should follow, not the Strategy pattern.
    for f in p
        .families
        .iter()
        .filter(|f| f.kind == PatternKind::SharedInterface)
    {
        out.push_str(&family_block(f));
    }
    for t in &p.tables {
        out.push_str(&table_block(t));
    }
    if !p.resources.is_empty() {
        out.push_str(&resources_block(&p.resources));
    }
    out
}

/// One kind of data table: where the tables are and what reads them.
fn table_block(t: &DataTable) -> String {
    let tables: Vec<String> = t
        .tables
        .iter()
        .map(|(table, n)| format!("{} ({n})", table.name))
        .collect();
    let plural = if t.tables.len() == 1 { "" } else { "s" };
    let mut out = format!(
        "  table-driven: {} `{}` rows in {} table{plural} {}\n    {}\n",
        t.entries,
        t.of.name,
        t.tables.len(),
        location(&t.of.file, t.of.line),
        preview(&tables.iter().map(String::as_str).collect::<Vec<_>>())
    );
    if !t.hooks.is_empty() {
        let hooks: Vec<&str> = t.hooks.iter().map(|h| h.name.as_str()).collect();
        out.push_str(&format!(
            "    rows use (passed or called): {}\n",
            preview(&hooks)
        ));
    }
    out.push_str(&format!("    to add one: {}\n\n", table_recipe(t)));
    out
}

/// How to add a row to this table.
pub(super) fn table_recipe(t: &DataTable) -> String {
    let (first, _) = &t.tables[0];
    let which = if t.tables.len() == 1 {
        format!("to `{}` ({}:{})", first.name, first.file, first.line)
    } else {
        "to whichever of these tables it belongs in".to_string()
    };
    let hook = if t.hooks.is_empty() {
        ""
    } else {
        ", plus any function it uses"
    };
    format!("append a `{}` row {which}{hook}", t.of.name)
}

/// The types that clean up after themselves.
fn resources_block(resources: &[Resource]) -> String {
    let (noun, verb, pronoun, goes) = if resources.len() == 1 {
        ("type", "cleans", "it", "goes")
    } else {
        ("types", "clean", "they", "go")
    };
    let mut out = format!(
        "  scoped resources (RAII): {} {noun} {verb} up automatically when {pronoun} {goes} out of scope\n",
        resources.len()
    );
    for r in resources {
        out.push_str(&format!(
            "    `{}` via {} {}{}\n",
            r.at.name,
            r.hook,
            location(&r.at.file, r.at.line),
            confidence_tag(r.confidence)
        ));
    }
    out.push_str("    keep one alive for exactly as long as the thing it guards should exist\n\n");
    out
}
