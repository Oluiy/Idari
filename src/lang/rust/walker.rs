//! Shared walker state, node helpers, and the single dispatch point.

use tree_sitter::{Node, Tree};

use crate::graph::{EffectSet, Span, SymbolKind, Visibility};
use crate::lang::{Definition, RawImport, RawRef};

use super::definitions::{
    handle_const, handle_enum, handle_function, handle_impl, handle_mod, handle_struct,
    handle_trait, handle_type_alias,
};
use super::imports::handle_use_declaration;
use super::refs::{handle_call, handle_struct_literal};

/// One scope being walked (file, type or function): its chain and definition.
pub(super) struct Frame {
    pub(super) chain: String,
    pub(super) def_idx: Option<usize>,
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
    /// True while walking an `impl`/`trait` body — the one thing that
    /// decides whether an `fn` is a `Function` or a `Method`, since Rust
    /// uses the identical `function_item` node for both.
    pub(super) in_type_body: bool,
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
        }],
        module_effects: EffectSet::default(),
        in_type_body: false,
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

/// Rust visibility is an explicit modifier, so this is exact rather than a
/// naming convention: anything without `pub` is private to its module.
/// `pub(crate)`/`pub(super)` are narrower than fully public, which maps
/// onto `Internal` — the same distinction Java's package-private gets.
pub(super) fn visibility_of(node: Node, src: &str) -> Visibility {
    let vis = node
        .children(&mut node.walk())
        .find(|c| c.kind() == "visibility_modifier");
    match vis {
        None => Visibility::Private,
        Some(v) => {
            let t = text(v, src);
            if t == "pub" {
                Visibility::Public
            } else {
                Visibility::Internal // pub(crate), pub(super), pub(in …)
            }
        }
    }
}

/// Dotted chain for a call target. Rust reaches names three different
/// ways — `a::b` (`scoped_identifier`), `a.b` (`field_expression`), and a
/// bare `a` — so all three collapse into one chain here.
pub(super) fn expr_chain(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" | "type_identifier" | "field_identifier" => {
            Some(vec![text(node, src).to_string()])
        }
        // Path roots are their own node kinds, not identifiers. Missing one
        // silently drops every `crate::a::f()` call as if it were dynamic.
        "self" | "crate" | "super" => Some(vec![node.kind().to_string()]),
        "scoped_identifier" | "scoped_type_identifier" => {
            let name = node.child_by_field_name("name")?;
            match node.child_by_field_name("path") {
                Some(path) => {
                    let mut chain = expr_chain(path, src)?;
                    chain.push(text(name, src).to_string());
                    Some(chain)
                }
                // A leading `::` (`::std::mem::swap`) has no path child.
                None => Some(vec![text(name, src).to_string()]),
            }
        }
        "field_expression" => {
            let value = node.child_by_field_name("value")?;
            let field = node.child_by_field_name("field")?;
            let mut chain = expr_chain(value, src)?;
            chain.push(text(field, src).to_string());
            Some(chain)
        }
        "generic_function" => expr_chain(node.child_by_field_name("function")?, src),
        _ => None, // closure call, index expression, macro, …: dynamic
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
        "function_item" | "function_signature_item" => handle_function(node, state),
        "struct_item" | "union_item" => handle_struct(node, state),
        "enum_item" => handle_enum(node, state),
        "trait_item" => handle_trait(node, state),
        "impl_item" => handle_impl(node, state),
        "mod_item" => handle_mod(node, state),
        "type_item" => handle_type_alias(node, state),
        "const_item" | "static_item" => handle_const(node, state),
        "use_declaration" => handle_use_declaration(node, state),
        "call_expression" => {
            handle_call(node, state);
            walk_children(node, state);
        }
        "struct_expression" => {
            handle_struct_literal(node, state);
            walk_children(node, state);
        }
        _ => walk_children(node, state),
    }
}
