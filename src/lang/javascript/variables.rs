//! `const`/`let`/`var` declarations. A declarator is one of three things:
//! a CommonJS `require()` / dynamic `import()` (an import), a function
//! value like `const f = () => {}` (a definition), or any other value (a
//! top-level `Const`).

use tree_sitter::Node;

use crate::graph::{EdgeKind, EffectSet, SymbolKind};
use crate::lang::{Definition, ImportedName, RawRef};

use super::imports::{name, raw_import, unquote};
use super::walker::{
    current_chain, current_def_idx, span_of, text, visibility_of, walk_node, Frame, WalkState,
};

/// Records top-level `const`/`let`/`var`s: functions, classes, `require`s and values.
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

        if let Some(module) = init.and_then(|i| module_call_target(i, state.src)) {
            record_module_binding(node, name_node, module, state);
            continue; // this declarator was an import, not a definition
        }

        if name_node.kind() != "identifier" {
            if let Some(init) = init {
                walk_node(init, state);
            }
            continue; // destructuring target with no require/import(): documented gap
        }

        let is_fn = init
            .map(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
            .unwrap_or(false);
        let var_name = text(name_node, state.src).to_string();
        if is_fn {
            define_function_value(decl, init, var_name, state);
        } else if current_def_idx(state).is_none() && state.fn_depth == 0 {
            // Top-level non-function value: a Const. Inside a function body
            // it's a local and deliberately not a symbol.
            let idx = push_def(state, var_name.clone(), SymbolKind::Const, decl, None);
            record_typed_object(decl, init, &var_name, state);
            if let Some(init) = init {
                // The initializer is the Const's own scope: calls in it come
                // *from* the Const, and `const x = { run() { let i } }`
                // must not turn `i` into a top-level symbol.
                state.stack.push(Frame {
                    chain: var_name,
                    def_idx: Some(idx),
                });
                walk_node(init, state);
                state.stack.pop();
            }
        } else if let Some(init) = init {
            walk_node(init, state);
        }
    }
}

/// `const rustChecker: Checker = { ... }`: an object literal written to an
/// interface is TypeScript's class-free way to implement it, so it gets
/// the same `Implements` edge `class X implements Checker` would. That
/// lets a set of such objects form a strategy family. Only a plain named
/// type counts; `Record<..>`, unions and arrays aren't one interface.
fn record_typed_object(decl: Node, init: Option<Node>, name: &str, state: &mut WalkState) {
    if init.map(|i| i.kind()) != Some("object") {
        return;
    }
    let Some(ty) = decl
        .child_by_field_name("type")
        .and_then(|annotation| annotation.named_child(0))
        .filter(|t| matches!(t.kind(), "type_identifier" | "nested_type_identifier"))
    else {
        return;
    };
    let chain: Vec<String> = text(ty, state.src).split('.').map(str::to_string).collect();
    state.refs.push(RawRef {
        chain,
        kind: EdgeKind::Implements,
        container: name.to_string(),
        span: span_of(ty, state.file),
        resolvable: true,
    });
}

/// `require('x')` or (optionally `await`-wrapped) `import('literal')` as a
/// declarator's initializer — both are whole-module bindings in practice.
/// A computed path isn't statically resolvable and returns `None`.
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
    let arg = args.named_children(&mut args.walk()).next()?;
    (arg.kind() == "string").then(|| unquote(arg, src))
}

/// `const x = require('m')` binds the whole module; `const { a, b: c } =
/// require('m')` binds named members.
fn record_module_binding(stmt: Node, target: Node, module: String, state: &mut WalkState) {
    let span = span_of(stmt, state.file);
    let container = current_chain(state);
    let (from_import, names) = match target.kind() {
        "identifier" => (false, vec![name(text(target, state.src), None)]),
        "object_pattern" => (true, destructure_names(target, state.src)),
        _ => return,
    };
    state
        .imports
        .push(raw_import(module, from_import, names, span, container));
}

/// The names pulled out by `const { a, b: c } = …`.
fn destructure_names(pattern: Node, src: &str) -> Vec<ImportedName> {
    let mut cursor = pattern.walk();
    pattern
        .named_children(&mut cursor)
        .filter_map(|child| match child.kind() {
            "shorthand_property_identifier_pattern" => Some(name(text(child, src), None)),
            "pair_pattern" => {
                let k = child.child_by_field_name("key")?;
                let v = child.child_by_field_name("value")?;
                (v.kind() == "identifier")
                    .then(|| name(text(k, src), Some(text(v, src).to_string())))
            }
            _ => None,
        })
        .collect()
}

/// `const f = () => {…}` / `const f = function(){…}` — a function
/// definition in everything but syntax.
fn define_function_value(decl: Node, init: Option<Node>, var_name: String, state: &mut WalkState) {
    let signature = init
        .and_then(|v| v.child_by_field_name("parameters"))
        .map(|p| format!("{var_name}{}", text(p, state.src)));
    let container = current_chain(state);
    let idx = push_def(
        state,
        var_name.clone(),
        SymbolKind::Function,
        decl,
        signature,
    );
    let chain = if container.is_empty() {
        var_name
    } else {
        format!("{container}.{var_name}")
    };
    state.stack.push(Frame {
        chain,
        def_idx: Some(idx),
    });
    if let Some(body) = init.and_then(|v| v.child_by_field_name("body")) {
        walk_node(body, state);
    }
    state.stack.pop();
}

/// Adds one definition to the walk's results.
fn push_def(
    state: &mut WalkState,
    def_name: String,
    kind: SymbolKind,
    node: Node,
    signature: Option<String>,
) -> usize {
    state.defs.push(Definition {
        visibility: visibility_of(&def_name),
        name: def_name,
        kind,
        container: current_chain(state),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc: None,
        attrs: Vec::new(),
        effects: EffectSet::default(),
    });
    state.defs.len() - 1
}
