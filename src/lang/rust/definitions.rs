//! Definition-producing handlers: fns (free or method), structs, enums,
//! traits, impl blocks (a container, not a definition), inline `mod`s,
//! type aliases, and consts/statics.

use tree_sitter::Node;

use crate::graph::{Attr, EdgeKind, EffectSet, SymbolKind};
use crate::lang::{Definition, RawRef};

use super::walker::{
    current_chain, expr_chain, span_of, text, visibility_of, walk_children, walk_node, Frame,
    WalkState,
};

/// Adds one definition to the walk's results.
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

/// True when the attributes directly above `fn` include a test marker
/// (`#[test]`, `#[tokio::test]`, `#[rstest]`, …).
fn is_test_fn(node: Node, src: &str) -> bool {
    let mut prev = node.prev_named_sibling();
    while let Some(attr) = prev.filter(|p| p.kind() == "attribute_item") {
        let body = text(attr, src)
            .trim_start_matches("#[")
            .trim_end_matches(']');
        let path = body.split('(').next().unwrap_or(body);
        if path
            .rsplit("::")
            .next()
            .is_some_and(|last| last.ends_with("test"))
        {
            return true;
        }
        prev = attr.prev_named_sibling();
    }
    false
}

/// Records an `fn` (a method inside an `impl` or `trait`), then walks its body.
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
    // `#[test]` / `#[tokio::test]`: run by the test harness, never called
    // from code. Recorded so `map` doesn't list it as dead.
    if is_test_fn(node, state.src) {
        state.defs[idx].attrs.push(Attr {
            name: "test".to_string(),
            type_only: false,
        });
    }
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

/// Records a `struct` as a class.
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
    // Field types aren't walked as references here: a type named in a
    // field is a *mention* (`lang::mentions`), which keeps it off `map`'s
    // dead-code list without claiming an edge.
}

/// Records an `enum`.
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

/// Records a `trait` as an interface, then its method signatures.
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

    let mut trait_name = None;
    if let Some(trait_node) = node.child_by_field_name("trait") {
        let trait_chain = expr_chain(trait_node, state.src);
        trait_name = trait_chain.as_ref().and_then(|c| c.last().cloned());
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
    let first_def = state.defs.len();
    state.stack.push(Frame {
        chain: chain.clone(),
        def_idx: None,
    });
    let was = state.in_type_body;
    state.in_type_body = true;
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.in_type_body = was;
    state.stack.pop();

    // Each method of `impl Trait for X` is tagged `impl Trait`. Two uses:
    // a trait method is called through the trait (so it's never "dead" for
    // lack of a direct caller), and `impl Drop` is the RAII signal that
    // `query::patterns` reads, even though `Drop` itself is never indexed.
    if let Some(trait_name) = trait_name {
        for def in &mut state.defs[first_def..] {
            if def.kind == SymbolKind::Method && def.container == chain {
                def.attrs.push(Attr {
                    name: format!("impl {trait_name}"),
                    type_only: false,
                });
            }
        }
    }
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
        // `mod console;` brings child module `console` into scope, so
        // `console::ConsoleNotifier::new()` is a call into this crate.
        // Without the binding, every call written that way (idiomatic
        // Rust) stays unresolved. Only at file top level: a `mod x;`
        // nested inside an inline module lives at a different file path.
        if current_chain(state).is_empty() {
            super::imports::bind_child_module(&name, span_of(node, state.file), state);
        }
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

/// Records a `type X = …`.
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

/// Records a `const` or `static`.
pub(super) fn handle_const(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let (idx, chain) = push_def(state, name, SymbolKind::Const, node, None);
    // The initializer is the constant's own scope: in
    // `static CONFIG: Lazy<Config> = Lazy::new(Config::load);` it's
    // `CONFIG` that builds a `Config` (Singleton evidence), not the module.
    if let Some(value) = node.child_by_field_name("value") {
        state.stack.push(Frame {
            chain,
            def_idx: Some(idx),
        });
        walk_node(value, state);
        state.stack.pop();
    }
}
