//! Method *shapes*: two facts about a method's own body and signature that
//! the pattern detectors need and the call graph doesn't hold.
//!
//! - `fluent`: the method returns its own type (`fn with(self) -> Self`,
//!   `func (b *Builder) With() *Builder`, `return this`). A type with
//!   several of these is a Builder (`query::patterns::builder`).
//! - `delegates:<field>`: every call the method makes on its own fields goes
//!   to one field (`self.client.Send(...)`). A type implementing an
//!   interface this way is an Adapter (`query::patterns::adapter`).
//!
//! Both are recorded as informational `Attr`s on the method's `Definition`
//! (see `Attr::is_informational`), so they reach the index with no schema
//! change. One pass for every language: each language only differs in the
//! grammar field that holds a return type and the name of "self".
//!
//! To support another language: add its return-type field to
//! `RETURN_FIELDS` and its call node to `CALL_KINDS`.

use tree_sitter::{Node, Tree};

use crate::graph::{Attr, SymbolKind};

use super::Definition;

/// Grammar fields holding a function's declared return type.
/// Go: `result`; Rust/TS/Python: `return_type`; Java: `type`; C#: `returns`.
const RETURN_FIELDS: &[&str] = &["result", "return_type", "returns", "type"];

/// Call node kinds and the field holding what's being called.
const CALL_KINDS: &[(&str, &str)] = &[
    ("call_expression", "function"),       // Go, Rust, JS/TS
    ("call", "function"),                  // Python
    ("invocation_expression", "function"), // C#
    ("method_invocation", "object"),       // Java: `a.b.c()` -> object `a.b`
];

/// Names that mean "this object" when they start a call chain. Go's
/// receiver name (`s` in `func (s *Store)`) is added per method.
const SELF_NAMES: &[&str] = &["self", "this", "Self"];

/// Calls that guard a method rather than do its work: `c.mu.Lock()` is not
/// forwarding to `mu`. Calls with these names don't count as delegation.
const LOCKING_METHODS: &[&str] = &[
    "Lock", "Unlock", "RLock", "RUnlock", "lock", "unlock", "acquire", "release", "read", "write",
];

/// Tags every method in `defs` that is fluent or delegates to one field.
pub fn annotate_method_shapes(tree: &Tree, src: &str, defs: &mut [Definition]) {
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if let Some(i) = method_defined_at(node, defs) {
            let owner = defs[i]
                .container
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_string();
            if is_fluent(node, src, &owner) {
                defs[i].attrs.push(tag("fluent".to_string()));
            }
            if let Some(field) = sole_delegate_field(node, src) {
                defs[i].attrs.push(tag(format!("delegates:{field}")));
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
}

/// An attribute marking a detected method shape (Idari's own tag, not a source attribute).
fn tag(name: String) -> Attr {
    Attr {
        name,
        type_only: false,
    }
}

/// The index of the method whose definition *is* `node` (same start and
/// end; a Python class body starts where its first method does), if `node`
/// is a method definition at all.
fn method_defined_at(node: Node, defs: &[Definition]) -> Option<usize> {
    let (start, end) = (node.start_position(), node.end_position());
    defs.iter().position(|d| {
        d.kind == SymbolKind::Method
            && d.span.start_line == start.row as u32 + 1
            && d.span.start_col == start.column as u32
            && d.span.end_line == end.row as u32 + 1
            && d.span.end_col == end.column as u32
    })
}

/// Declared return type is the enclosing type (or `Self`), or the body
/// returns `this` (JS/TS methods usually leave the return type off).
fn is_fluent(method: Node, src: &str, owner: &str) -> bool {
    let declared = RETURN_FIELDS
        .iter()
        .filter_map(|f| method.child_by_field_name(f))
        .find_map(|t| t.utf8_text(src.as_bytes()).ok())
        .map(bare_type_name);
    if let Some(ty) = declared {
        return !owner.is_empty() && (ty == owner || ty == "Self");
    }
    method
        .utf8_text(src.as_bytes())
        .is_ok_and(|body| body.contains("return this;") || body.contains("return this\n"))
}

/// `*Builder`, `&mut Self`, `Builder<T>`, `: Builder` -> `Builder` / `Self`.
fn bare_type_name(ty: &str) -> &str {
    let ty = ty.trim().trim_start_matches(':').trim();
    let ty = ty
        .trim_start_matches(['*', '&'])
        .trim_start_matches("mut ")
        .trim();
    let ty = ty.split('<').next().unwrap_or(ty);
    ty.rsplit(['.', ':']).next().unwrap_or(ty).trim()
}

/// The one field every self-field call in `method` goes through, if there
/// is exactly one and at least one such call. `c.client.Do(req)` inside
/// `func (c *X) Send()` -> `client`.
fn sole_delegate_field(method: Node, src: &str) -> Option<String> {
    let receiver = go_receiver_name(method, src);
    let is_self = |name: &str| SELF_NAMES.contains(&name) || Some(name) == receiver.as_deref();

    let mut fields = std::collections::HashSet::new();
    let mut stack = vec![method];
    while let Some(node) = stack.pop() {
        if let Some(callee) = callee_text(node, src) {
            let parts: Vec<&str> = callee.split('.').map(str::trim).collect();
            // `self.field.method` (or longer): a call through a field,
            // unless it's only locking that field (a mutex).
            let method = parts.last().copied().unwrap_or("");
            if parts.len() >= 3 && is_self(parts[0]) && !LOCKING_METHODS.contains(&method) {
                fields.insert(parts[1].to_string());
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    (fields.len() == 1).then(|| fields.into_iter().next().unwrap_or_default())
}

/// What a call node calls, as text (`self.client.Send`). For Java, the
/// object and method name are separate fields, so they're joined.
fn callee_text(node: Node, src: &str) -> Option<String> {
    let (_, field) = CALL_KINDS.iter().find(|(kind, _)| *kind == node.kind())?;
    let target = node
        .child_by_field_name(field)?
        .utf8_text(src.as_bytes())
        .ok()?;
    let text = match node.child_by_field_name("name") {
        Some(name) if node.kind() == "method_invocation" => {
            format!("{target}.{}", name.utf8_text(src.as_bytes()).ok()?)
        }
        _ => target.to_string(),
    };
    Some(text.replace("::", ".").replace("->", "."))
}

/// `c` in Go's `func (c *X) Send()`; `None` elsewhere.
pub(super) fn go_receiver_name(method: Node, src: &str) -> Option<String> {
    let receiver = method.child_by_field_name("receiver")?;
    let param = receiver.named_child(0)?;
    let name = param.child_by_field_name("name")?;
    name.utf8_text(src.as_bytes()).ok().map(str::to_string)
}

#[cfg(test)]
#[path = "shapes_tests.rs"]
mod tests;
