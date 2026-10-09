//! Reading a call's receiver by its declared type: in ASP.NET code almost
//! every service is called through an injected field
//! (`_paymentAccountService.GetBalance(...)`), and the field's declared type
//! (`IPaymentAccountService`) says where the call goes. Without this those
//! calls had no target, and `explain` showed "callers (0)" for real
//! business logic.
//!
//! The walker records each scope's declared names (`walker::Frame::types`):
//! a type's fields, properties and primary-constructor parameters, and a
//! method's parameters. A call whose receiver is one of those names is
//! rewritten to start with the type's name (`IPaymentAccountService.
//! GetBalance`), which the resolver's type-member tier then looks up
//! (`index::tiers::tier_type_member`). Local variables (`var x = ...`)
//! aren't typed: that needs inference.

use tree_sitter::Node;

use super::walker::{dotted_chain, text, WalkState};

/// The simple name of a declared type: `IRepo` for `IRepo`, `IRepo?`,
/// `ILogger<IRepo>` (-> `ILogger`) or `Data.IRepo`. `None` for built-in
/// types (`int`, `string`) and arrays, which have no project methods.
fn type_name(node: Node, src: &str) -> Option<String> {
    match node.kind() {
        "nullable_type" => type_name(node.named_child(0)?, src),
        "predefined_type" | "array_type" => None,
        _ => dotted_chain(node, src)?.pop(),
    }
}

/// `(name, type)` for each `parameter` in a `parameter_list`.
pub(super) fn parameter_types(list: Node, src: &str) -> Vec<(String, String)> {
    let mut cursor = list.walk();
    list.named_children(&mut cursor)
        .filter(|p| p.kind() == "parameter")
        .filter_map(|p| {
            let name = text(p.child_by_field_name("name")?, src).to_string();
            Some((name, type_name(p.child_by_field_name("type")?, src)?))
        })
        .collect()
}

/// C# 12 primary constructor: `class Svc(IRepo repo) { ... }`.
pub(super) fn primary_constructor_types(type_decl: Node, src: &str) -> Vec<(String, String)> {
    let mut cursor = type_decl.walk();
    let list = type_decl
        .children(&mut cursor)
        .find(|c| c.kind() == "parameter_list");
    list.map(|l| parameter_types(l, src)).unwrap_or_default()
}

/// Fields and properties declared directly in a type body.
pub(super) fn member_types(body: Node, src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "property_declaration" => {
                let name = member.child_by_field_name("name");
                let ty = member
                    .child_by_field_name("type")
                    .and_then(|t| type_name(t, src));
                if let (Some(name), Some(ty)) = (name, ty) {
                    out.push((text(name, src).to_string(), ty));
                }
            }
            "field_declaration" => {
                let mut c = member.walk();
                let Some(decl) = member
                    .children(&mut c)
                    .find(|c| c.kind() == "variable_declaration")
                else {
                    continue;
                };
                let Some(ty) = decl
                    .child_by_field_name("type")
                    .and_then(|t| type_name(t, src))
                else {
                    continue;
                };
                let mut c2 = decl.walk();
                for var in decl
                    .children(&mut c2)
                    .filter(|c| c.kind() == "variable_declarator")
                {
                    if let Some(name) = var.child_by_field_name("name") {
                        out.push((text(name, src).to_string(), ty.clone()));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// `Enqueue<IJobService>(s => s.Run())`: a call with one generic type
/// argument and a one-parameter lambda among its arguments. The lambda's
/// parameter is that type (Hangfire, MediatR, `services.AddScoped<T>(sp =>
/// ...)` read the same way).
pub(super) fn lambda_param_types(invocation: Node, src: &str) -> Vec<(String, String)> {
    let Some(func) = invocation.child_by_field_name("function") else {
        return Vec::new();
    };
    let generic = match func.kind() {
        "generic_name" => Some(func),
        "member_access_expression" => func
            .child_by_field_name("name")
            .filter(|n| n.kind() == "generic_name"),
        _ => None,
    };
    let Some(ty) = generic
        .and_then(|g| {
            let mut c = g.walk();
            let args = g
                .named_children(&mut c)
                .find(|n| n.kind() == "type_argument_list")?;
            (args.named_child_count() == 1)
                .then(|| args.named_child(0))
                .flatten()
        })
        .and_then(|t| type_name(t, src))
    else {
        return Vec::new();
    };
    let Some(args) = invocation.child_by_field_name("arguments") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cursor = args.walk();
    for arg in args.named_children(&mut cursor) {
        let Some(lambda) = arg
            .named_child(0)
            .filter(|l| l.kind() == "lambda_expression")
        else {
            continue;
        };
        // `s => ...` (implicit parameter) or `(s) => ...` (one-parameter list).
        let param = lambda
            .child_by_field_name("parameters")
            .and_then(|p| match p.kind() {
                "implicit_parameter" | "identifier" => Some(p),
                "parameter_list" if p.named_child_count() == 1 => {
                    p.named_child(0).and_then(|x| x.child_by_field_name("name"))
                }
                _ => None,
            });
        if let Some(p) = param {
            out.push((text(p, src).to_string(), ty.clone()));
        }
    }
    out
}

/// `_svc.Run` -> `IService.Run` (also `this._svc.Run`) when `_svc` has a
/// declared type in an enclosing scope; innermost scope first, so a
/// parameter shadows a field. Anything else is returned unchanged.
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

#[cfg(test)]
#[path = "receivers_tests.rs"]
mod tests;
