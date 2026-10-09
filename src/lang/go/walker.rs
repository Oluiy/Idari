//! Shared walker state, node helpers, and the single dispatch point —
//! same shape as every other language module (see `python/walker.rs` for
//! the pattern this repeats).

use tree_sitter::{Node, Tree};

use crate::graph::{EffectSet, Span, SymbolKind, Visibility};
use crate::lang::{Definition, RawImport, RawRef};

use super::definitions::{handle_const_or_var, handle_function, handle_method, handle_type_decl};
use super::imports::handle_import_declaration;
use super::refs::{handle_call, handle_composite_literal};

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
    /// The enclosing method's receiver variable (`s` in `func (s *Store)`).
    /// Calls through it are calls on the method's own type, recorded as
    /// `self.x()` so resolution can trust them the way it trusts Python's
    /// `self` or JS's `this`.
    pub(super) receiver: Option<String>,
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
        receiver: None,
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

/// Go has no `public`/`private` keyword — an identifier is exported if and
/// only if it starts with an uppercase letter. That's a language rule, not
/// a convention, so it maps cleanly onto `Visibility` with no guessing.
pub(super) fn visibility_of(name: &str) -> Visibility {
    match name.chars().next() {
        Some(c) if c.is_uppercase() => Visibility::Public,
        _ => Visibility::Private,
    }
}

/// Dotted chain for a call target. Go's `a.b.c()` nests
/// `selector_expression`s, each with `operand`/`field` fields — unlike the
/// flat attribute chains in Python or the `member_expression` shape in JS,
/// so this walks Go's own node kinds rather than reusing another
/// language's helper.
pub(super) fn expr_chain(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" | "type_identifier" | "field_identifier" | "package_identifier" => {
            Some(vec![text(node, src).to_string()])
        }
        // `pkg.T` in type position (a composite literal's type).
        "qualified_type" => Some(vec![
            text(node.child_by_field_name("package")?, src).to_string(),
            text(node.child_by_field_name("name")?, src).to_string(),
        ]),
        "selector_expression" => {
            let operand = node.child_by_field_name("operand")?;
            let field = node.child_by_field_name("field")?;
            let mut chain = expr_chain(operand, src)?;
            chain.push(text(field, src).to_string());
            Some(chain)
        }
        _ => None, // index expression, call result, type assertion, …: dynamic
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
        "function_declaration" => handle_function(node, state),
        "method_declaration" => handle_method(node, state),
        "type_declaration" => handle_type_decl(node, state),
        "const_declaration" | "var_declaration" => handle_const_or_var(node, state),
        "import_declaration" => handle_import_declaration(node, state),
        "call_expression" => {
            handle_call(node, state);
            walk_children(node, state);
        }
        "composite_literal" => {
            handle_composite_literal(node, state);
            walk_children(node, state);
        }
        _ => walk_children(node, state),
    }
}
