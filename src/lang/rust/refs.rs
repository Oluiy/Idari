//! Reference-producing handler (calls) plus Rust's effects heuristic.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, expr_chain, span_of, tag_effect, WalkState};

/// Calls that read or write files.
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
/// Calls that go over the network.
const NET_CALLS: &[&str] = &[
    "reqwest.get",
    "reqwest.Client.new",
    "TcpStream.connect",
    "TcpListener.bind",
    "UdpSocket.bind",
];
/// Calls that open a database connection.
const DB_CALLS: &[&str] = &[
    "Connection.open",
    "PgPool.connect",
    "SqlitePool.connect",
    "Client.connect",
];
/// Calls that start another program.
const PROCESS_CALLS: &[&str] = &["Command.new", "process.Command.new"];

/// Marks the current definition with the effects a call chain implies.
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

/// Records a call as a reference, and its effects.
pub(super) fn handle_call(node: Node, state: &mut WalkState) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let chain = expr_chain(func, state.src);
    if let Some(c) = &chain {
        tag_effects(c, state);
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

    // `Type::new(..)` / `Type::default()` construct `Type` by convention,
    // and `default` is usually `#[derive(Default)]`, a method that exists
    // in no source file. Recording the type directly means the
    // construction is visible even when the method itself can't be found.
    if let Some(c) = chain.as_ref().filter(|c| c.len() >= 2) {
        let method = c[c.len() - 1].as_str();
        let is_constructor = matches!(method, "new" | "default" | "from")
            || ["new_", "with_", "from_"]
                .iter()
                .any(|p| method.starts_with(p));
        if is_constructor {
            if let Some(path) = func.child_by_field_name("path") {
                push_instantiation(path, state);
            }
        }
    }

    // A unit struct passed as a value is a construction with no call:
    // `Box::new(python::PythonExtractor)`. Without this, a factory
    // returning unit structs looks like it builds nothing.
    if let Some(args) = node.child_by_field_name("arguments") {
        let mut cursor = args.walk();
        for arg in args.named_children(&mut cursor) {
            if matches!(arg.kind(), "identifier" | "scoped_identifier") {
                push_instantiation(arg, state);
            }
        }
    }
}

/// `Foo { a, b }`: building a value without calling anything.
pub(super) fn handle_struct_literal(node: Node, state: &mut WalkState) {
    if let Some(name) = node.child_by_field_name("name") {
        push_instantiation(name, state);
    }
}

/// Records `path` as constructing a type, but only for a type-shaped name
/// (UpperCamelCase last segment). A lowercase argument is a variable, not a
/// construction. `Self`, `None` and the like would only add noise.
fn push_instantiation(path: Node, state: &mut WalkState) {
    let Some(chain) = expr_chain(path, state.src) else {
        return;
    };
    let is_type = chain.last().is_some_and(|last| {
        last.starts_with(|c: char| c.is_ascii_uppercase())
            && !matches!(last.as_str(), "Self" | "None")
    });
    if !is_type {
        return;
    }
    state.refs.push(RawRef {
        chain,
        kind: EdgeKind::Instantiates,
        container: current_chain(state),
        span: span_of(path, state.file),
        resolvable: true,
    });
}
