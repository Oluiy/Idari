//! Reading a call's receiver by its declared type, as `csharp/receivers.rs`
//! does: Spring services are called through injected fields
//! (`gateway.charge(...)` with `private final PaymentGateway gateway`), and
//! the field's declared type says where the call goes.
//!
//! Each scope records the names it declares with their types (a class's
//! fields, a method's parameters: `walker::Frame::types`). A call whose
//! receiver is one of them is rewritten to start with the type
//! (`PaymentGateway.charge`), which the resolver's type-member tier looks
//! up. Local variables (`var x = ...`) aren't typed: that needs inference.

use tree_sitter::Node;

use super::walker::{text, WalkState};

/// The class name of a declared type: `Repo` for `Repo`, `List<Repo>`
/// (-> `List`) or `data.Repo`. `None` for primitives and arrays, which have
/// no project methods.
fn type_name(node: Node, src: &str) -> Option<String> {
    match node.kind() {
        "type_identifier" => Some(text(node, src).to_string()),
        "scoped_type_identifier" => Some(text(node, src).rsplit('.').next()?.to_string()),
        "generic_type" => type_name(node.named_child(0)?, src),
        _ => None, // integral_type, boolean_type, array_type, void_type, …
    }
}

/// `(name, type)` for each parameter of a method or constructor.
pub(super) fn parameter_types(params: Node, src: &str) -> Vec<(String, String)> {
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .filter(|p| p.kind() == "formal_parameter")
        .filter_map(|p| {
            let name = text(p.child_by_field_name("name")?, src).to_string();
            Some((name, type_name(p.child_by_field_name("type")?, src)?))
        })
        .collect()
}

/// `(name, type)` for each field declared directly in a class body.
pub(super) fn field_types(body: Node, src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for field in body
        .named_children(&mut cursor)
        .filter(|m| m.kind() == "field_declaration")
    {
        let Some(ty) = field
            .child_by_field_name("type")
            .and_then(|t| type_name(t, src))
        else {
            continue;
        };
        let mut c = field.walk();
        for var in field.children_by_field_name("declarator", &mut c) {
            if let Some(name) = var.child_by_field_name("name") {
                out.push((text(name, src).to_string(), ty.clone()));
            }
        }
    }
    out
}

/// `gateway.charge` / `this.gateway.charge` -> `PaymentGateway.charge` when
/// `gateway` is a declared field or parameter in scope; else unchanged.
pub(super) fn typed_chain(chain: Vec<String>, state: &WalkState) -> Vec<String> {
    let skip = usize::from(chain.first().is_some_and(|h| h == "this"));
    if chain.len() < skip + 2 {
        return chain;
    }
    let head = &chain[skip];
    let declared = state
        .stack
        .iter()
        .rev()
        .find_map(|f| f.types.iter().find(|(n, _)| n == head).map(|(_, t)| t));
    match declared {
        Some(ty) => std::iter::once(ty.clone())
            .chain(chain[skip + 1..].iter().cloned())
            .collect(),
        None => chain,
    }
}
