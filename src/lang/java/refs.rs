//! Reference-producing handlers: method calls and `new` instantiations
//! (kept as distinct edge kinds — `Calls` vs `Instantiates` — since Java's
//! grammar makes the two trivially distinguishable, unlike Python where
//! both collapse to `Calls`), plus the syntactic effects heuristic.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, expr_chain, span_of, tag_effect, type_chain, WalkState};

/// Types whose use means file I/O.
const IO_TYPES: &[&str] = &[
    "FileReader",
    "FileWriter",
    "FileInputStream",
    "FileOutputStream",
    "RandomAccessFile",
];
/// Calls that read or write files.
const IO_CALLS: &[&str] = &[
    "Files.readAllBytes",
    "Files.write",
    "Files.newBufferedReader",
    "Files.newBufferedWriter",
    "Files.delete",
];
/// Types whose use means network access.
const NET_TYPES: &[&str] = &["Socket", "ServerSocket", "URL"];
/// Calls that go over the network.
const NET_CALLS: &[&str] = &["HttpClient.newHttpClient"];
/// Calls that open a database connection.
const DB_CALLS: &[&str] = &["DriverManager.getConnection"];
/// Types that start another program.
const PROCESS_TYPES: &[&str] = &["ProcessBuilder"];

/// Marks the current definition with the effects a call chain implies.
fn tag_effects(chain: &[String], state: &mut WalkState) {
    let joined = chain.join(".");
    let last = chain.last().map(String::as_str).unwrap_or("");
    if IO_TYPES.contains(&last) || IO_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.io = true);
    }
    if NET_TYPES.contains(&last) || NET_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.net = true);
    }
    if DB_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.db = true);
    }
    if PROCESS_TYPES.contains(&last) {
        tag_effect(state, |e| e.process = true);
    }
    if joined == "System.getenv" {
        tag_effect(state, |e| e.env = true);
    }
}

/// `method_invocation`: either a bare `field('name', ...)` call (implicit
/// receiver — `this` or a static import) or `field('object', ...) . field
/// ('name', ...)`. No unified "function" field the way JS/Python have one,
/// so this is built by hand rather than reusing a generic chain helper.
pub(super) fn handle_method_invocation(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = text_of(name_node, state.src);
    let chain = match node.child_by_field_name("object") {
        Some(obj) => expr_chain(obj, state.src).map(|mut c| {
            c.push(name.clone());
            c
        }),
        None => Some(vec![name.clone()]),
    };
    let chain = chain.map(|c| super::receivers::typed_chain(c, state));
    if let Some(c) = &chain {
        tag_effects(c, state);
    }
    state.refs.push(RawRef {
        // An unfollowable receiver still leaves the method's name.
        chain: chain.clone().unwrap_or_else(|| vec![name]),
        kind: EdgeKind::Calls,
        container: current_chain(state),
        span: span_of(node, state.file),
        resolvable: chain.is_some(),
    });
}

/// Records `new Type(...)` as a reference to the type.
pub(super) fn handle_object_creation(node: Node, state: &mut WalkState) {
    let Some(type_node) = node.child_by_field_name("type") else {
        return;
    };
    let chain = type_chain(type_node, state.src);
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

/// A node's source text, owned.
fn text_of(node: Node, src: &str) -> String {
    node.utf8_text(src.as_bytes()).unwrap_or("").to_string()
}
