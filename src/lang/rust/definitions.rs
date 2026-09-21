//! Definition-producing handlers: fns (free or method), structs, enums,
//! traits, impl blocks (a container, not a definition), inline `mod`s,
//! type aliases, and consts/statics.

use tree_sitter::Node;

use crate::graph::{EdgeKind, EffectSet, SymbolKind};
use crate::lang::{Definition, RawRef};

use super::walker::{
    current_chain, expr_chain, span_of, text, visibility_of, walk_children, walk_node, Frame,
    WalkState,
};

fn push_def(
    state: &mut WalkState,
    name: String,
    kind: SymbolKind,
    node: Node,
    signature: Option<String>,
) -> (usize, String) {
    let container = current_chain(state);
    let visibility = visibility_of(node, state.src);
    state.defs.push(Definition {
        name: name.clone(),
        kind,
        container: container.clone(),
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc: None,
        attrs: Vec::new(),
        visibility,
        effects: EffectSet::default(),
    });
    let chain = if container.is_empty() {
        name
    } else {
        format!("{container}.{name}")
    };
    (state.defs.len() - 1, chain)
}

pub(super) fn handle_function(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    // Rust uses the same `function_item` node inside an `impl`/`trait` as
    // at module level — the enclosing body is the only thing that makes
    // one a method, so the walker tracks that rather than the node kind.
    let kind = if state.in_type_body {
        SymbolKind::Method
    } else {
        SymbolKind::Function
    };
    let signature = node
        .child_by_field_name("parameters")
        .map(|p| format!("{name}{}", text(p, state.src)));

    let (idx, chain) = push_def(state, name, kind, node, signature);
    state.stack.push(Frame {
        chain,
        def_idx: Some(idx),
    });
    let was_in_type_body = state.in_type_body;
    state.in_type_body = false; // a fn nested inside a fn is a plain Function again
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.in_type_body = was_in_type_body;
    state.stack.pop();
}

pub(super) fn handle_struct(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    push_def(
        state,
        name.clone(),
        SymbolKind::Class,
        node,
        Some(format!("struct {name}")),
    );
    // Field types aren't walked: they're type references, not calls, and
    // Idari doesn't model type-position edges in any language.
}

pub(super) fn handle_enum(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    push_def(
        state,
        name.clone(),
        SymbolKind::Enum,
        node,
        Some(format!("enum {name}")),
    );
    // Variants deliberately aren't separate symbols — the same call TS's
    // enum members and Java's enum constants already get.
}

pub(super) fn handle_trait(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let (idx, chain) = push_def(
        state,
        name.clone(),
        SymbolKind::Interface,
        node,
        Some(format!("trait {name}")),
    );
    state.stack.push(Frame {
        chain,
        def_idx: Some(idx),
    });
    let was = state.in_type_body;
    state.in_type_body = true; // default methods in a trait body are methods
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.in_type_body = was;
    state.stack.pop();
}

/// An `impl` block is a *container*, not a definition — there is no symbol
/// called "impl Foo". Its methods belong to `Foo`, so this pushes `Foo` as
/// the container frame without emitting a symbol of its own. `impl Trait
/// for Foo` additionally records a real `Implements` edge: unlike Go's
/// structural interfaces, Rust writes the relationship down, so reading it
/// is a fact, not an inference.
pub(super) fn handle_impl(node: Node, state: &mut WalkState) {
    let Some(type_node) = node.child_by_field_name("type") else {
        return;
    };
    let type_name = match expr_chain(type_node, state.src) {
        Some(chain) => chain.join("."),
        None => return, // impl for a tuple/reference/complex type: no name to hang methods on
    };

    let container = current_chain(state);
    let chain = if container.is_empty() {
        type_name.clone()
    } else {
        format!("{container}.{type_name}")
    };

    if let Some(trait_node) = node.child_by_field_name("trait") {
        let trait_chain = expr_chain(trait_node, state.src);
        state.refs.push(RawRef {
            chain: trait_chain.clone().unwrap_or_default(),
            kind: EdgeKind::Implements,
            container: chain.clone(),
            span: span_of(trait_node, state.file),
            resolvable: trait_chain.is_some(),
        });
    }

    // def_idx is None: effects inside these methods attach to the methods
    // themselves, and there's no impl-block symbol to attribute anything to.
    state.stack.push(Frame {
        chain,
        def_idx: None,
    });
    let was = state.in_type_body;
    state.in_type_body = true;
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.in_type_body = was;
    state.stack.pop();
}

/// `mod foo { … }` (inline). `mod foo;` (pointing at another file) has no
/// body — nothing to walk, and the other file is indexed on its own, so
/// it's recorded as a symbol but not descended into.
pub(super) fn handle_mod(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let (idx, chain) = push_def(
        state,
        name.clone(),
        SymbolKind::Module,
        node,
        Some(format!("mod {name}")),
    );
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    state.stack.push(Frame {
        chain,
        def_idx: Some(idx),
    });
    let was = state.in_type_body;
    state.in_type_body = false;
    walk_children(body, state);
    state.in_type_body = was;
    state.stack.pop();
}

pub(super) fn handle_type_alias(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    push_def(
        state,
        name.clone(),
        SymbolKind::TypeAlias,
        node,
        Some(format!("type {name}")),
    );
}

pub(super) fn handle_const(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    push_def(state, name, SymbolKind::Const, node, None);
    if let Some(value) = node.child_by_field_name("value") {
        walk_node(value, state);
    }
}
