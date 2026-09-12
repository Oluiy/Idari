//! Import/export-producing handlers: ESM `import`/`export` (including
//! re-exports and default exports), plus CommonJS `require()` and dynamic
//! `import()` detected as a variable declarator's initializer. See the
//! module doc comment on `super` for how re-exports and default exports
//! are modeled via the `SELF` sentinel.

use tree_sitter::Node;

use crate::graph::{EffectSet, SymbolKind, Visibility};
use crate::lang::{Definition, ImportedName, RawImport};

use super::definitions::{handle_class, handle_function};
use super::walker::{
    current_chain, current_def_idx, span_of, text, visibility_of, walk_node, Frame, WalkState,
};
use super::SELF;

/// `require('x')` or (optionally `await`-wrapped) `import('literal')` as a
/// declarator's initializer — both are whole-module bindings in practice.
fn module_call_target(node: Node, src: &str) -> Option<String> {
    let node = if node.kind() == "await_expression" {
        node.named_child(0)?
    } else {
        node
    };
    if node.kind() != "call_expression" {
        return None;
    }
    let func = node.child_by_field_name("function")?;
    let is_require = func.kind() == "identifier" && text(func, src) == "require";
    let is_dynamic_import = func.kind() == "import";
    if !is_require && !is_dynamic_import {
        return None;
    }
    let args = node.child_by_field_name("arguments")?;
    let mut cursor = args.walk();
    let arg = args.named_children(&mut cursor).next()?;
    if arg.kind() != "string" {
        return None; // computed path: not statically resolvable, leave as an ordinary call
    }
    Some(
        text(arg, src)
            .trim_matches(|c| c == '"' || c == '\'' || c == '`')
            .to_string(),
    )
}

pub(super) fn handle_variable_decl(node: Node, state: &mut WalkState) {
    let mut cursor = node.walk();
    for decl in node
        .children(&mut cursor)
        .filter(|c| c.kind() == "variable_declarator")
    {
        let Some(name_node) = decl.child_by_field_name("name") else {
            continue;
        };
        let init = decl.child_by_field_name("value");

        if let Some(init) = init {
            if let Some(module) = module_call_target(init, state.src) {
                let relative_level = 0;
                match name_node.kind() {
                    "identifier" => {
                        state.imports.push(RawImport {
                            module,
                            relative_level,
                            from_import: false,
                            names: vec![ImportedName {
                                name: text(name_node, state.src).to_string(),
                                alias: None,
                                wildcard: false,
                            }],
                            type_only: false,
                            span: span_of(node, state.file),
                            container: current_chain(state),
                        });
                    }
                    "object_pattern" => {
                        let names = destructure_names(name_node, state.src);
                        state.imports.push(RawImport {
                            module,
                            relative_level,
                            from_import: true,
                            names,
                            type_only: false,
                            span: span_of(node, state.file),
                            container: current_chain(state),
                        });
                    }
                    _ => {}
                }
                continue; // this declarator was an import, not a definition
            }
        }

        if name_node.kind() != "identifier" {
            if let Some(init) = init {
                walk_node(init, state);
            }
            continue; // destructuring target with no require/import(): documented gap
        }
        let name = text(name_node, state.src).to_string();
        let is_fn = init
            .map(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
            .unwrap_or(false);

        if is_fn {
            let container = current_chain(state);
            state.defs.push(Definition {
                name: name.clone(),
                kind: SymbolKind::Function,
                container: container.clone(),
                arity: None,
                param_hash: None,
                span: span_of(decl, state.file),
                signature: init
                    .and_then(|v| v.child_by_field_name("parameters"))
                    .map(|p| format!("{name}{}", text(p, state.src))),
                doc: None,
                attrs: Vec::new(),
                visibility: visibility_of(&name),
                effects: EffectSet::default(),
            });
            let idx = state.defs.len() - 1;
            let new_chain = if container.is_empty() {
                name
            } else {
                format!("{container}.{name}")
            };
            state.stack.push(Frame {
                chain: new_chain,
                def_idx: Some(idx),
            });
            if let Some(body) = init.and_then(|v| v.child_by_field_name("body")) {
                walk_node(body, state);
            }
            state.stack.pop();
        } else if current_def_idx(state).is_none() {
            // Top-level, non-function value: a Const (matches Python's
            // "skip inside function bodies" simplification).
            state.defs.push(Definition {
                name: name.clone(),
                kind: SymbolKind::Const,
                container: current_chain(state),
                arity: None,
                param_hash: None,
                span: span_of(decl, state.file),
                signature: None,
                doc: None,
                attrs: Vec::new(),
                visibility: visibility_of(&name),
                effects: EffectSet::default(),
            });
            if let Some(init) = init {
                walk_node(init, state);
            }
        } else if let Some(init) = init {
            walk_node(init, state);
        }
    }
}

fn destructure_names(pattern: Node, src: &str) -> Vec<ImportedName> {
    let mut cursor = pattern.walk();
    let mut out = Vec::new();
    for child in pattern.named_children(&mut cursor) {
        match child.kind() {
            "shorthand_property_identifier_pattern" => {
                out.push(ImportedName {
                    name: text(child, src).to_string(),
                    alias: None,
                    wildcard: false,
                });
            }
            "pair_pattern" => {
                if let (Some(k), Some(v)) = (
                    child.child_by_field_name("key"),
                    child.child_by_field_name("value"),
                ) {
                    if v.kind() == "identifier" {
                        out.push(ImportedName {
                            name: text(k, src).to_string(),
                            alias: Some(text(v, src).to_string()),
                            wildcard: false,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn import_names_from_clause(clause: Node, src: &str) -> (Option<ImportedName>, Option<RawImport>) {
    // Returns (default binding if present, a second RawImport for a
    // trailing namespace/named part if present) — a single combined clause
    // like `import Foo, { a } from 'x'` needs two `RawImport`s since one
    // statement mixes a default-style binding with a named-style one.
    let mut default_name = None;
    let mut second: Option<RawImport> = None;
    let mut cursor = clause.walk();
    let children: Vec<Node> = clause.children(&mut cursor).collect();
    for child in &children {
        match child.kind() {
            "identifier" => default_name = Some(text(*child, src).to_string()),
            "namespace_import" => {
                if let Some(id) = child.named_child(0) {
                    second = Some(RawImport {
                        module: String::new(), // filled in by caller
                        relative_level: 0,
                        from_import: false,
                        names: vec![ImportedName {
                            name: text(id, src).to_string(),
                            alias: None,
                            wildcard: false,
                        }],
                        type_only: false,
                        span: span_of(*child, src),
                        container: String::new(),
                    });
                }
            }
            "named_imports" => {
                let mut names = Vec::new();
                let mut c2 = child.walk();
                for spec in child
                    .named_children(&mut c2)
                    .filter(|c| c.kind() == "import_specifier")
                {
                    let name_field = spec.child_by_field_name("name");
                    let alias_field = spec.child_by_field_name("alias");
                    if let Some(n) = name_field {
                        names.push(ImportedName {
                            name: text(n, src).to_string(),
                            alias: alias_field.map(|a| text(a, src).to_string()),
                            wildcard: false,
                        });
                    }
                }
                second = Some(RawImport {
                    module: String::new(),
                    relative_level: 0,
                    from_import: true,
                    names,
                    type_only: false,
                    span: span_of(*child, src),
                    container: String::new(),
                });
            }
            _ => {}
        }
    }
    (
        default_name.map(|n| ImportedName {
            name: "default".to_string(),
            alias: Some(n),
            wildcard: false,
        }),
        second,
    )
}

pub(super) fn handle_import(node: Node, state: &mut WalkState) {
    let text_all = text(node, state.src);
    let type_only = text_all.trim_start().starts_with("import type");
    let Some(source) = node.child_by_field_name("source") else {
        return;
    };
    let module = text(source, state.src)
        .trim_matches(|c| c == '"' || c == '\'' || c == '`')
        .to_string();
    let container = current_chain(state);
    let span = span_of(node, state.file);

    // `import_clause` isn't a named field either — found by kind.
    let Some(clause) = node
        .named_children(&mut node.walk())
        .find(|c| c.kind() == "import_clause")
    else {
        // side-effect-only `import 'x'`
        state.imports.push(RawImport {
            module,
            relative_level: 0,
            from_import: false,
            names: vec![],
            type_only,
            span,
            container,
        });
        return;
    };

    let (default_name, second) = import_names_from_clause(clause, state.src);
    if let Some(default_name) = default_name {
        state.imports.push(RawImport {
            module: module.clone(),
            relative_level: 0,
            from_import: true,
            names: vec![default_name],
            type_only,
            span: span.clone(),
            container: container.clone(),
        });
    }
    if let Some(mut second) = second {
        second.module = module;
        second.type_only = type_only;
        second.container = container;
        state.imports.push(second);
    }
}

pub(super) fn handle_export(node: Node, state: &mut WalkState) {
    let container = current_chain(state);
    let span = span_of(node, state.file);

    // `export ... from 'source'` (re-export) or `export { a, b as c }` (local)
    let source = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "string")
        .map(|s| {
            text(s, state.src)
                .trim_matches(|c| c == '"' || c == '\'' || c == '`')
                .to_string()
        });

    let has_star = node.children(&mut node.walk()).any(|c| c.kind() == "*");
    let clause = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "export_clause");
    let namespace_export = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "namespace_export");

    if source.is_some() || clause.is_some() || has_star || namespace_export.is_some() {
        let module = source.clone().unwrap_or_else(|| SELF.to_string());
        if let Some(ns) = namespace_export {
            // `export * as ns from './x'`: binds `ns` locally to the whole
            // namespace (re-export-ability of `ns` itself is a documented gap).
            if let Some(id) = ns.named_child(0) {
                state.imports.push(RawImport {
                    module,
                    relative_level: 0,
                    from_import: false,
                    names: vec![ImportedName {
                        name: text(id, state.src).to_string(),
                        alias: None,
                        wildcard: false,
                    }],
                    type_only: false,
                    span,
                    container,
                });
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
                if let Some(n) = spec.child_by_field_name("name") {
                    let alias = spec
                        .child_by_field_name("alias")
                        .map(|a| text(a, state.src).to_string());
                    // Re-exporting from another module: member=original name.
                    // Local re-export (module==SELF): alias is the exposed
                    // name, original name is the local binding it points at
                    // — same "self" mechanism as a named default export.
                    if module == SELF {
                        state.imports.push(RawImport {
                            module: module.clone(),
                            relative_level: 0,
                            from_import: true,
                            names: vec![ImportedName {
                                name: text(n, state.src).to_string(),
                                alias: Some(
                                    alias.unwrap_or_else(|| text(n, state.src).to_string()),
                                ),
                                wildcard: false,
                            }],
                            type_only: false,
                            span: span.clone(),
                            container: container.clone(),
                        });
                    } else {
                        names.push(ImportedName {
                            name: text(n, state.src).to_string(),
                            alias,
                            wildcard: false,
                        });
                    }
                }
            }
            if module != SELF && !names.is_empty() {
                state.imports.push(RawImport {
                    module,
                    relative_level: 0,
                    from_import: true,
                    names,
                    type_only: false,
                    span,
                    container,
                });
            }
            return;
        }
        if has_star {
            state.imports.push(RawImport {
                module,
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
        }
        return;
    }

    // `export <declaration>` / `export default <declaration-or-expression>`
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

    match decl.kind() {
        "function_declaration" | "generator_function_declaration"
            if decl.child_by_field_name("name").is_some() =>
        {
            let idx = handle_function(decl, Vec::new(), state);
            let real_name = state.defs[idx].name.clone();
            self_alias(state, &real_name, "default", span);
        }
        "class_declaration" if decl.child_by_field_name("name").is_some() => {
            let idx = handle_class(decl, Vec::new(), state);
            let real_name = state.defs[idx].name.clone();
            self_alias(state, &real_name, "default", span);
        }
        "function_declaration"
        | "generator_function_declaration"
        | "class_declaration"
        | "arrow_function"
        | "function_expression"
        | "class_expression" => {
            let kind = if decl.kind() == "class_declaration" || decl.kind() == "class_expression" {
                SymbolKind::Class
            } else {
                SymbolKind::Function
            };
            state.defs.push(Definition {
                name: "default".to_string(),
                kind,
                container: container.clone(),
                arity: None,
                param_hash: None,
                span: span.clone(),
                signature: None,
                doc: None,
                attrs: Vec::new(),
                visibility: Visibility::Public,
                effects: EffectSet::default(),
            });
            walk_node(decl, state);
        }
        _ => {
            // `export default <expression>` (identifier, literal, call, ...)
            state.defs.push(Definition {
                name: "default".to_string(),
                kind: SymbolKind::Const,
                container: container.clone(),
                arity: None,
                param_hash: None,
                span: span.clone(),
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

fn self_alias(state: &mut WalkState, real_name: &str, exposed_as: &str, span: crate::graph::Span) {
    state.imports.push(RawImport {
        module: SELF.to_string(),
        relative_level: 0,
        from_import: true,
        names: vec![ImportedName {
            name: real_name.to_string(),
            alias: Some(exposed_as.to_string()),
            wildcard: false,
        }],
        type_only: false,
        span,
        container: String::new(), // self-alias always at module scope
    });
}
