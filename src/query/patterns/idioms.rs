//! Idioms: conventions worth following that aren't Gang of Four patterns.
//!
//! - **Table-driven data**: constants initialised with `MIN_TABLE_ENTRIES`
//!   (3)+ structured rows of one type (`RULES: RuleDefinition[] =
//!   [{...}, ...]`). The row count comes from the `entries:N` attribute
//!   (`lang::collections::annotate_table_sizes`); the row type from the
//!   constant's `Collects` edge. Grouped by row type, since one kind of row
//!   is often split across tables by category.
//! - **Scoped resources** (RAII): a cleanup hook the language itself calls.
//!   These are protocol names the runtime depends on, not naming style:
//!   Rust `impl Drop` (Exact), Python `__enter__` + `__exit__` (Exact),
//!   C# `Dispose()` (`Likely`: `IDisposable` is external, unconfirmable).

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::graph::{Confidence, EdgeKind, Symbol, SymbolKind};
use crate::lang::conventions;

use super::context::{Ctx, SymbolRef};

/// Fewest rows for a table to be reported.
const MIN_TABLE_ENTRIES: usize = 3;

/// A table of rows the code loops over instead of repeating code.
#[derive(Serialize, Clone)]
pub struct DataTable {
    /// The row type (`RuleDefinition`).
    pub of: SymbolRef,
    /// Each table holding such rows, with its row count.
    pub tables: Vec<(SymbolRef, usize)>,
    pub entries: usize,
    /// Functions the rows use, passed directly (`appliesTo: servesHttp`) or
    /// called from inline functions in them.
    pub hooks: Vec<SymbolRef>,
}

/// A type that cleans up after itself when it goes out of scope.
#[derive(Serialize, Clone)]
pub struct Resource {
    pub at: SymbolRef,
    /// `impl Drop`, `__enter__/__exit__`, or `Dispose()`.
    pub hook: &'static str,
    pub confidence: Confidence,
}

/// Finds constant tables of rows of one type.
pub(super) fn data_tables(cx: &Ctx) -> Vec<DataTable> {
    let rows_in = |s: &Symbol| {
        s.attrs
            .iter()
            .find_map(|a| a.name.strip_prefix("entries:")?.parse::<usize>().ok())
    };
    // row type id -> (table id -> rows)
    let mut by_type: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    for e in cx.edges.iter().filter(|e| e.kind == EdgeKind::Collects) {
        let (Some(table), Some(row)) = (cx.get(&e.src), cx.get(&e.dst)) else {
            continue;
        };
        let is_row_type = matches!(
            row.kind,
            SymbolKind::Interface | SymbolKind::Class | SymbolKind::TypeAlias
        );
        if let Some(n) = rows_in(table).filter(|_| is_row_type && cx.keep(table)) {
            by_type
                .entry(row.id.as_str())
                .or_default()
                .insert(table.id.as_str(), n);
        }
    }

    let mut out: Vec<DataTable> = by_type
        .into_iter()
        .filter_map(|(row, tables)| {
            let entries: usize = tables.values().sum();
            if entries < MIN_TABLE_ENTRIES {
                return None;
            }
            let table_ids: HashSet<&str> = tables.keys().copied().collect();
            let mut hooks: Vec<SymbolRef> = cx
                .edges
                .iter()
                .filter(|e| matches!(e.kind, EdgeKind::References | EdgeKind::Calls))
                .filter(|e| table_ids.contains(e.src.as_str()))
                .filter_map(|e| cx.get(&e.dst))
                .filter(|s| matches!(s.kind, SymbolKind::Function | SymbolKind::Method))
                .map(SymbolRef::of)
                .collect();
            hooks.sort_by(|a, b| a.qualified.cmp(&b.qualified));
            hooks.dedup_by(|a, b| a.qualified == b.qualified);
            let mut tables: Vec<(SymbolRef, usize)> = tables
                .into_iter()
                .filter_map(|(id, n)| Some((SymbolRef::of(cx.get(id)?), n)))
                .collect();
            tables.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
            Some(DataTable {
                of: SymbolRef::of(cx.get(row)?),
                tables,
                entries,
                hooks,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.entries
            .cmp(&a.entries)
            .then_with(|| a.of.name.cmp(&b.of.name))
    });
    out
}

/// Finds types with a cleanup hook (`Drop`, `__exit__`, `Dispose`).
pub(super) fn resources(cx: &Ctx) -> Vec<Resource> {
    let mut out: Vec<Resource> = cx
        .methods_of
        .iter()
        .filter_map(|(owner, methods)| {
            let ty = cx.get(owner)?;
            if !cx.keep(ty) || ty.kind != SymbolKind::Class {
                return None;
            }
            let lang = conventions::lang_of(ty.spans.first().map_or("", |sp| sp.file.as_str()))?;
            let drop_impl = methods
                .iter()
                .any(|m| m.name == "drop" && m.attrs.iter().any(|a| a.name == "impl Drop"));
            let (hook, confidence) = conventions::cleanup_hook(
                lang,
                |name| methods.iter().any(|m| m.name == name),
                drop_impl,
            )?;
            Some(Resource {
                at: SymbolRef::of(ty),
                hook,
                confidence,
            })
        })
        .collect();
    out.sort_by(|a, b| a.at.qualified.cmp(&b.at.qualified));
    out
}
