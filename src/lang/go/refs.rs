//! Reference-producing handler (calls) plus Go's effects heuristic.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, expr_chain, span_of, tag_effect, WalkState};

const IO_CALLS: &[&str] = &[
    "os.Open",
    "os.Create",
    "os.ReadFile",
    "os.WriteFile",
    "os.Remove",
    "os.Mkdir",
    "os.MkdirAll",
    "ioutil.ReadFile",
    "ioutil.WriteFile",
];
const NET_CALLS: &[&str] = &[
    "http.Get",
    "http.Post",
    "http.NewRequest",
    "http.ListenAndServe",
    "net.Dial",
    "net.Listen",
];
const DB_CALLS: &[&str] = &[
    "sql.Open",
    "sqlx.Open",
    "sqlx.Connect",
    "pgxpool.New",
    "mongo.Connect",
];
const PROCESS_CALLS: &[&str] = &["exec.Command", "exec.CommandContext"];

fn tag_effects(chain: &[String], state: &mut WalkState) {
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
    if joined == "os.Getenv" || joined == "os.LookupEnv" {
        tag_effect(state, |e| e.env = true);
    }
}

pub(super) fn handle_call(node: Node, state: &mut WalkState) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let chain = expr_chain(func, state.src);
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
