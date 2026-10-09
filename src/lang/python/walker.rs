//! Shared walker state and the small node-reading helpers every handler in
//! `definitions.rs`/`imports.rs`/`refs.rs` builds on, plus `walk_node`, the
//! single dispatch point that routes each syntax node to its handler.
//! Keeping the dispatcher here (rather than in `mod.rs`) is what lets those
//! three files stay pure "one node kind in, one `Definition`/`RawImport`/
//! `RawRef` out" — none of them need to know how they're reached.

use tree_sitter::{Node, Tree};

use crate::graph::{Attr, EffectSet, Span, SymbolKind, Visibility};
use crate::lang::{Definition, RawImport, RawRef};

use super::definitions::{decorator_attrs, handle_assignment, handle_class, handle_function};
use super::imports::{handle_import_from, handle_import_statement};
use super::refs::handle_call;

/// One scope being walked (file, type or function): its chain and definition.
pub(super) struct Frame {
    pub(super) chain: String,
    pub(super) is_class: bool,
    pub(super) def_idx: Option<usize>, // None = module level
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
    pub(super) module_doc: Option<String>,
    pub(super) dunder_all: Option<Vec<String>>,
    pub(super) type_only_depth: u32,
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
            is_class: false,
            def_idx: None,
        }],
        module_effects: EffectSet::default(),
        module_doc: None,
        dunder_all: None,
        type_only_depth: 0,
    };

    let root = tree.root_node();
    state.module_doc = docstring_of(root, src);
    walk_children(root, &mut state);

    let mut attrs = Vec::new();
    if let Some(names) = &state.dunder_all {
        for n in names {
            attrs.push(Attr {
                name: format!("__all__::{n}"),
                type_only: false,
            });
        }
    }
    let module_name = file.rsplit('/').next().unwrap_or(file).to_string();
    state.defs.push(Definition {
        name: module_name,
        kind: SymbolKind::Module,
        container: String::new(),
        arity: None,
        param_hash: None,
        span: span_of(root, file),
        signature: None,
        doc: state.module_doc.clone(),
        attrs,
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
    let start = node.start_position();
    let end = node.end_position();
    Span {
        file: file.to_string(),
        start_line: start.row as u32 + 1,
        start_col: start.column as u32,
        end_line: end.row as u32 + 1,
        end_col: end.column as u32,
    }
}

/// The chain of the innermost open scope (`Type.method`).
pub(super) fn current_chain(state: &WalkState) -> String {
    state.stack.last().unwrap().chain.clone()
}
/// Whether the innermost open scope is a class body.
pub(super) fn current_is_class(state: &WalkState) -> bool {
    state.stack.last().unwrap().is_class
}
/// Whether the innermost open scope is a function body.
pub(super) fn current_is_function(state: &WalkState) -> bool {
    let f = state.stack.last().unwrap();
    !f.is_class && f.def_idx.is_some()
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

/// Private when named `_x` (dunders like `__init__` are public), else public.
pub(super) fn visibility_of(name: &str) -> Visibility {
    if name.starts_with("__") && name.ends_with("__") && name.len() > 4 {
        Visibility::Public
    } else if name.starts_with('_') {
        Visibility::Private
    } else {
        Visibility::Public
    }
}

/// The docstring at the start of a module, class or function body.
pub(super) fn docstring_of(scope: Node, src: &str) -> Option<String> {
    // `scope` is a function/class body ("block") or the module root.
    let mut cursor = scope.walk();
    let first = scope.children(&mut cursor).find(|c| c.is_named())?;
    if first.kind() != "expression_statement" {
        return None;
    }
    let mut c2 = first.walk();
    let string_node = first.children(&mut c2).find(|c| c.kind() == "string")?;
    let raw = text(string_node, src);
    let trimmed = raw
        .trim_start_matches("\"\"\"")
        .trim_end_matches("\"\"\"")
        .trim_start_matches("'''")
        .trim_end_matches("'''")
        .trim_start_matches('"')
        .trim_end_matches('"')
        .trim_start_matches('\'')
        .trim_end_matches('\'')
        .trim();
    Some(trimmed.chars().take(500).collect())
}

/// A list or tuple of string literals (`__all__ = ["a", "b"]`), if that's what it is.
pub(super) fn parse_string_list(node: Node, src: &str) -> Option<Vec<String>> {
    if node.kind() != "list" && node.kind() != "tuple" {
        return None;
    }
    let mut cursor = node.walk();
    let names = node
        .children(&mut cursor)
        .filter(|c| c.kind() == "string")
        .map(|c| {
            text(c, src)
                .trim_matches(|ch| ch == '"' || ch == '\'')
                .to_string()
        })
        .collect();
    Some(names)
}

/// A statically-known dotted chain for a call target or base-class
/// expression. `None` means dynamic dispatch (call result, subscript,
/// lambda, ...) — the caller marks the resulting `RawRef` unresolvable.
pub(super) fn dotted_chain(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" => Some(vec![text(node, src).to_string()]),
        "attribute" => {
            let obj = node.child_by_field_name("object")?;
            let attr = node.child_by_field_name("attribute")?;
            let mut base = dotted_chain(obj, src)?;
            base.push(text(attr, src).to_string());
            Some(base)
        }
        _ => None,
    }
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
        "decorated_definition" => {
            let attrs = decorator_attrs(node, state);
            if let Some(def_node) = node.child_by_field_name("definition") {
                match def_node.kind() {
                    "function_definition" => handle_function(def_node, attrs, state),
                    "class_definition" => handle_class(def_node, attrs, state),
                    _ => {}
                }
            }
        }
        "function_definition" => handle_function(node, Vec::new(), state),
        "class_definition" => handle_class(node, Vec::new(), state),
        "import_statement" => handle_import_statement(node, state),
        "import_from_statement" => handle_import_from(node, state),
        "assignment" => handle_assignment(node, state),
        "call" => {
            handle_call(node, state);
            // still descend into the call's own subtrees for nested refs
            walk_children(node, state);
        }
        "global_statement" => {
            let mut cursor = node.walk();
            if node.children(&mut cursor).any(|c| c.kind() == "identifier") {
                tag_effect(state, |e| e.global_mut = true);
            }
        }
        "if_statement" => {
            let is_type_checking = node
                .child_by_field_name("condition")
                .map(|c| text(c, state.src).contains("TYPE_CHECKING"))
                .unwrap_or(false);
            if is_type_checking {
                state.type_only_depth += 1;
            }
            walk_children(node, state);
            if is_type_checking {
                state.type_only_depth -= 1;
            }
        }
        _ => walk_children(node, state),
    }
}
