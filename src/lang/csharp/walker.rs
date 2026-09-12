//! Shared walker state, node-reading helpers, and the single dispatch
//! point (`walk_node`) — see `python/walker.rs`/`javascript/walker.rs` for
//! the pattern this repeats. C#'s grammar is the cleanest of the three:
//! `invocation_expression`, `member_access_expression`, and `qualified_name`
//! all use real field names (`function`/`arguments`, `expression`/`name`,
//! `qualifier`/`name`), so a single `dotted_chain` covers both expressions
//! and type references — Java needed two because its type grammar has no
//! field wrapping.

use tree_sitter::{Node, Tree};

use crate::graph::{Attr, EffectSet, Span, SymbolKind, Visibility};
use crate::lang::{Definition, RawImport, RawRef};

use super::definitions::{handle_field, handle_property, handle_type_declaration};
use super::imports::handle_using_directive;
use super::refs::{handle_invocation, handle_object_creation};

pub(super) struct Frame {
    pub(super) chain: String,
    pub(super) def_idx: Option<usize>, // None = top level (outside any type)
}

pub(super) struct WalkState<'a> {
    pub(super) src: &'a str,
    pub(super) file: &'a str,
    pub(super) defs: Vec<Definition>,
    pub(super) imports: Vec<RawImport>,
    pub(super) refs: Vec<RawRef>,
    pub(super) stack: Vec<Frame>,
    pub(super) module_effects: EffectSet,
}

pub(super) struct WalkResult {
    pub(super) defs: Vec<Definition>,
    pub(super) imports: Vec<RawImport>,
    pub(super) refs: Vec<RawRef>,
}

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

pub(super) fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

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

pub(super) fn current_chain(state: &WalkState) -> String {
    state.stack.last().unwrap().chain.clone()
}
pub(super) fn current_def_idx(state: &WalkState) -> Option<usize> {
    state.stack.last().unwrap().def_idx
}
pub(super) fn tag_effect(state: &mut WalkState, apply: impl Fn(&mut EffectSet)) {
    match current_def_idx(state) {
        Some(i) => apply(&mut state.defs[i].effects),
        None => apply(&mut state.module_effects),
    }
}

/// `modifier` and attribute lists are both *repeated direct children* of a
/// declaration node (`repeat($.modifier)`, `repeat($._attribute_list)`) —
/// no wrapping container the way Java groups modifiers into one
/// `modifiers` node. So both are found the same simple way: filter this
/// node's own children by kind.
pub(super) fn has_modifier(node: Node, src: &str, keyword: &str) -> bool {
    node.children(&mut node.walk())
        .any(|c| c.kind() == "modifier" && text(c, src) == keyword)
}

pub(super) fn visibility_of(node: Node, src: &str) -> Visibility {
    if has_modifier(node, src, "public") {
        Visibility::Public
    } else if has_modifier(node, src, "private") {
        Visibility::Private
    } else if has_modifier(node, src, "protected") {
        Visibility::Public // closest fit: still reachable outside the file
    } else {
        Visibility::Internal // C# default when no access modifier is written
    }
}

pub(super) fn annotation_attrs(node: Node, src: &str) -> Vec<Attr> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|c| c.kind() == "attribute_list")
        .flat_map(|list| {
            let mut c2 = list.walk();
            list.named_children(&mut c2)
                .filter(|c| c.kind() == "attribute")
                .collect::<Vec<_>>()
        })
        .filter_map(|a| {
            a.child_by_field_name("name").map(|n| Attr {
                name: text(n, src).to_string(),
                type_only: false,
            })
        })
        .collect()
}

/// A dotted chain for *either* a type reference (`qualified_name`, used in
/// `base_list`/`using`/`new`) or an expression (`member_access_expression`,
/// used in calls) — both use real field names in this grammar, unlike
/// Java's type grammar, so one function covers both roles.
pub(super) fn dotted_chain(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" | "this" => Some(vec![text(node, src).to_string()]),
        "generic_name" => dotted_chain(node.named_child(0)?, src), // drop <TypeArgs>
        "qualified_name" => {
            let qualifier = node.child_by_field_name("qualifier")?;
            let name = node.child_by_field_name("name")?;
            let mut chain = dotted_chain(qualifier, src)?;
            chain.push(text(name, src).to_string());
            Some(chain)
        }
        "member_access_expression" => {
            let expr = node.child_by_field_name("expression")?;
            let name = node.child_by_field_name("name")?;
            let mut chain = dotted_chain(expr, src)?;
            chain.push(text(name, src).to_string());
            Some(chain)
        }
        _ => None,
    }
}

pub(super) fn walk_children(node: Node, state: &mut WalkState) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_node(child, state);
    }
}

pub(super) fn walk_node(node: Node, state: &mut WalkState) {
    match node.kind() {
        "class_declaration"
        | "struct_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "record_declaration" => {
            handle_type_declaration(node, state);
        }
        "method_declaration" | "constructor_declaration" => {
            super::definitions::handle_method(node, state)
        }
        "field_declaration" => handle_field(node, state),
        "property_declaration" => handle_property(node, state),
        "using_directive" => handle_using_directive(node, state),
        "invocation_expression" => {
            handle_invocation(node, state);
            walk_children(node, state);
        }
        "object_creation_expression" | "implicit_object_creation_expression" => {
            handle_object_creation(node, state);
            walk_children(node, state);
        }
        _ => walk_children(node, state),
    }
}
