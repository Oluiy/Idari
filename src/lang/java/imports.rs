//! Import-producing handler: `import a.b.C;`, `import a.b.*;`, and
//! `import static a.b.C.member;`.
//!
//! Java's `import` statement is just a dotted name with no natural
//! package/class split point the way Python's `from x import y` or JS's
//! `import {y} from 'x'` have one — Idari has to guess the split itself.
//! The heuristic: the first dotted segment that starts uppercase is the
//! class; everything before it is the package. This matches Java naming
//! convention closely enough to be right for the overwhelming majority of
//! real code; it isn't a language guarantee, so document it as a
//! heuristic, not a rule.

use tree_sitter::Node;

use crate::lang::{ImportedName, RawImport};

use super::walker::{current_chain, span_of, text, WalkState};

/// Splits `a.b.C` into package `a.b` and class `C`. A `None` class means no
/// uppercase segment was found (unusual for a class import) — the caller
/// skips rather than guessing a package/class boundary with no signal.
fn split_package_class(dotted: &str) -> (String, Option<String>) {
    let parts: Vec<&str> = dotted.split('.').collect();
    match parts
        .iter()
        .position(|p| p.chars().next().map(|c| c.is_uppercase()).unwrap_or(false))
    {
        Some(i) => (parts[..i].join("."), Some(parts[i].to_string())),
        None => (dotted.to_string(), None),
    }
}

/// Records an `import` (single class, `.*` wildcard, or `static`).
pub(super) fn handle_import_declaration(node: Node, state: &mut WalkState) {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let is_static = children.iter().any(|c| text(*c, state.src) == "static");
    let is_wildcard = children.iter().any(|c| c.kind() == "asterisk");
    let Some(name_node) = children
        .iter()
        .find(|c| c.kind() == "identifier" || c.kind() == "scoped_identifier")
    else {
        return;
    };
    let dotted = text(*name_node, state.src).to_string();
    let span = span_of(node, state.file);
    let container = current_chain(state);

    if is_wildcard {
        // `import a.b.*;` — `dotted` is already just the package (the
        // `.*` is a separate grammar element, not part of `_name`).
        state.imports.push(RawImport {
            module: dotted,
            relative_level: 0,
            from_import: true,
            names: vec![ImportedName {
                name: "*".to_string(),
                alias: None,
                wildcard: true,
            }],
            type_only: false,
            span,
            container,
        });
        return;
    }

    if is_static {
        // `import static a.b.C.member;` — extracted but not resolved: the
        // sought name lives *inside* a class, one level deeper than the
        // module-level lookup the generic resolver does. Safe gap: no
        // edge is produced rather than a wrong one (see module doc).
        return;
    }

    let (package, class_name) = split_package_class(&dotted);
    let Some(class_name) = class_name else { return };
    state.imports.push(RawImport {
        module: package,
        relative_level: 0,
        from_import: true,
        names: vec![ImportedName {
            name: class_name,
            alias: None,
            wildcard: false,
        }],
        type_only: false,
        span,
        container,
    });
}
