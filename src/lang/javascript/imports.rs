//! ESM `import` statements, plus the `RawImport` constructor shared with
//! `exports.rs` and `variables.rs`.

use tree_sitter::Node;

use crate::graph::Span;
use crate::lang::{ImportedName, RawImport};

use super::walker::{current_chain, span_of, text, WalkState};

/// Strips the quotes from a JS string literal node's text.
pub(super) fn unquote(node: Node, src: &str) -> String {
    text(node, src)
        .trim_matches(|c| c == '"' || c == '\'' || c == '`')
        .to_string()
}

/// One imported name, with its local alias if renamed.
pub(super) fn name(name: impl Into<String>, alias: Option<String>) -> ImportedName {
    ImportedName {
        name: name.into(),
        alias,
        wildcard: false,
    }
}

/// The `*` of `import * as x` / `export *`.
pub(super) fn wildcard() -> ImportedName {
    ImportedName {
        name: "*".to_string(),
        alias: None,
        wildcard: true,
    }
}

/// Every JS import form (ESM, re-export, `require`, dynamic `import()`)
/// becomes one of these; `relative_level` is always 0 because JS relative
/// paths are resolved from the path text itself (`./`, `../`), not a count.
pub(super) fn raw_import(
    module: String,
    from_import: bool,
    names: Vec<ImportedName>,
    span: Span,
    container: String,
) -> RawImport {
    RawImport {
        module,
        relative_level: 0,
        from_import,
        names,
        type_only: false,
        span,
        container,
    }
}

/// Records an `import` statement (type-only imports are marked as such).
pub(super) fn handle_import(node: Node, state: &mut WalkState) {
    let type_only = text(node, state.src)
        .trim_start()
        .starts_with("import type");
    let Some(source) = node.child_by_field_name("source") else {
        return;
    };
    let module = unquote(source, state.src);
    let container = current_chain(state);
    let span = span_of(node, state.file);

    // `import_clause` isn't a named field — found by kind.
    let Some(clause) = node
        .named_children(&mut node.walk())
        .find(|c| c.kind() == "import_clause")
    else {
        // side-effect-only `import 'x'`
        let mut raw = raw_import(module, false, vec![], span, container);
        raw.type_only = type_only;
        state.imports.push(raw);
        return;
    };

    // One clause can mix a default binding with a namespace or named part
    // (`import Foo, { a } from 'x'`), and the two need different
    // `from_import` semantics — so it can produce two `RawImport`s.
    let mut parts = Vec::new();
    let mut cursor = clause.walk();
    for child in clause.children(&mut cursor) {
        match child.kind() {
            "identifier" => parts.push((
                true,
                vec![name("default", Some(text(child, state.src).to_string()))],
            )),
            "namespace_import" => {
                if let Some(id) = child.named_child(0) {
                    parts.push((false, vec![name(text(id, state.src), None)]));
                }
            }
            "named_imports" => {
                let mut c2 = child.walk();
                let names = child
                    .named_children(&mut c2)
                    .filter(|c| c.kind() == "import_specifier")
                    .filter_map(|spec| {
                        let n = spec.child_by_field_name("name")?;
                        let alias = spec
                            .child_by_field_name("alias")
                            .map(|a| text(a, state.src).to_string());
                        Some(name(text(n, state.src), alias))
                    })
                    .collect();
                parts.push((true, names));
            }
            _ => {}
        }
    }
    for (from_import, names) in parts {
        let mut raw = raw_import(
            module.clone(),
            from_import,
            names,
            span.clone(),
            container.clone(),
        );
        raw.type_only = type_only;
        state.imports.push(raw);
    }
}
