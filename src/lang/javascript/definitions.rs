//! Definition-producing handlers: functions, classes and their members,
//! interfaces, enums, type aliases. Each returns/pushes a `Definition` onto
//! `WalkState.defs`; none of them decide *when* they run — that's
//! `walker::walk_node`'s job.

use tree_sitter::Node;

use crate::graph::{Attr, EdgeKind, EffectSet, SymbolKind};
use crate::lang::{Definition, RawRef};

use super::walker::{
    current_chain, dotted_chain, span_of, text, visibility_of, walk_children, walk_node, Frame,
    WalkState,
};

/// Records a function declaration and walks its body; returns its definition's index.
pub(super) fn handle_function(node: Node, attrs: Vec<Attr>, state: &mut WalkState) -> usize {
    let name = node
        .child_by_field_name("name")
        .map(|n| text(n, state.src).to_string())
        .unwrap_or_else(|| "default".to_string());
    let container = current_chain(state);
    let signature = node
        .child_by_field_name("parameters")
        .map(|p| format!("{name}{}", text(p, state.src)));
    state.defs.push(Definition {
        name: name.clone(),
        kind: SymbolKind::Function,
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc: None,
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
        def_idx: Some(idx),
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.stack.pop();
    idx
}

/// Records a class with its decorators and `extends`/`implements`, then its members.
pub(super) fn handle_class(node: Node, attrs: Vec<Attr>, state: &mut WalkState) -> usize {
    let extra = decorator_attrs(node, state);
    let mut attrs = attrs;
    attrs.extend(extra);
    let name = node
        .child_by_field_name("name")
        .map(|n| text(n, state.src).to_string())
        .unwrap_or_else(|| "default".to_string());
    let container = current_chain(state);
    state.defs.push(Definition {
        name: name.clone(),
        kind: SymbolKind::Class,
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature: Some(format!("class {name}")),
        doc: None,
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

    // `class_heritage` isn't a named field in the grammar, just a bare
    // `optional($.class_heritage)` — found by kind, not by field name.
    if let Some(heritage) = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "class_heritage")
    {
        if let Some(expr) = heritage.named_child(0) {
            let chain = dotted_chain(expr, state.src);
            state.refs.push(RawRef {
                chain: chain.clone().unwrap_or_default(),
                kind: EdgeKind::Extends,
                container: new_chain.clone(),
                span: span_of(expr, state.file),
                resolvable: chain.is_some(),
            });
        }
    }

    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_class_body(body, state);
    }
    state.stack.pop();
    idx
}

/// Records each method and field in a class body.
fn walk_class_body(body: Node, state: &mut WalkState) {
    // No `member` field to rely on here: the JS grammar's `class_body` uses
    // `field('member', ...)` but TS's own `class_body` (a separately
    // defined rule, not a reuse of JS's) doesn't wrap members in a field at
    // all — plain kind matching over all children works for both.
    //
    // Decorator placement differs by grammar too: JS nests a method's/
    // field's `decorator`s *inside* its own node. TS's grammar instead
    // emits each `decorator` as its own preceding sibling directly under
    // `class_body` — confirmed by inspecting the actual parse tree, not
    // assumed from the grammar source, since this one is easy to get wrong.
    // So decorators are accumulated as siblings are walked and handed to
    // whichever member follows, *in addition to* checking inside the
    // member itself, to cover both grammars' shapes.
    let mut cursor = body.walk();
    let mut pending: Vec<Attr> = Vec::new();
    for member in body.children(&mut cursor) {
        match member.kind() {
            "decorator" => {
                if let Some(a) = decorator_expr_attr(member, state) {
                    pending.push(a);
                }
            }
            "method_definition" => {
                let attrs = std::mem::take(&mut pending);
                handle_method(member, attrs, state);
            }
            "field_definition" | "public_field_definition" => {
                let attrs = std::mem::take(&mut pending);
                handle_field(member, attrs, state);
            }
            _ => {
                pending.clear();
                walk_node(member, state);
            }
        }
    }
}

/// `node` is a class_declaration (always) or, in JS's grammar only, a
/// method_definition/field_definition that nests its own `decorator`
/// field(s) — see `walk_class_body` for why members need a second,
/// sibling-based check too.
fn decorator_attrs(node: Node, state: &mut WalkState) -> Vec<Attr> {
    let mut cursor = node.walk();
    node.children_by_field_name("decorator", &mut cursor)
        .filter_map(|deco| decorator_expr_attr(deco, state))
        .collect()
}

/// Extracts one decorator's name (dropping call arguments) and also walks
/// its expression generically so `@Get('/x')`-style calls still yield a
/// real `Calls` ref — shared by the TS class-body-sibling shape above and
/// the JS nested-in-member shape in `decorator_attrs`.
fn decorator_expr_attr(deco: Node, state: &mut WalkState) -> Option<Attr> {
    let expr = deco.named_child(0)?;
    let target = if expr.kind() == "call_expression" {
        expr.child_by_field_name("function")
    } else {
        Some(expr)
    };
    let attr = target
        .and_then(|t| dotted_chain(t, state.src))
        .map(|chain| Attr {
            name: chain.join("."),
            type_only: false,
        });
    walk_node(expr, state);
    attr
}

/// Records one class method with its decorators, then walks its body.
fn handle_method(node: Node, mut attrs: Vec<Attr>, state: &mut WalkState) {
    attrs.extend(decorator_attrs(node, state)); // JS-grammar shape: nested inside the node
    let name = node
        .child_by_field_name("name")
        .map(|n| text(n, state.src).to_string())
        .unwrap_or_else(|| "<computed>".to_string());
    let container = current_chain(state);
    let signature = node
        .child_by_field_name("parameters")
        .map(|p| format!("{name}{}", text(p, state.src)));
    state.defs.push(Definition {
        name: name.clone(),
        kind: SymbolKind::Method,
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc: None,
        attrs,
        visibility: visibility_of(&name),
        effects: EffectSet::default(),
    });
    let idx = state.defs.len() - 1;
    let new_chain = format!("{container}.{name}");
    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.stack.pop();
}

/// A class field whose value is a function is effectively a method (the
/// common `foo = () => {...}` class-property pattern) — handled here
/// rather than as a `Const`, matching the docs/language-notes call-out.
fn handle_field(node: Node, mut attrs: Vec<Attr>, state: &mut WalkState) {
    attrs.extend(decorator_attrs(node, state)); // JS-grammar shape: nested inside the node
                                                // JS's `field_definition` names this field `property`; TS's own
                                                // `public_field_definition` (see walk_class_body) calls it `name`.
    let Some(name_node) = node
        .child_by_field_name("property")
        .or_else(|| node.child_by_field_name("name"))
    else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let container = current_chain(state);
    let initializer = node.child_by_field_name("value");
    let is_fn = initializer
        .map(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
        .unwrap_or(false);

    state.defs.push(Definition {
        name: name.clone(),
        kind: if is_fn {
            SymbolKind::Method
        } else {
            SymbolKind::Const
        },
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature: None,
        doc: None,
        attrs,
        visibility: visibility_of(&name),
        effects: EffectSet::default(),
    });
    let idx = state.defs.len() - 1;

    if let Some(init) = initializer {
        if is_fn {
            let new_chain = format!("{container}.{name}");
            state.stack.push(Frame {
                chain: new_chain,
                def_idx: Some(idx),
            });
            if let Some(body) = init.child_by_field_name("body") {
                walk_node(body, state);
            }
            state.stack.pop();
        } else {
            walk_node(init, state);
        }
    }
}

/// Records a TypeScript interface and its method signatures.
pub(super) fn handle_interface(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let container = current_chain(state);
    let new_chain = if container.is_empty() {
        name.clone()
    } else {
        format!("{container}.{name}")
    };

    // `extends_type_clause`, like `class_heritage`, is a bare optional —
    // found by kind, not by field name.
    if let Some(extends) = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "extends_type_clause")
    {
        let mut cursor = extends.walk();
        for t in extends.named_children(&mut cursor) {
            let chain = dotted_chain(t, state.src);
            state.refs.push(RawRef {
                chain: chain.clone().unwrap_or_default(),
                kind: EdgeKind::Extends,
                container: new_chain.clone(),
                span: span_of(t, state.file),
                resolvable: chain.is_some(),
            });
        }
    }

    state.defs.push(Definition {
        name: name.clone(),
        kind: SymbolKind::Interface,
        container,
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

/// Records a TypeScript enum.
pub(super) fn handle_enum(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    state.defs.push(Definition {
        name: name.clone(),
        kind: SymbolKind::Enum,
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

/// Records a TypeScript `type X = …`.
pub(super) fn handle_type_alias(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    state.defs.push(Definition {
        name: name.clone(),
        kind: SymbolKind::TypeAlias,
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
