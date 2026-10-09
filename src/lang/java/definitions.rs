//! Definition-producing handlers: classes/interfaces/enums/records (with
//! `extends`/`implements` refs), methods/constructors, and fields.

use tree_sitter::Node;

use crate::graph::{EdgeKind, EffectSet, SymbolKind};
use crate::lang::{Definition, RawRef};

use super::walker::{
    annotation_attrs, current_chain, span_of, text, type_chain, visibility_from_modifiers,
    walk_children, walk_node, Frame, WalkState,
};

/// Records a type used in `extends`/`implements` as a reference of `kind`.
fn push_type_ref(state: &mut WalkState, container_chain: &str, t: Node, kind: EdgeKind) {
    let chain = type_chain(t, state.src);
    let span = span_of(t, state.file);
    state.refs.push(RawRef {
        chain: chain.clone().unwrap_or_default(),
        kind,
        container: container_chain.to_string(),
        span,
        resolvable: chain.is_some(),
    });
}

/// Handles `class_declaration`, `interface_declaration`, `enum_declaration`,
/// and `record_declaration` — one type-body concept in Java, so one
/// handler, keyed off `node.kind()` only for what actually differs
/// (symbol kind, and which field carries `extends`/`implements`).
pub(super) fn handle_class_like(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let kind = match node.kind() {
        "interface_declaration" => SymbolKind::Interface,
        "enum_declaration" => SymbolKind::Enum,
        _ => SymbolKind::Class, // class_declaration, record_declaration
    };
    let container = current_chain(state);
    let attrs = annotation_attrs(node, state.src);
    let visibility = visibility_from_modifiers(node, state.src);
    let label = node.kind().trim_end_matches("_declaration");

    state.defs.push(Definition {
        name: name.clone(),
        kind,
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature: Some(format!("{label} {name}")),
        doc: None,
        attrs,
        visibility,
        effects: EffectSet::default(),
    });
    let idx = state.defs.len() - 1;
    let new_chain = if container.is_empty() {
        name
    } else {
        format!("{container}.{name}")
    };

    // `class_declaration` wraps these in `field('superclass', ...)` /
    // `field('interfaces', ...)`; `interface_declaration`'s own
    // `extends_interfaces` is a bare `optional(...)`, found by kind.
    if let Some(superclass) = node.child_by_field_name("superclass") {
        if let Some(t) = superclass.named_child(0) {
            push_type_ref(state, &new_chain, t, EdgeKind::Extends);
        }
    }
    let interfaces_clause = node.child_by_field_name("interfaces").or_else(|| {
        node.children(&mut node.walk())
            .find(|c| c.kind() == "extends_interfaces")
    });
    if let Some(clause) = interfaces_clause {
        // Both `super_interfaces` (implements) and `extends_interfaces`
        // (an interface extending others) wrap a single `type_list` child.
        if let Some(type_list) = clause.named_child(0) {
            let edge_kind = if node.kind() == "interface_declaration" {
                EdgeKind::Extends
            } else {
                EdgeKind::Implements
            };
            let mut cursor = type_list.walk();
            for t in type_list.named_children(&mut cursor) {
                push_type_ref(state, &new_chain, t, edge_kind);
            }
        }
    }

    let types = node
        .child_by_field_name("body")
        .map(|b| super::receivers::field_types(b, state.src))
        .unwrap_or_default();
    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
        types,
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.stack.pop();
}

/// Handles `method_declaration`, `constructor_declaration`, and
/// `compact_constructor_declaration` (records) — all three carry `name`
/// and (for the first two) `parameters` as real fields, and Java has no
/// bare top-level functions, so this is always a `Method`.
pub(super) fn handle_method(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let container = current_chain(state);
    let attrs = annotation_attrs(node, state.src);
    let visibility = visibility_from_modifiers(node, state.src);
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
        visibility,
        effects: EffectSet::default(),
    });
    let idx = state.defs.len() - 1;
    // Methods only ever occur inside a type body in valid Java, so
    // `container` is never empty here.
    let new_chain = format!("{container}.{name}");
    let types = node
        .child_by_field_name("parameters")
        .map(|p| super::receivers::parameter_types(p, state.src))
        .unwrap_or_default();
    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
        types,
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state); // abstract/interface methods have no body: nothing to recurse into
    }
    state.stack.pop();
}

/// Records a field declaration (one definition per declared name).
pub(super) fn handle_field(node: Node, state: &mut WalkState) {
    let attrs = annotation_attrs(node, state.src);
    let visibility = visibility_from_modifiers(node, state.src);
    let container = current_chain(state);
    let mut cursor = node.walk();
    for decl in node
        .children(&mut cursor)
        .filter(|c| c.kind() == "variable_declarator")
    {
        let Some(name_node) = decl.child_by_field_name("name") else {
            continue;
        };
        let name = text(name_node, state.src).to_string();
        state.defs.push(Definition {
            name,
            kind: SymbolKind::Const,
            container: container.clone(),
            arity: None,
            param_hash: None,
            span: span_of(decl, state.file),
            signature: None,
            doc: None,
            attrs: attrs.clone(),
            visibility,
            effects: EffectSet::default(),
        });
        if let Some(value) = decl.child_by_field_name("value") {
            walk_node(value, state);
        }
    }
}
