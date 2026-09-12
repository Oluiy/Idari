//! Reference-producing handlers: calls and JSX component usage, plus the
//! syntactic effects heuristic (ARCHITECTURE.md §4.1) applied to call
//! targets.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, dotted_chain, span_of, tag_effect, WalkState};

const IO_CALLS: &[&str] = &[
    "fs.readFile",
    "fs.writeFile",
    "fs.readFileSync",
    "fs.writeFileSync",
    "fs.existsSync",
    "fs.unlink",
    "fs.mkdir",
];
const NET_CALLS: &[&str] = &[
    "fetch",
    "axios.get",
    "axios.post",
    "axios.put",
    "axios.delete",
    "http.request",
    "https.request",
];
const DB_CALLS: &[&str] = &[
    "mongoose.connect",
    "mysql.createConnection",
    "pg.Pool",
    "redis.createClient",
    "knex",
];
const PROCESS_CALLS: &[&str] = &[
    "child_process.exec",
    "child_process.spawn",
    "child_process.execSync",
];

fn tag_effects_for_call(chain: &[String], state: &mut WalkState) {
    let joined = chain.join(".");
    if IO_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.io = true);
    }
    if NET_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.net = true);
    }
    if DB_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.db = true);
    }
    if PROCESS_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.process = true);
    }
    if joined == "process.env" || joined.starts_with("process.env.") {
        tag_effect(state, |e| e.env = true);
    }
}

pub(super) fn handle_call(node: Node, state: &mut WalkState) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let chain = dotted_chain(func, state.src);
    if let Some(c) = &chain {
        tag_effects_for_call(c, state);
    }
    state.refs.push(RawRef {
        chain: chain.clone().unwrap_or_default(),
        kind: EdgeKind::Calls,
        container: current_chain(state),
        span: span_of(node, state.file),
        resolvable: chain.is_some(),
    });
}

/// JSX component usage (`<Foo />`) as a `Calls` reference — only when the
/// tag name starts uppercase; lowercase tags are DOM elements (`<div>`),
/// not project symbols, and would just be noise.
pub(super) fn handle_jsx(node: Node, state: &mut WalkState) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    }; // fragment `<>`: nothing to reference
    let Some(chain) = dotted_chain(name_node, state.src) else {
        return;
    };
    let is_component = chain[0]
        .chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false);
    if !is_component {
        return;
    }
    state.refs.push(RawRef {
        chain,
        kind: EdgeKind::Calls,
        container: current_chain(state),
        span: span_of(node, state.file),
        resolvable: true,
    });
}
