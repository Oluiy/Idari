//! Import-producing handlers: `import ...` and `from ... import ...`,
//! including relative imports, aliasing, and wildcard (`*`) imports.

use tree_sitter::Node;

use crate::lang::{ImportedName, RawImport};

use super::walker::{current_chain, span_of, text, WalkState};

/// The names an import statement binds, with their `as` aliases.
fn extract_import_names(node: Node, src: &str) -> Vec<ImportedName> {
    let mut cursor = node.walk();
    let mut out = Vec::new();
    for child in node.children_by_field_name("name", &mut cursor) {
        match child.kind() {
            "dotted_name" => out.push(ImportedName {
                name: text(child, src).to_string(),
                alias: None,
                wildcard: false,
            }),
            "aliased_import" => {
                if let (Some(n), Some(a)) = (
                    child.child_by_field_name("name"),
                    child.child_by_field_name("alias"),
                ) {
                    out.push(ImportedName {
                        name: text(n, src).to_string(),
                        alias: Some(text(a, src).to_string()),
                        wildcard: false,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// Records `import a.b, c as d`: each name is its own binding.
pub(super) fn handle_import_statement(node: Node, state: &mut WalkState) {
    // `import a.b, c as d` — each name is its own binding.
    let names = extract_import_names(node, state.src);
    for n in names {
        let bound = n
            .alias
            .clone()
            .unwrap_or_else(|| n.name.split('.').next().unwrap_or(&n.name).to_string());
        state.imports.push(RawImport {
            module: n.name.clone(),
            relative_level: 0,
            from_import: false,
            names: vec![ImportedName {
                name: bound,
                alias: None,
                wildcard: false,
            }],
            type_only: state.type_only_depth > 0,
            span: span_of(node, state.file),
            container: current_chain(state),
        });
    }
}

/// Records `from x import y` (relative `from . import y` included).
pub(super) fn handle_import_from(node: Node, state: &mut WalkState) {
    let Some(module_name_node) = node.child_by_field_name("module_name") else {
        return;
    };
    let (relative_level, module) = if module_name_node.kind() == "relative_import" {
        let mut cursor = module_name_node.walk();
        let dots = module_name_node
            .children(&mut cursor)
            .find(|c| c.kind() == "import_prefix")
            .map(|c| text(c, state.src).len() as u8)
            .unwrap_or(0);
        let mut c2 = module_name_node.walk();
        let dotted = module_name_node
            .children(&mut c2)
            .find(|c| c.kind() == "dotted_name")
            .map(|c| text(c, state.src).to_string())
            .unwrap_or_default();
        (dots, dotted)
    } else {
        (0, text(module_name_node, state.src).to_string())
    };

    let mut names = extract_import_names(node, state.src);
    let mut cursor = node.walk();
    if node
        .children(&mut cursor)
        .any(|c| c.kind() == "wildcard_import")
    {
        names.push(ImportedName {
            name: "*".to_string(),
            alias: None,
            wildcard: true,
        });
    }

    state.imports.push(RawImport {
        module,
        relative_level,
        from_import: true,
        names,
        type_only: state.type_only_depth > 0,
        span: span_of(node, state.file),
        container: current_chain(state),
    });
}
