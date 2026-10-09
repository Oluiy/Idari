//! Shared walker state and the small node-reading helpers every handler in
//! `definitions.rs`/`imports.rs`/`refs.rs` builds on, plus `walk_node`, the
//! single dispatch point that routes each syntax node to its handler.
//! Keeping the dispatcher here (rather than in `mod.rs`) is what lets those
//! three files stay pure "one node kind in, one `Definition`/`RawImport`/
//! `RawRef` out" — none of them need to know how they're reached.

use tree_sitter::{Node, Tree};

use crate::graph::{EffectSet, Span, SymbolKind, Visibility};
use crate::lang::{Definition, RawImport, RawRef};

use super::definitions::{
    handle_class, handle_enum, handle_function, handle_interface, handle_type_alias,
};
use super::exports::handle_export;
use super::imports::handle_import;
use super::refs::{handle_call, handle_jsx, handle_new};
use super::variables::handle_variable_decl;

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
    /// How many anonymous function bodies (callbacks, arrows, object
    /// methods) enclose the current node. Anything declared inside one is a
    /// local, even at the top level of the file: `describe(() => { const
    /// lines = ... })` must not produce a top-level `lines`.
    pub(super) fn_depth: usize,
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
        fn_depth: 0,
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

/// Private when named `_x` or `#x`, else public.
pub(super) fn visibility_of(name: &str) -> Visibility {
    if name.starts_with('_') || name.starts_with('#') {
        Visibility::Private
    } else {
        Visibility::Public
    }
}

/// Dotted chain for a call target / class heritage / JSX tag. `None` means
/// dynamic (computed member, call result, etc.) — the caller marks the
/// resulting `RawRef` unresolvable, same contract as Python's.
pub(super) fn dotted_chain(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" | "property_identifier" | "type_identifier" | "this" => {
            Some(vec![text(node, src).to_string()])
        }
        "member_expression" => {
            let obj = node.child_by_field_name("object")?;
            let prop = node.child_by_field_name("property")?;
            let mut base = dotted_chain(obj, src)?;
            base.push(text(prop, src).to_string());
            Some(base)
        }
        "nested_type_identifier" => {
            let module = node.child_by_field_name("module")?;
            let name = node.child_by_field_name("name")?;
            let mut base = dotted_chain(module, src)?;
            base.push(text(name, src).to_string());
            Some(base)
        }
        _ => None,
    }
}

/// Walks a function body, tracking depth so its locals aren't recorded as symbols.
fn walk_function_body(node: Node, state: &mut WalkState) {
    state.fn_depth += 1;
    walk_children(node, state);
    state.fn_depth -= 1;
}

/// Walks every child of a node.
pub(super) fn walk_children(node: Node, state: &mut WalkState) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_node(child, state);
    }
}

/// The single dispatch point from a raw syntax node to its handler —
/// everything in `definitions.rs`/`imports.rs`/`refs.rs` is reached only
/// from here or from each other, never by re-implementing this match.
pub(super) fn walk_node(node: Node, state: &mut WalkState) {
    match node.kind() {
        "function_declaration" | "generator_function_declaration" => {
            handle_function(node, Vec::new(), state);
        }
        "class_declaration" => {
            handle_class(node, Vec::new(), state);
        }
        "interface_declaration" => handle_interface(node, state),
        "enum_declaration" => handle_enum(node, state),
        "type_alias_declaration" => handle_type_alias(node, state),
        "import_statement" => handle_import(node, state),
        "export_statement" => handle_export(node, state),
        "lexical_declaration" | "variable_declaration" => handle_variable_decl(node, state),
        "call_expression" => {
            handle_call(node, state);
            walk_children(node, state);
        }
        "new_expression" => {
            handle_new(node, state);
            walk_children(node, state);
        }
        "jsx_opening_element" | "jsx_self_closing_element" => {
            handle_jsx(node, state);
            walk_children(node, state);
        }
        // Anonymous function bodies: callbacks, arrows, and methods written
        // inside an object literal (class methods are handled elsewhere).
        "arrow_function" | "function_expression" | "generator_function" => {
            walk_function_body(node, state)
        }
        "method_definition" if node.parent().is_some_and(|p| p.kind() == "object") => {
            walk_function_body(node, state)
        }
        _ => walk_children(node, state),
    }
}
