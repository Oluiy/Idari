//! Reference-producing handler (calls) plus Rust's effects heuristic.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, expr_chain, span_of, tag_effect, WalkState};

const IO_CALLS: &[&str] = &[
    "fs.read_to_string",
    "fs.write",
    "fs.File.open",
    "fs.File.create",
    "fs.remove_file",
    "fs.create_dir_all",
    "File.open",
    "File.create",
];
const NET_CALLS: &[&str] = &[
    "reqwest.get",
    "reqwest.Client.new",
    "TcpStream.connect",
    "TcpListener.bind",
    "UdpSocket.bind",
];
const DB_CALLS: &[&str] = &[
    "Connection.open",
    "PgPool.connect",
    "SqlitePool.connect",
    "Client.connect",
];
const PROCESS_CALLS: &[&str] = &["Command.new", "process.Command.new"];

fn tag_effects(chain: &[String], state: &mut WalkState) {
    let joined = chain.join(".");
    // A fully-qualified `std::fs::read_to_string` and an imported bare
    // `read_to_string` are the same call — matching on the tail as well as
    // the whole chain catches both without listing every possible prefix.
    let tail2 = if chain.len() >= 2 {
        chain[chain.len() - 2..].join(".")
    } else {
        joined.clone()
    };
    let hit = |list: &[&str]| list.contains(&joined.as_str()) || list.contains(&tail2.as_str());

    if hit(IO_CALLS) {
        tag_effect(state, |e| e.io = true);
    }
    if hit(NET_CALLS) {
        tag_effect(state, |e| e.net = true);
    }
    if hit(DB_CALLS) {
        tag_effect(state, |e| e.db = true);
    }
    if hit(PROCESS_CALLS) {
        tag_effect(state, |e| e.process = true);
    }
    if joined.ends_with("env.var") || joined.ends_with("env.vars") {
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
