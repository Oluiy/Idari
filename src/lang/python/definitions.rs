//! Definition-producing handlers: functions, classes (incl. base-class
//! `Extends` refs), and top-level/class-level simple assignments (`Const`),
//! plus decorator extraction shared by both function and class defs.

use tree_sitter::Node;

use crate::graph::{Attr, EdgeKind, EffectSet, SymbolKind};
use crate::lang::{Definition, RawRef};

use super::walker::{
    current_chain, current_is_class, current_is_function, docstring_of, dotted_chain,
    parse_string_list, span_of, text, visibility_of, walk_children, walk_node, Frame, WalkState,
};

/// `node`: `decorated_definition`. Extracts each `@decorator`'s dotted name
/// (dropping call arguments) and also walks the decorator expression
/// generically so `@app.route("/x")` still yields a real `Calls` ref.
pub(super) fn decorator_attrs(node: Node, state: &mut WalkState) -> Vec<Attr> {
    let mut cursor = node.walk();
    let mut attrs = Vec::new();
    for deco in node
        .children(&mut cursor)
        .filter(|c| c.kind() == "decorator")
    {
        // decorator: '@' expression '\n' — the expression is deco's only named child.
        if let Some(expr) = deco.named_child(0) {
            let target = match expr.kind() {
                "call" => expr.child_by_field_name("function"),
                _ => Some(expr),
            };
            if let Some(t) = target {
                if let Some(chain) = dotted_chain(t, state.src) {
                    attrs.push(Attr {
                        name: chain.join("."),
                        type_only: false,
                    });
                }
            }
            walk_node(expr, state);
        }
    }
    attrs
}

/// Records a `def` (a method inside a class) with its decorators, then walks its body.
pub(super) fn handle_function(node: Node, attrs: Vec<Attr>, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let container = current_chain(state);
    let kind = if current_is_class(state) {
        SymbolKind::Method
    } else {
        SymbolKind::Function
    };
    let signature = node
        .child_by_field_name("parameters")
        .map(|p| format!("{name}{}", text(p, state.src)));
    let doc = node
        .child_by_field_name("body")
        .and_then(|b| docstring_of(b, state.src));

    state.defs.push(Definition {
        name: name.clone(),
        kind,
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc,
        attrs,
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
        is_class: false,
        def_idx: Some(idx),
    });
    // Default values run too: `db = Depends(get_db)` and FastAPI's
    // `user = Depends(require_role("admin"))` are how dependencies are
    // wired, and are often a function's only use.
    if let Some(params) = node.child_by_field_name("parameters") {
        let mut cursor = params.walk();
        for p in params.named_children(&mut cursor) {
            if let Some(value) = p.child_by_field_name("value") {
                walk_node(value, state);
            }
        }
    }
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.stack.pop();
}

/// Records a class with its bases and decorators, then walks its body.
pub(super) fn handle_class(node: Node, attrs: Vec<Attr>, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let container = current_chain(state);
    let bases_text = node
        .child_by_field_name("superclasses")
        .map(|n| text(n, state.src).to_string());
    let signature = Some(match &bases_text {
        Some(b) => format!("class {name}{b}"),
        None => format!("class {name}"),
    });
    let doc = node
        .child_by_field_name("body")
        .and_then(|b| docstring_of(b, state.src));

    state.defs.push(Definition {
        name: name.clone(),
        kind: SymbolKind::Class,
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc,
        attrs,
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
        chain: new_chain.clone(),
        is_class: true,
        def_idx: Some(idx),
    });

    if let Some(superclasses) = node.child_by_field_name("superclasses") {
        let mut cursor = superclasses.walk();
        for base in superclasses.named_children(&mut cursor) {
            if base.kind() == "keyword_argument" {
                continue; // e.g. `class Foo(metaclass=Meta)` — not an Extends edge
            }
            let chain = dotted_chain(base, state.src);
            state.refs.push(RawRef {
                chain: chain.clone().unwrap_or_default(),
                kind: EdgeKind::Extends,
                container: new_chain.clone(),
                span: span_of(base, state.file),
                resolvable: chain.is_some(),
            });
        }
    }

    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.stack.pop();
}

/// Records assignments outside functions as constants, and reads `__all__`.
pub(super) fn handle_assignment(node: Node, state: &mut WalkState) {
    let left = node.child_by_field_name("left");
    let right = node.child_by_field_name("right");

    if let Some(left) = left {
        if left.kind() == "identifier" {
            let name = text(left, state.src).to_string();
            if name == "__all__" {
                if let Some(right) = right {
                    state.dunder_all = parse_string_list(right, state.src);
                }
            } else if !current_is_function(state) {
                state.defs.push(Definition {
                    name: name.clone(),
                    kind: SymbolKind::Const,
                    container: current_chain(state),
                    arity: None,
                    param_hash: None,
                    span: span_of(node, state.file),
                    signature: None,
                    doc: None,
                    attrs: Vec::new(),
                    visibility: visibility_of(&name),
                    effects: EffectSet::default(),
                });
            }
        } else {
            walk_node(left, state);
        }
    }
    if let Some(right) = right {
        walk_node(right, state);
    }
}
