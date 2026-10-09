//! Definition-producing handlers: functions, methods (attributed to their
//! receiver type), type declarations (struct/interface/alias), and
//! const/var blocks.

use tree_sitter::Node;

use crate::graph::{Attr, EffectSet, SymbolKind};
use crate::lang::Definition;

use super::walker::{
    current_chain, span_of, text, visibility_of, walk_children, walk_node, Frame, WalkState,
};

/// Adds one definition to the walk's results.
fn push_def(
    state: &mut WalkState,
    name: String,
    kind: SymbolKind,
    container: String,
    node: Node,
    signature: Option<String>,
) -> usize {
    state.defs.push(Definition {
        name: name.clone(),
        kind,
        container,
        arity: None,
        param_hash: None,
        span: span_of(node, state.file),
        signature,
        doc: None,
        attrs: Vec::new(),
        visibility: visibility_of(&name),
        effects: EffectSet::default(),
    });
    state.defs.len() - 1
}

/// Records a top-level `func`, then walks its body.
pub(super) fn handle_function(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    let container = current_chain(state);
    let signature = node
        .child_by_field_name("parameters")
        .map(|p| format!("{name}{}", text(p, state.src)));

    let idx = push_def(
        state,
        name.clone(),
        SymbolKind::Function,
        container.clone(),
        node,
        signature,
    );
    let new_chain = if container.is_empty() {
        name
    } else {
        format!("{container}.{name}")
    };
    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
    });
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.stack.pop();
}

/// `func (s *Server) Handle()` — Go attaches a method to a type through a
/// *receiver*, not by nesting it inside the type's body the way Java/C#
/// do. So the receiver's type name has to be dug out and used as the
/// container, or every method in a Go package would look like a free
/// function sitting at package level.
fn receiver_type_name(node: Node, src: &str) -> Option<String> {
    let receiver = node.child_by_field_name("receiver")?;
    // The receiver is a parameter_list like `(s *Server)` or `(s Server)`;
    // the type identifier is the same either way, just possibly behind a
    // pointer_type — so look for it by kind anywhere inside rather than
    // hard-coding one of the two shapes.
    fn find_type_ident<'a>(n: Node<'a>, src: &str, out: &mut Option<String>) {
        if n.kind() == "type_identifier" {
            *out = Some(n.utf8_text(src.as_bytes()).unwrap_or("").to_string());
            return;
        }
        let mut cursor = n.walk();
        for child in n.children(&mut cursor) {
            if out.is_none() {
                find_type_ident(child, src, out);
            }
        }
    }
    let mut out = None;
    find_type_ident(receiver, src, &mut out);
    out
}

/// Records a method (`func (s *Store) Get()`) under its receiver type, then walks its body.
pub(super) fn handle_method(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, state.src).to_string();
    // Methods live under their receiver type, so a Go package's methods
    // group the same way a class's methods do in every other language.
    let container = receiver_type_name(node, state.src).unwrap_or_default();
    let signature = node
        .child_by_field_name("parameters")
        .map(|p| format!("{name}{}", text(p, state.src)));

    let idx = push_def(
        state,
        name.clone(),
        SymbolKind::Method,
        container.clone(),
        node,
        signature,
    );
    let new_chain = if container.is_empty() {
        name
    } else {
        format!("{container}.{name}")
    };
    state.stack.push(Frame {
        chain: new_chain,
        def_idx: Some(idx),
    });
    let outer_receiver = state.receiver.replace(receiver_var_name(node, state.src));
    if let Some(body) = node.child_by_field_name("body") {
        walk_children(body, state);
    }
    state.receiver = outer_receiver;
    state.stack.pop();
}

/// `s` in `func (s *Store) Save()`. Empty when the receiver is unnamed
/// (`func (*Store) Save()`), which then matches no call.
fn receiver_var_name(node: Node, src: &str) -> String {
    node.child_by_field_name("receiver")
        .and_then(|list| list.named_child(0))
        .and_then(|param| param.child_by_field_name("name"))
        .map(|n| text(n, src).to_string())
        .unwrap_or_default()
}

/// `type X struct {…}` / `type X interface {…}` / `type X = Y`. One
/// `type (…)` block can declare several, so this iterates specs rather
/// than assuming one.
pub(super) fn handle_type_decl(node: Node, state: &mut WalkState) {
    let container = current_chain(state);
    let mut cursor = node.walk();
    for spec in node
        .children(&mut cursor)
        .filter(|c| c.kind() == "type_spec" || c.kind() == "type_alias")
    {
        let Some(name_node) = spec.child_by_field_name("name") else {
            continue;
        };
        let name = text(name_node, state.src).to_string();
        let underlying = spec.child_by_field_name("type");
        let kind = match underlying.map(|t| t.kind()) {
            Some("interface_type") => SymbolKind::Interface,
            Some("struct_type") => SymbolKind::Class,
            _ if spec.kind() == "type_alias" => SymbolKind::TypeAlias,
            // A defined type over a primitive (`type UserID int64`) is
            // closest to a type alias for Idari's purposes — it's a named
            // type, not a struct with members to explore.
            _ => SymbolKind::TypeAlias,
        };
        let label = match kind {
            SymbolKind::Interface => "interface",
            SymbolKind::Class => "struct",
            _ => "type",
        };
        push_def(
            state,
            name.clone(),
            kind,
            container.clone(),
            spec,
            Some(format!("{label} {name}")),
        );
        if let (SymbolKind::Interface, Some(body), true) = (kind, underlying, container.is_empty())
        {
            push_interface_methods(body, &name, state);
        }
    }
}

/// An interface's method set, as `Method`s owned by the interface, the
/// same shape Java/C#/TS interface methods already have. Go types satisfy
/// interfaces implicitly, so this method set is the only evidence
/// `query::patterns` has for which types implement it. Tagged `abstract`
/// so a declaration, which nothing calls directly, isn't reported as dead
/// code.
fn push_interface_methods(body: Node, interface: &str, state: &mut WalkState) {
    let mut cursor = body.walk();
    for elem in body
        .named_children(&mut cursor)
        .filter(|c| matches!(c.kind(), "method_elem" | "method_spec"))
    {
        let Some(name_node) = elem.child_by_field_name("name") else {
            continue;
        };
        let name = text(name_node, state.src).to_string();
        let signature = Some(text(elem, state.src).to_string());
        let idx = push_def(
            state,
            name,
            SymbolKind::Method,
            interface.to_string(),
            elem,
            signature,
        );
        state.defs[idx].attrs.push(Attr {
            name: "abstract".to_string(),
            type_only: false,
        });
    }
}

/// `const`/`var` blocks: one spec can name several identifiers
/// (`var a, b = 1, 2`), and a block can hold many specs — both loops are
/// needed, not just the outer one.
pub(super) fn handle_const_or_var(node: Node, state: &mut WalkState) {
    let container = current_chain(state);
    // Package-level only: locals inside a function body would bury the
    // real API surface in noise, the same call every other language
    // module makes.
    let at_package_level = container.is_empty();

    let mut cursor = node.walk();
    for spec in node
        .children(&mut cursor)
        .filter(|c| c.kind() == "const_spec" || c.kind() == "var_spec")
    {
        let mut first_def = None;
        if at_package_level {
            let mut name_cursor = spec.walk();
            for name_node in spec.children_by_field_name("name", &mut name_cursor) {
                let name = text(name_node, state.src).to_string();
                let idx = push_def(
                    state,
                    name.clone(),
                    SymbolKind::Const,
                    container.clone(),
                    spec,
                    None,
                );
                first_def.get_or_insert((name, idx));
            }
        }
        // Initializers can contain calls worth recording either way. At
        // package level they're walked as the variable's own scope, so
        // `var Default = &Config{}` is `Default` constructing a Config
        // (Singleton evidence), not the whole package doing it.
        if let Some(value) = spec.child_by_field_name("value") {
            if let Some((name, idx)) = first_def {
                state.stack.push(Frame {
                    chain: name,
                    def_idx: Some(idx),
                });
                walk_node(value, state);
                state.stack.pop();
            } else {
                walk_node(value, state);
            }
        }
    }
}
