//! Shared walker state, node-reading helpers, and the single dispatch
//! point (`walk_node`) — see `python/walker.rs`/`javascript/walker.rs` for
//! the pattern this repeats.

use tree_sitter::{Node, Tree};

use crate::graph::{EffectSet, Span, SymbolKind, Visibility};
use crate::lang::{Definition, RawImport, RawRef};

use super::definitions::{handle_class_like, handle_field, handle_method};
use super::imports::handle_import_declaration;
use super::refs::{handle_method_invocation, handle_object_creation};

/// One scope being walked (file, type or function): its chain and definition.
pub(super) struct Frame {
    pub(super) chain: String,
    pub(super) def_idx: Option<usize>, // None = top level (outside any type)
    /// Names this scope declares, with their types: a class's fields or a
    /// method's parameters. How `gateway.charge()` is read as
    /// `PaymentGateway.charge()` (`receivers.rs`).
    pub(super) types: Vec<(String, String)>,
}

/// Everything collected while walking one file, plus the stack of open scopes.
pub(super) struct WalkState<'a> {
    pub(super) src: &'a str,
    pub(super) file: &'a str,
    pub(super) defs: Vec<Definition>,
    pub(super) imports: Vec<RawImport>,
    pub(super) refs: Vec<RawRef>,
    pub(super) stack: Vec<Frame>,
    pub(super) module_effects: EffectSet,
}

/// What walking one file produced: definitions, imports, references.
pub(super) struct WalkResult {
    pub(super) defs: Vec<Definition>,
    pub(super) imports: Vec<RawImport>,
    pub(super) refs: Vec<RawRef>,
}

/// Walks a parsed file once, collecting definitions, imports and references.
pub(super) fn walk(tree: &Tree, src: &str, file: &str) -> WalkResult {
    let mut state = WalkState {
        src,
        file,
        defs: Vec::new(),
        imports: Vec::new(),
        refs: Vec::new(),
        stack: vec![Frame {
            chain: String::new(),
            def_idx: None,
            types: Vec::new(),
        }],
        module_effects: EffectSet::default(),
    };
    walk_children(tree.root_node(), &mut state);

    let module_name = file.rsplit('/').next().unwrap_or(file).to_string();
    state.defs.push(Definition {
        name: module_name,
        kind: SymbolKind::Module,
        container: String::new(),
        arity: None,
        param_hash: None,
        span: span_of(tree.root_node(), file),
        signature: None,
        doc: None,
        attrs: Vec::new(),
        visibility: Visibility::Public,
        effects: state.module_effects.clone(),
    });

    WalkResult {
        defs: state.defs,
        imports: state.imports,
        refs: state.refs,
    }
}

/// A node's source text (empty if it isn't valid UTF-8).
pub(super) fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

/// A node's position as a `Span` in `file`.
pub(super) fn span_of(node: Node, file: &str) -> Span {
    let s = node.start_position();
    let e = node.end_position();
    Span {
        file: file.to_string(),
        start_line: s.row as u32 + 1,
        start_col: s.column as u32,
        end_line: e.row as u32 + 1,
        end_col: e.column as u32,
    }
}

/// The chain of the innermost open scope (`Type.method`).
pub(super) fn current_chain(state: &WalkState) -> String {
    state.stack.last().unwrap().chain.clone()
}
/// The definition of the innermost open scope, if inside one.
pub(super) fn current_def_idx(state: &WalkState) -> Option<usize> {
    state.stack.last().unwrap().def_idx
}
/// Marks the current definition (or the file, at top level) with an effect.
pub(super) fn tag_effect(state: &mut WalkState, apply: impl Fn(&mut EffectSet)) {
    match current_def_idx(state) {
        Some(i) => apply(&mut state.defs[i].effects),
        None => apply(&mut state.module_effects),
    }
}

/// Java has no underscore-privacy convention — visibility is a real
/// modifier keyword. `modifiers` isn't a named field on any declaration
/// (a bare `optional($.modifiers)` in the grammar), so it's found by kind
/// among the node's own children, same treatment `class_heritage` needed
/// in the JS extractor.
pub(super) fn modifiers_of<'a>(node: Node<'a>) -> Option<Node<'a>> {
    node.children(&mut node.walk())
        .find(|c| c.kind() == "modifiers")
}

/// A declaration's visibility from its modifiers (no modifier reads as public).
pub(super) fn visibility_from_modifiers(node: Node, src: &str) -> Visibility {
    let Some(mods) = modifiers_of(node) else {
        return Visibility::Public;
    }; // package-private ~ closest to "internal", but Public is the safer default for display
    let mut cursor = mods.walk();
    for m in mods.children(&mut cursor) {
        match text(m, src) {
            "public" => return Visibility::Public,
            "private" => return Visibility::Private,
            "protected" | "" => {}
            _ => {}
        }
    }
    Visibility::Internal // no access modifier at all: package-private
}

/// Annotations (`@Override`, `@Test(...)`) as `Attr`s — same treatment as
/// Python decorators / JS/TS decorators. Found the same way `modifiers`
/// is: by kind, inside the (also kind-found) `modifiers` node.
pub(super) fn annotation_attrs(node: Node, src: &str) -> Vec<crate::graph::Attr> {
    let Some(mods) = modifiers_of(node) else {
        return Vec::new();
    };
    let mut cursor = mods.walk();
    mods.children(&mut cursor)
        .filter(|c| c.kind() == "annotation" || c.kind() == "marker_annotation")
        .filter_map(|a| {
            a.child_by_field_name("name").map(|n| crate::graph::Attr {
                name: text(n, src).to_string(),
                type_only: false,
            })
        })
        .collect()
}

/// A dotted chain for a *type* reference (`extends`/`implements`/`new
/// Foo()`'s type) — Java's type grammar has no field wrapping the parts of
/// `scoped_type_identifier`/`generic_type`, so this walks by position, not
/// by field name.
pub(super) fn type_chain(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "type_identifier" => Some(vec![text(node, src).to_string()]),
        "scoped_type_identifier" => {
            let mut cursor = node.walk();
            let parts: Vec<Node> = node
                .named_children(&mut cursor)
                .filter(|c| c.kind() != "annotation" && c.kind() != "marker_annotation")
                .collect();
            let (base, last) = (*parts.first()?, *parts.last()?);
            let mut chain = type_chain(base, src)?;
            chain.push(text(last, src).to_string());
            Some(chain)
        }
        "generic_type" => type_chain(node.named_child(0)?, src),
        _ => None,
    }
}

/// A dotted chain for an *expression* (a `method_invocation`'s receiver,
/// `field_access`) — deliberately separate from `type_chain`: Java's
/// expression and type grammars use different node kinds for what's
/// conceptually the same "dotted path" shape.
pub(super) fn expr_chain(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" => Some(vec![text(node, src).to_string()]),
        "this" => Some(vec!["this".to_string()]),
        "field_access" => {
            let obj = node.child_by_field_name("object")?;
            let field = node.child_by_field_name("field")?;
            let mut chain = expr_chain(obj, src)?;
            chain.push(text(field, src).to_string());
            Some(chain)
        }
        _ => None, // a chained call's receiver (`a.b().c()`), array access, etc.: dynamic
    }
}

/// Walks every child of a node.
pub(super) fn walk_children(node: Node, state: &mut WalkState) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_node(child, state);
    }
}

/// Dispatches one node to its handler by kind, else walks into it.
pub(super) fn walk_node(node: Node, state: &mut WalkState) {
    match node.kind() {
        "class_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "record_declaration" => {
            handle_class_like(node, state);
        }
        "method_declaration" | "constructor_declaration" | "compact_constructor_declaration" => {
            handle_method(node, state)
        }
        "field_declaration" => handle_field(node, state),
        "import_declaration" => handle_import_declaration(node, state),
        "method_invocation" => {
            handle_method_invocation(node, state);
            walk_children(node, state);
        }
        "object_creation_expression" => {
            handle_object_creation(node, state);
            walk_children(node, state);
        }
        _ => walk_children(node, state),
    }
}
