//! Lookup-table dispatch: functions stored in a table and called by key
//! (`COMMANDS[name]()`), so no call to any one handler is ever written.
//! What *is* written is the table: `{"index": index.run, "map": map.run}`.
//! Each function reference in a table literal becomes a `Registers`
//! reference from the definition holding the table (usually the constant
//! it's assigned to), and `query::patterns` names it when 3+ of those
//! references land on real functions.
//!
//! Table shapes read, per language:
//! - Python: dict literal `{"a": mod.run}`
//! - JS/TS: object literal `{ a: run, b: cmds.b, c }` (shorthand too)
//! - Go: map literal `map[string]func(){"a": a.Run}`
//! - Rust: array of pairs `&[("a", a::run), ...]` (also `HashMap::from`)
//! - Java: `Map.of("a", A::run, ...)` method references
//! - C#: dictionary initializers `{ ["a"] = A.Run }` / `{ { "a", A.Run } }`
//!
//! Only references count, never calls: `{"a": make()}` stores a result,
//! not a handler. A table of plain variables (`{ host, port }`) produces
//! references too, but they resolve to nothing callable and are dropped
//! downstream, so it can't be mistaken for dispatch.

use tree_sitter::{Node, Tree};

use crate::graph::EdgeKind;

use super::nodes::{enclosing_chain, enclosing_index, span_of};
use super::{Definition, Lang, RawRef};

/// Entries recorded from a table. Two is enough to *record*: a two-entry
/// table choosing between two strategies (`{ rust: rustChecker, node:
/// nodeChecker }`) is what corroborates a two-member family. Calling a
/// table *dispatch* still takes 3+ handlers (`query::patterns`).
const MIN_ENTRIES: usize = 2;

/// Node kinds that are a function *reference* (a path, not a call).
const REFERENCE_KINDS: &[&str] = &[
    "identifier",
    "attribute",                     // Python a.b
    "member_expression",             // JS a.b
    "shorthand_property_identifier", // JS { run }
    "selector_expression",           // Go a.B
    "scoped_identifier",             // Rust a::b
    "method_reference",              // Java A::run
    "member_access_expression",      // C# A.Run
];

/// The syntax nodes that can hold a table of rows in this language.
fn table_kinds(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Python => &["dictionary"],
        Lang::JavaScript | Lang::TypeScript => &["object"],
        Lang::Go => &["literal_value"],
        Lang::Rust => &["array_expression"],
        Lang::Java => &["argument_list"],
        Lang::CSharp => &["initializer_expression"],
    }
}

/// The value half of one table entry, if the entry has one.
fn entry_value<'a>(entry: Node<'a>) -> Option<Node<'a>> {
    let value = match entry.kind() {
        // `key: value` forms; Go wraps each side in a `literal_element`.
        "pair" | "keyed_element" => entry.child_by_field_name("value")?,
        // C# `["a"] = A.Run`
        "assignment_expression" => entry.child_by_field_name("right")?,
        // Rust `("a", a::run)`, C# `{ "a", A.Run }`: the value comes last.
        "tuple_expression" | "initializer_expression" => {
            let last = u32::try_from(entry.named_child_count().checked_sub(1)?).ok()?;
            entry.named_child(last)?
        }
        // Shorthand `{ run }` and Java's alternating `Map.of` arguments.
        "shorthand_property_identifier" | "method_reference" => entry,
        _ => return None,
    };
    if value.kind() == "literal_element" {
        return value.named_child(0);
    }
    Some(value)
}

/// `a.b` / `a::b` / `A::run` as a chain.
pub(super) fn reference_chain(node: Node, src: &str) -> Option<Vec<String>> {
    if !REFERENCE_KINDS.contains(&node.kind()) {
        return None;
    }
    let text = node.utf8_text(src.as_bytes()).ok()?;
    let chain: Vec<String> = text
        .split([':', '.'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let valid = chain
        .iter()
        .all(|s| s.chars().all(|c| c.is_alphanumeric() || c == '_'));
    (valid && !chain.is_empty()).then_some(chain)
}

/// Every function reference stored in a table literal with at least
/// `MIN_ENTRIES` of them, as `Registers` references.
pub fn table_refs(
    lang: Lang,
    tree: &Tree,
    src: &str,
    file: &str,
    defs: &[Definition],
) -> Vec<RawRef> {
    let kinds = table_kinds(lang);
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        if kinds.contains(&node.kind()) {
            let refs: Vec<(Node, Vec<String>)> = children
                .iter()
                .filter_map(|entry| entry_value(*entry))
                .filter_map(|value| reference_chain(value, src).map(|c| (value, c)))
                .collect();
            if refs.len() >= MIN_ENTRIES {
                if let Some(container) = enclosing_chain(node, defs) {
                    out.extend(refs.into_iter().map(|(value, chain)| RawRef {
                        chain,
                        kind: EdgeKind::Registers,
                        container: container.clone(),
                        span: span_of(value, file),
                        resolvable: true,
                    }));
                }
            }
        }
        stack.extend(children);
    }
    out
}

/// Array-literal node kinds: JS/TS, Python, Rust, Go (`[]T{...}`'s body),
/// Java, C#.
const ARRAY_LITERALS: &[&str] = &[
    "array",
    "list",
    "array_expression",
    "literal_value",
    "array_initializer",
    "collection_expression",
];

/// Records on each top-level constant initialised with an array literal of
/// 3+ entries how many it holds, as an `entries:N` attribute. That's the
/// evidence for table-driven code (`RULES: Rule[] = [{...}, ...]`): the
/// rows are data, not types, so no edge could count them. Outermost literal
/// only: a nested `[[a, b], ...]` counts rows, not cells.
pub fn annotate_table_sizes(tree: &Tree, defs: &mut [Definition]) {
    let mut counted = std::collections::HashSet::new();
    let mut queue = std::collections::VecDeque::from([tree.root_node()]);
    while let Some(node) = queue.pop_front() {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        if ARRAY_LITERALS.contains(&node.kind()) {
            if let Some(i) = enclosing_index(node, defs) {
                let entries = children.iter().filter(|c| is_row(**c)).count();
                if defs[i].kind.is_value() && counted.insert(i) && entries >= 3 {
                    defs[i].attrs.push(crate::graph::Attr {
                        name: format!("entries:{entries}"),
                        type_only: false,
                    });
                }
            }
        }
        queue.extend(children);
    }
}

/// A structured row (object, dict, struct/constructor literal), as opposed
/// to a string or number: `["a", "b"]` is an enum-like list, not a table of
/// behaviour, and shouldn't be reported as one.
fn is_row(entry: Node) -> bool {
    /// Syntax nodes that are one row of a table (an object literal, a dict, a struct literal).
    const ROW_KINDS: &[&str] = &[
        "object", // JS/TS
        "dictionary",
        "call", // Python
        "struct_expression",
        "call_expression",                     // Rust
        "literal_value",                       // Go `{...}` inside `[]T{...}`
        "object_creation_expression",          // Java / C#
        "implicit_object_creation_expression", // C# `new() {...}`
        "anonymous_object_creation_expression",
    ];
    // Go wraps each element in a `literal_element`.
    let node = match entry.kind() {
        "literal_element" => entry.named_child(0),
        _ => Some(entry),
    };
    node.is_some_and(|n| ROW_KINDS.contains(&n.kind()))
}

#[cfg(test)]
#[path = "tables_tests.rs"]
mod tests;
