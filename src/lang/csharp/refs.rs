//! Reference-producing handlers: invocations and `new` (both regular and
//! target-typed `new()`, though the latter has no written type to resolve
//! — see `handle_object_creation`), plus the syntactic effects heuristic.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, dotted_chain, span_of, tag_effect, WalkState};

const IO_TYPES: &[&str] = &["StreamReader", "StreamWriter", "FileStream"];
const IO_CALLS: &[&str] = &[
    "File.ReadAllText",
    "File.WriteAllText",
    "File.ReadAllBytes",
    "File.WriteAllBytes",
    "Directory.CreateDirectory",
];
const NET_TYPES: &[&str] = &["HttpClient", "TcpClient", "Socket"];
const DB_TYPES: &[&str] = &["SqlConnection", "NpgsqlConnection", "MySqlConnection"];
const PROCESS_CALLS: &[&str] = &["Process.Start"];

fn tag_effects(chain: &[String], state: &mut WalkState) {
    let joined = chain.join(".");
    let last = chain.last().map(String::as_str).unwrap_or("");
    if IO_TYPES.contains(&last) || IO_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.io = true);
    }
    if NET_TYPES.contains(&last) {
        tag_effect(state, |e| e.net = true);
    }
    if DB_TYPES.contains(&last) {
        tag_effect(state, |e| e.db = true);
    }
    if PROCESS_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.process = true);
    }
    if joined == "Environment.GetEnvironmentVariable" {
        tag_effect(state, |e| e.env = true);
    }
}

pub(super) fn handle_invocation(node: Node, state: &mut WalkState) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let chain = dotted_chain(func, state.src);
    if let Some(c) = &chain {
        tag_effects(c, state);
    }
    state.refs.push(RawRef {
        chain: chain.clone().unwrap_or_default(),
        kind: EdgeKind::Calls,
        container: current_chain(state),
        span: span_of(node, state.file),
        resolvable: chain.is_some(),
    });
}

/// `new Foo(...)` resolves via `type`; target-typed `new()` (`Foo x = new();`)
/// has no type written at all — `implicit_object_creation_expression` has
/// no `type` field, so this returns early for that shape (documented gap:
/// nothing to resolve without reading the declared variable's type, which
/// is real type inference and out of scope).
pub(super) fn handle_object_creation(node: Node, state: &mut WalkState) {
    let Some(type_node) = node.child_by_field_name("type") else {
        return;
    };
    let chain = dotted_chain(type_node, state.src);
    if let Some(c) = &chain {
        tag_effects(c, state);
    }
    state.refs.push(RawRef {
        chain: chain.clone().unwrap_or_default(),
        kind: EdgeKind::Instantiates,
        container: current_chain(state),
        span: span_of(node, state.file),
        resolvable: chain.is_some(),
    });
}
