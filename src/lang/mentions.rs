//! Names used in *type positions*: `var oaiReq openAIChatRequest`, a
//! struct field `Routes RouteConfig`, a parameter or return type. A type
//! named there is used even if nothing ever constructs or calls it, so
//! `map` must not call it dead.
//!
//! Language-neutral: every supported grammar puts declared types under a
//! field named `type` (or `result` / `return_type` / `returns` for return
//! types), so the pass reads those subtrees and collects the identifiers in
//! them. A declaration's *own* name sits in a `name` field, never `type`, so
//! a type never counts as a use of itself.

use std::collections::HashSet;

use tree_sitter::{Node, Tree};

/// Grammar fields that hold a type, across the supported languages.
const TYPE_FIELDS: &[&str] = &["type", "result", "return_type", "returns"];

/// Leaf kinds that name a type inside a type expression.
const TYPE_NAME_KINDS: &[&str] = &["type_identifier", "identifier"];

/// Every type name used in the file (declarations, fields, parameters): evidence a type is used.
pub fn type_mentions(tree: &Tree, src: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        for field in TYPE_FIELDS {
            if let Some(ty) = node.child_by_field_name(field) {
                collect_names(ty, src, &mut out);
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

/// Names called inside Rust macro arguments: `format!("{}", render(x))`,
/// `params![sym.effects.to_db_string()]`. The grammar leaves a macro's
/// arguments as unparsed tokens, so those calls never become references;
/// an identifier directly followed by a `(...)` token group is a call, and
/// counts as a mention (dead-code evidence), never an edge.
pub fn macro_call_mentions(tree: &Tree, src: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        if node.kind() == "token_tree" {
            for pair in children.windows(2) {
                let (name, args) = (pair[0], pair[1]);
                let is_call = args.kind() == "token_tree"
                    && args
                        .utf8_text(src.as_bytes())
                        .is_ok_and(|t| t.starts_with('('));
                if name.kind() == "identifier" && is_call {
                    if let Ok(n) = name.utf8_text(src.as_bytes()) {
                        out.insert(n.to_string());
                    }
                }
            }
        }
        stack.extend(children);
    }
    out
}

/// Functions named in strings inside Rust attributes:
/// `#[serde(default = "default_true", serialize_with = "ser::ts")]`. Serde
/// and similar derives call them by that name at compile time, so they're
/// used, even though no call appears in the source.
pub fn attribute_string_mentions(tree: &Tree, src: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![(tree.root_node(), false)];
    while let Some((node, in_attr)) = stack.pop() {
        let in_attr = in_attr || node.kind() == "attribute_item";
        if in_attr && node.kind() == "string_content" {
            let text = node.utf8_text(src.as_bytes()).unwrap_or("");
            let is_path = !text.is_empty()
                && text.split("::").all(|seg| {
                    !seg.is_empty() && seg.chars().all(|c| c.is_alphanumeric() || c == '_')
                });
            if is_path {
                out.insert(text.rsplit("::").next().unwrap_or(text).to_string());
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor).map(|c| (c, in_attr)));
    }
    out
}

/// Call names that hand a type to a framework to create and call:
/// `services.AddScoped<IFoo, Foo>()`, `app.UseMiddleware<ErrorHandler>()`,
/// `AddHostedService<Worker>()`, `Configure<Options>()`.
const REGISTRATION_PREFIXES: &[&str] = &["Add", "TryAdd", "Use", "Map", "Configure", "Register"];

/// Types passed as generic arguments to a registration call. The framework
/// constructs them and calls their public methods (`Invoke`, `StartAsync`),
/// so `map` must not call those dead.
pub fn registered_types(tree: &Tree, src: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.kind() == "generic_name" && in_call_position(node) {
            let name = node
                .named_child(0)
                .and_then(|n| n.utf8_text(src.as_bytes()).ok())
                .unwrap_or("");
            if REGISTRATION_PREFIXES.iter().any(|p| name.starts_with(p)) {
                let mut cursor = node.walk();
                for args in node
                    .named_children(&mut cursor)
                    .filter(|c| c.kind() == "type_argument_list")
                {
                    collect_names(args, src, &mut out);
                }
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

/// `Foo<T>(...)` or `x.Foo<T>(...)`: the generic name is what's called.
fn in_call_position(node: Node) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "invocation_expression" => true,
        "member_access_expression" => parent
            .parent()
            .is_some_and(|p| p.kind() == "invocation_expression"),
        _ => false,
    }
}

/// Adds the type names inside one type expression to `out`.
fn collect_names(node: Node, src: &str, out: &mut HashSet<String>) {
    if TYPE_NAME_KINDS.contains(&node.kind()) {
        if let Ok(name) = node.utf8_text(src.as_bytes()) {
            out.insert(name.to_string());
        }
    }
    // A forward reference: `Mapped[list["Source"]]`, `-> "Agency"`. The
    // type is named in a string (it's defined later, or in a module that
    // would import this one), and is used all the same.
    if node.kind() == "string_content" {
        let text = node.utf8_text(src.as_bytes()).unwrap_or("");
        let is_name = !text.is_empty()
            && text
                .split('.')
                .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_alphanumeric() || c == '_'));
        if is_name {
            out.insert(text.rsplit('.').next().unwrap_or(text).to_string());
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_names(child, src, out);
    }
}

#[cfg(test)]
#[path = "mentions_tests.rs"]
mod tests;
