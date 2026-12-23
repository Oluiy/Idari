//! Small helpers for syntax-tree nodes, shared by the language-wide passes
//! (collections, tables, values, HTTP): where a node is, and which
//! definition it sits inside.

use tree_sitter::Node;

use crate::graph::{Span, SymbolKind};

use super::Definition;

/// Where `node` is in `file`. Lines count from 1, columns from 0.
pub(super) fn span_of(node: Node, file: &str) -> Span {
    Span {
        file: file.to_string(),
        start_line: node.start_position().row as u32 + 1,
        start_col: node.start_position().column as u32,
        end_line: node.end_position().row as u32 + 1,
        end_col: node.end_position().column as u32,
    }
}

/// The position in `defs` of the smallest definition (not a module) that
/// contains `node`, or `None` at file top level.
pub(super) fn enclosing_index(node: Node, defs: &[Definition]) -> Option<usize> {
    let pos = (
        node.start_position().row as u32 + 1,
        node.start_position().column as u32,
    );
    defs.iter()
        .enumerate()
        .filter(|(_, d)| d.kind != SymbolKind::Module)
        .filter(|(_, d)| {
            let s = &d.span;
            (s.start_line, s.start_col) <= pos && pos <= (s.end_line, s.end_col)
        })
        .min_by_key(|(_, d)| (d.span.end_line - d.span.start_line, d.span.end_col))
        .map(|(i, _)| i)
}

/// The same definition as `enclosing_index`, as its `container.name` key
/// (the key `index::extract` uses to find it again).
pub(super) fn enclosing_chain(node: Node, defs: &[Definition]) -> Option<String> {
    let d = &defs[enclosing_index(node, defs)?];
    Some(if d.container.is_empty() {
        d.name.clone()
    } else {
        format!("{}.{}", d.container, d.name)
    })
}
