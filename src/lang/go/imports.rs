//! Import-producing handler. Go imports are a quoted path
//! (`import "net/http"`, `import m "example.com/x/mod"`), with the bound
//! local name defaulting to the path's last segment — which is a
//! *convention* the compiler doesn't enforce (a package can declare a
//! different name than its directory), so this is a documented
//! approximation, not a guarantee. An aliased import is exact.

use tree_sitter::Node;

use crate::lang::{ImportedName, RawImport};

use super::walker::{current_chain, span_of, text, WalkState};

/// Records each package in an `import` statement or `import ( … )` block.
pub(super) fn handle_import_declaration(node: Node, state: &mut WalkState) {
    let span = span_of(node, state.file);
    let container = current_chain(state);

    // A single `import "x"` and a parenthesized `import ( … )` block both
    // reduce to a set of import_specs — found by kind at any depth so both
    // shapes take one path through here.
    let mut specs = Vec::new();
    collect_specs(node, &mut specs);

    for spec in specs {
        let Some(path_node) = spec.child_by_field_name("path") else {
            continue;
        };
        let path = text(path_node, state.src).trim_matches('"').to_string();
        if path.is_empty() {
            continue;
        }

        let alias = spec
            .child_by_field_name("name")
            .map(|n| text(n, state.src).to_string());
        let bound = match alias.as_deref() {
            // `import . "x"` dumps the package's names into this file's
            // scope — a wildcard, exactly like Python's `from x import *`,
            // so it reuses the same machinery rather than a special case.
            Some(".") => {
                state.imports.push(RawImport {
                    module: path,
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
            // `import _ "x"` is a side-effect-only import: it binds
            // nothing, so there is nothing to resolve references against.
            Some("_") => continue,
            Some(a) => a.to_string(),
            None => path.rsplit('/').next().unwrap_or(&path).to_string(),
        };

        state.imports.push(RawImport {
            module: path,
            relative_level: 0,
            from_import: false, // binds the package itself, then `pkg.Name` selects within it
            names: vec![ImportedName {
                name: bound,
                alias: None,
                wildcard: false,
            }],
            type_only: false,
            span: span.clone(),
            container: container.clone(),
        });
    }
}

/// Gathers every `import_spec` under a node, however they're grouped.
fn collect_specs<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "import_spec" {
            out.push(child);
        } else {
            collect_specs(child, out);
        }
    }
}
