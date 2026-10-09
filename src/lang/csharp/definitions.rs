//! Definition-producing handlers: types (class/struct/interface/enum/
//! record, unified — see `handle_type_declaration`), methods/constructors,
//! properties, and fields.

use tree_sitter::Node;

use crate::graph::{EdgeKind, EffectSet, SymbolKind};
use crate::lang::{Definition, RawRef};

use super::receivers;
use super::walker::{
    annotation_attrs, current_chain, dotted_chain, span_of, text, visibility_of, walk_children,
    walk_node, Frame, WalkState,
};

/// Handles `class_declaration`, `struct_declaration`, `interface_declaration`,
/// `enum_declaration`, and `record_declaration` — one type-body concept,
/// one handler. A `partial class Foo` in this file and another `partial
/// class Foo` in a sibling file both extract to a `Definition` with the
/// same identity (same module path — directory-derived, so they need to be
/// in the same directory — same container, name, kind); `src/index.rs`
/// assigns them the same `SymbolId`, and `Store::upsert_symbol` merges
/// their spans rather than one overwriting the other (ARCHITECTURE.md §5).
/// No `partial`-specific code is needed here at all — identity-by-content
/// does the merging for free.
pub(super) fn handle_type_declaration(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let kind = match node.kind() {
        "interface_declaration" => SymbolKind::Interface,
        "enum_declaration" => SymbolKind::Enum,
        _ => SymbolKind::Class, // class, struct, record
    };
    let container = current_chain(state);
    let attrs = annotation_attrs(node, state.src);
    let visibility = visibility_of(node, state.src);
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

    // `base_list` is a bare `optional(...)`, not a named field — found by
    // kind. C#'s base list doesn't syntactically distinguish a base class
    // from implemented interfaces the way Java's `extends`/`implements`
    // keywords do (only the *first* entry may be a class, and only from
    // semantic rules Idari doesn't apply) — every entry is emitted as
    // `Extends` rather than guessing which one is the "real" base class.
    if let Some(base_list) = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "base_list")
    {
        let mut cursor = base_list.walk();
        for t in base_list
            .named_children(&mut cursor)
            .filter(|c| c.kind() != "argument_list")
        {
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

    // Collected before walking the body: a field may be declared below
    // the method that uses it.
    let mut types = receivers::primary_constructor_types(node, state.src);
    if let Some(body) = node.child_by_field_name("body") {
        types.extend(receivers::member_types(body, state.src));
    }
    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
        types,
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state); // enums, delegates, and `;`-bodied partial declarations have none
    }
    state.stack.pop();
}

/// Records a method, constructor or local function, with its parameter types, then walks its body.
pub(super) fn handle_method(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let container = current_chain(state);
    let attrs = annotation_attrs(node, state.src);
    let visibility = visibility_of(node, state.src);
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
    let new_chain = format!("{container}.{name}"); // methods only ever occur inside a type body
    let types = node
        .child_by_field_name("parameters")
        .map(|p| receivers::parameter_types(p, state.src))
        .unwrap_or_default();
    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
        types,
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state); // abstract/interface methods (`;`-bodied): nothing to recurse into
    }
    state.stack.pop();
}

/// Properties (`public int Count { get; set; }`). The signature keeps the
/// type (`ExpenseItem ExpenseItem`), which is how `explain` and DI-field
/// resolution know what it holds.
pub(super) fn handle_property(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let attrs = annotation_attrs(node, state.src);
    let visibility = visibility_of(node, state.src);
    let signature = node
        .child_by_field_name("type")
        .map(|t| format!("{} {name}", text(t, state.src)));
    state.defs.push(Definition {
        name,
        kind: SymbolKind::Property,
        container: current_chain(state),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc: None,
        attrs,
        visibility,
        effects: EffectSet::default(),
    });
    if let Some(value) = node.child_by_field_name("value") {
        walk_node(value, state);
    }
}

/// Records a field or property declaration.
pub(super) fn handle_field(node: Node, state: &mut WalkState) {
    let attrs = annotation_attrs(node, state.src);
    let visibility = visibility_of(node, state.src);
    let container = current_chain(state);
    let Some(var_decl) = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "variable_declaration")
    else {
        return;
    };
    // A `const` stays a constant; anything else is a field of the type.
    let is_const = node
        .children(&mut node.walk())
        .any(|c| c.kind() == "modifier" && text(c, state.src) == "const");
    let type_text = var_decl
        .child_by_field_name("type")
        .map(|t| text(t, state.src).to_string());
    let mut cursor = var_decl.walk();
    for decl in var_decl
        .children(&mut cursor)
        .filter(|c| c.kind() == "variable_declarator")
    {
        let Some(name_node) = decl.child_by_field_name("name") else {
            continue;
        };
        let name = text(name_node, state.src).to_string();
        state.defs.push(Definition {
            signature: type_text.as_ref().map(|t| format!("{t} {name}")),
            name,
            kind: if is_const {
                SymbolKind::Const
            } else {
                SymbolKind::Field
            },
            container: container.clone(),
            arity: None,
            param_hash: None,
            span: span_of(decl, state.file),
            doc: None,
            attrs: attrs.clone(),
            visibility,
            effects: EffectSet::default(),
        });
        // `= value` isn't a named field on `variable_declarator` — the
        // trailing expression (if any) is just its last named child.
        if decl.named_child_count() > 1 {
            if let Some(value) = decl.named_child(decl.named_child_count() as u32 - 1) {
                walk_node(value, state);
            }
        }
    }
}
