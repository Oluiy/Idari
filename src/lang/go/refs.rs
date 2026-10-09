//! Reference-producing handler (calls) plus Go's effects heuristic.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, expr_chain, span_of, tag_effect, WalkState};

/// Calls that read or write files.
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
/// Calls that go over the network.
const NET_CALLS: &[&str] = &[
    "http.Get",
    "http.Post",
    "http.NewRequest",
    "http.ListenAndServe",
    "net.Dial",
    "net.Listen",
];
/// Calls that open a database.
const DB_CALLS: &[&str] = &[
    "sql.Open",
    "sqlx.Open",
    "sqlx.Connect",
    "pgxpool.New",
    "mongo.Connect",
];
/// Calls that start another program.
const PROCESS_CALLS: &[&str] = &["exec.Command", "exec.CommandContext"];

/// Marks the current definition with the effects a call chain implies.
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

/// `T{...}` / `&pkg.T{...}`: Go builds structs with a literal, not a call.
/// Constructors are usually `func NewT() *T { return &T{...} }`, so without
/// this a constructor looks like it builds nothing. Only named types count;
/// `[]int{}` and `map[string]T{}` aren't constructing a project type.
pub(super) fn handle_composite_literal(node: Node, state: &mut WalkState) {
    let Some(ty) = node
        .child_by_field_name("type")
        .filter(|t| matches!(t.kind(), "type_identifier" | "qualified_type"))
    else {
        return;
    };
    let Some(chain) = expr_chain(ty, state.src) else {
        return;
    };
    state.refs.push(RawRef {
        chain,
        kind: EdgeKind::Instantiates,
        container: current_chain(state),
        span: span_of(ty, state.file),
        resolvable: true,
    });
}

/// Records a call as a reference (the receiver `s` of a method becomes `self`).
pub(super) fn handle_call(node: Node, state: &mut WalkState) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let mut chain = expr_chain(func, state.src);
    if let Some(c) = &chain {
        tag_effects(c, state);
    }
    // `s.flush()` inside `func (s *Store) Save()`: a call on Store itself.
    if let (Some(c), Some(recv)) = (chain.as_mut(), state.receiver.as_deref()) {
        if c.len() > 1 && c[0] == recv {
            c[0] = "self".to_string();
        }
    }
    state.refs.push(RawRef {
        chain: chain
            .clone()
            .or_else(|| crate::lang::dynamic_method_name(func, state.src).map(|n| vec![n]))
            .unwrap_or_default(),
        kind: EdgeKind::Calls,
        container: current_chain(state),
        span: span_of(node, state.file),
        resolvable: chain.is_some(),
    });
}
