//! Import-producing handler for `use` declarations, including the nested
//! brace form (`use a::{b, c::{d, e}}`), aliases (`as`), and globs (`*`).
//!
//! A `use` tree is recursive, so this flattens it into one `RawImport` per
//! bound name — which is exactly the shape `src/index.rs` already expects
//! from Python's `from x import a, b` and JS's `import { a, b }`.

use tree_sitter::Node;

use crate::graph::Span;
use crate::lang::{ImportedName, RawImport};

use super::walker::{current_chain, span_of, text, WalkState};

/// Records a `use` (nested `{a, b}` groups, globs and `as` renames included).
pub(super) fn handle_use_declaration(node: Node, state: &mut WalkState) {
    let span = span_of(node, state.file);
    let container = current_chain(state);
    let mut out = Vec::new();

    // The argument is the single child after the `use` keyword.
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if matches!(child.kind(), "use" | ";") {
            continue;
        }
        flatten(child, &[], state.src, &mut out);
    }

    for (path, bound, wildcard) in out {
        // `use a::b::C;` -> module `a::b`, member `C`. Splitting the last
        // segment off here (rather than in the resolver) keeps the
        // resolver's job to just "which crate/module is this path?", the
        // same division Java's imports.rs uses.
        if wildcard {
            state.imports.push(RawImport {
                module: path.join("::"),
                relative_level: 0,
                from_import: true,
                names: vec![ImportedName {
                    name: "*".to_string(),
                    alias: None,
                    wildcard: true,
                }],
                type_only: false,
                span: span.clone(),
                container: container.clone(),
            });
            continue;
        }
        let Some((member, module_parts)) = path.split_last() else {
            continue;
        };
        if module_parts.is_empty() {
            // `use foo;` — a bare crate/module import with nothing to
            // select inside it; nothing to bind a reference against.
            continue;
        }
        state.imports.push(RawImport {
            module: module_parts.join("::"),
            relative_level: 0,
            from_import: true,
            names: vec![ImportedName {
                name: member.clone(),
                alias: if &bound == member { None } else { Some(bound) },
                wildcard: false,
            }],
            type_only: false,
            span: span.clone(),
            container: container.clone(),
        });
    }
}

/// `mod name;` as a module binding, resolved through the same `self::`
/// rule as `use self::name;`, so the resolver needs no special case.
pub(super) fn bind_child_module(name: &str, span: Span, state: &mut WalkState) {
    state.imports.push(RawImport {
        module: format!("self::{name}"),
        relative_level: 0,
        from_import: false,
        names: vec![ImportedName {
            name: name.to_string(),
            alias: None,
            wildcard: false,
        }],
        type_only: false,
        span,
        container: String::new(),
    });
}

/// Walks a use-tree node, accumulating the path prefix, and emits
/// `(full path, locally bound name, is_wildcard)` per leaf.
fn flatten(node: Node, prefix: &[String], src: &str, out: &mut Vec<(Vec<String>, String, bool)>) {
    match node.kind() {
        // `use crate::render::{self, Level}`: `self` in a list is the
        // module itself, bound as `render`, not a member called `self`.
        "self" if !prefix.is_empty() => {
            let module = prefix.last().cloned().unwrap_or_default();
            out.push((prefix.to_vec(), module, false));
        }
        "identifier" | "crate" | "self" | "super" | "metavariable" => {
            let name = text(node, src).to_string();
            let mut path = prefix.to_vec();
            path.push(name.clone());
            out.push((path, name, false));
        }
        "scoped_identifier" => {
            let mut path = prefix.to_vec();
            if let Some(p) = node.child_by_field_name("path") {
                collect_path(p, src, &mut path);
            }
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = text(name_node, src).to_string();
                path.push(name.clone());
                out.push((path, name, false));
            }
        }
        "scoped_use_list" => {
            let mut path = prefix.to_vec();
            if let Some(p) = node.child_by_field_name("path") {
                collect_path(p, src, &mut path);
            }
            if let Some(list) = node.child_by_field_name("list") {
                flatten(list, &path, src, out);
            }
        }
        "use_list" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                flatten(child, prefix, src, out);
            }
        }
        "use_as_clause" => {
            let (Some(path_node), Some(alias_node)) = (
                node.child_by_field_name("path"),
                node.child_by_field_name("alias"),
            ) else {
                return;
            };
            let mut path = prefix.to_vec();
            collect_path(path_node, src, &mut path);
            out.push((path, text(alias_node, src).to_string(), false));
        }
        "use_wildcard" => {
            let mut path = prefix.to_vec();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                collect_path(child, src, &mut path);
            }
            out.push((path, String::new(), true));
        }
        _ => {}
    }
}

/// Flattens a `a::b::c` path node into its segments.
fn collect_path(node: Node, src: &str, out: &mut Vec<String>) {
    match node.kind() {
        "scoped_identifier" => {
            if let Some(p) = node.child_by_field_name("path") {
                collect_path(p, src, out);
            }
            if let Some(n) = node.child_by_field_name("name") {
                out.push(text(n, src).to_string());
            }
        }
        _ => out.push(text(node, src).to_string()),
    }
}
