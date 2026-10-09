//! ESM `export` statements. Re-exports (`export { x } from './y'`,
//! `export * from './y'`) become `RawImport`s so the generic re-export
//! chase in `src/index` follows them; local re-exports and named default
//! exports use the `SELF` sentinel (see the parent module's doc comment).

use tree_sitter::Node;

use crate::graph::{EffectSet, Span, SymbolKind, Visibility};
use crate::lang::Definition;

use super::definitions::{handle_class, handle_function};
use super::imports::{name, raw_import, unquote, wildcard};
use super::walker::{current_chain, span_of, text, walk_node, WalkState};
use super::SELF;

/// Records an `export`: re-exports as imports, exported declarations as definitions.
pub(super) fn handle_export(node: Node, state: &mut WalkState) {
    let child_of_kind = |kind: &str| node.children(&mut node.walk()).find(|c| c.kind() == kind);
    let source = child_of_kind("string").map(|s| unquote(s, state.src));
    let has_star = child_of_kind("*").is_some();
    let clause = child_of_kind("export_clause");
    let namespace_export = child_of_kind("namespace_export");

    if source.is_some() || clause.is_some() || has_star || namespace_export.is_some() {
        let module = source.unwrap_or_else(|| SELF.to_string());
        handle_reexport(node, state, module, clause, namespace_export, has_star);
    } else {
        handle_declaration_export(node, state);
    }
}

/// `export … from 'x'`, `export { a, b as c }`, `export * as ns from 'x'`.
fn handle_reexport(
    node: Node,
    state: &mut WalkState,
    module: String,
    clause: Option<Node>,
    namespace_export: Option<Node>,
    has_star: bool,
) {
    let container = current_chain(state);
    let span = span_of(node, state.file);

    if let Some(ns) = namespace_export {
        // `export * as ns from './x'`: binds `ns` locally to the whole
        // namespace (re-export-ability of `ns` itself is a documented gap).
        if let Some(id) = ns.named_child(0) {
            let names = vec![name(text(id, state.src), None)];
            state
                .imports
                .push(raw_import(module, false, names, span, container));
        }
        return;
    }

    if let Some(clause) = clause {
        let mut names = Vec::new();
        let mut cursor = clause.walk();
        for spec in clause
            .named_children(&mut cursor)
            .filter(|c| c.kind() == "export_specifier")
        {
            let Some(n) = spec.child_by_field_name("name") else {
                continue;
            };
            let original = text(n, state.src).to_string();
            let alias = spec
                .child_by_field_name("alias")
                .map(|a| text(a, state.src).to_string());
            if module == SELF {
                // Local re-export: the exposed name points at an existing
                // local binding — one `RawImport` per name, like a named
                // default export.
                let exposed = alias.unwrap_or_else(|| original.clone());
                let names = vec![name(original, Some(exposed))];
                state.imports.push(raw_import(
                    module.clone(),
                    true,
                    names,
                    span.clone(),
                    container.clone(),
                ));
            } else {
                names.push(name(original, alias));
            }
        }
        if module != SELF && !names.is_empty() {
            state
                .imports
                .push(raw_import(module, true, names, span, container));
        }
        return;
    }

    if has_star {
        state
            .imports
            .push(raw_import(module, true, vec![wildcard()], span, container));
    }
}

/// `export <declaration>` / `export default <declaration-or-expression>`.
fn handle_declaration_export(node: Node, state: &mut WalkState) {
    let is_default = node
        .children(&mut node.walk())
        .any(|c| c.kind() == "default");
    let Some(decl) = node
        .child_by_field_name("declaration")
        .or_else(|| node.child_by_field_name("value"))
    else {
        return;
    };

    if !is_default {
        walk_node(decl, state);
        return;
    }

    let span = span_of(node, state.file);
    let named = decl.child_by_field_name("name").is_some();
    match decl.kind() {
        "function_declaration" | "generator_function_declaration" if named => {
            let idx = handle_function(decl, Vec::new(), state);
            let real_name = state.defs[idx].name.clone();
            self_alias(state, &real_name, span);
        }
        "class_declaration" if named => {
            let idx = handle_class(decl, Vec::new(), state);
            let real_name = state.defs[idx].name.clone();
            self_alias(state, &real_name, span);
        }
        kind => {
            // Anonymous default export: the symbol is literally `default`.
            let symbol_kind = match kind {
                "class_declaration" | "class_expression" => SymbolKind::Class,
                "function_declaration"
                | "generator_function_declaration"
                | "arrow_function"
                | "function_expression" => SymbolKind::Function,
                _ => SymbolKind::Const, // `export default <expression>`
            };
            state.defs.push(Definition {
                name: "default".to_string(),
                kind: symbol_kind,
                container: current_chain(state),
                arity: None,
                param_hash: None,
                span,
                signature: None,
                doc: None,
                attrs: Vec::new(),
                visibility: Visibility::Public,
                effects: EffectSet::default(),
            });
            walk_node(decl, state);
        }
    }
}

/// A named default export (`export default function foo(){}`) exposes
/// `foo` under the name `default` — recorded as a same-file re-export.
fn self_alias(state: &mut WalkState, real_name: &str, span: Span) {
    let names = vec![name(real_name, Some("default".to_string()))];
    // Always module scope: `export` can't appear inside a function.
    state.imports.push(raw_import(
        SELF.to_string(),
        true,
        names,
        span,
        String::new(),
    ));
}
