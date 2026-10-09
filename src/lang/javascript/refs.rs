//! Reference-producing handlers: calls and JSX component usage, plus the
//! syntactic effects heuristic (ARCHITECTURE.md §4.1) applied to call
//! targets.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::{RawImport, RawRef};

use super::walker::{current_chain, dotted_chain, span_of, tag_effect, WalkState};

/// Calls that read or write files.
const IO_CALLS: &[&str] = &[
    "fs.readFile",
    "fs.writeFile",
    "fs.readFileSync",
    "fs.writeFileSync",
    "fs.appendFile",
    "fs.appendFileSync",
    "fs.existsSync",
    "fs.unlink",
    "fs.unlinkSync",
    "fs.mkdir",
    "fs.mkdirSync",
    "fs.rm",
    "fs.rmSync",
    "fs.rename",
    "fs.renameSync",
    "fs.copyFile",
    "fs.copyFileSync",
    "fs.readdir",
    "fs.readdirSync",
    "fs.createReadStream",
    "fs.createWriteStream",
    "fs.chmod",
    "fs.chmodSync",
];
/// Calls that go over the network.
const NET_CALLS: &[&str] = &[
    "fetch",
    "axios.get",
    "axios.post",
    "axios.put",
    "axios.delete",
    "http.request",
    "https.request",
];
/// Calls that open a database connection.
const DB_CALLS: &[&str] = &[
    "mongoose.connect",
    "mysql.createConnection",
    "pg.Pool",
    "redis.createClient",
    "knex",
];
/// Calls that start another program.
const PROCESS_CALLS: &[&str] = &[
    "child_process.exec",
    "child_process.execSync",
    "child_process.execFile",
    "child_process.execFileSync",
    "child_process.spawn",
    "child_process.spawnSync",
    "child_process.fork",
    "execa",
    "open", // the `open` package: launches an app for a file/URL
];

/// The call as its *module* would name it. `spawn()` after
/// `import { spawn } from "node:child_process"` -> `child_process.spawn`;
/// `cp.exec()` after `import * as cp from "child_process"` ->
/// `child_process.exec`; `readFile()` from `"node:fs/promises"` ->
/// `fs.readFile`. `None` when the first name isn't an import binding.
fn canonical_chain(chain: &[String], imports: &[RawImport]) -> Option<Vec<String>> {
    let (head, rest) = chain.split_first()?;
    imports.iter().rev().find_map(|imp| {
        let n = imp
            .names
            .iter()
            .find(|n| n.alias.as_deref().unwrap_or(&n.name) == head)?;
        let module = imp.module.strip_prefix("node:").unwrap_or(&imp.module);
        let module = module.strip_suffix("/promises").unwrap_or(module);
        let mut out = vec![module.to_string()];
        // A named import selects a member; default/namespace bind the module.
        if imp.from_import && n.name != "default" {
            out.push(n.name.clone());
        }
        out.extend(rest.iter().filter(|s| *s != "promises").cloned());
        Some(out)
    })
}

/// Marks the current definition with a call's effects, following import aliases.
fn tag_effects_for_call(chain: &[String], state: &mut WalkState) {
    let joined = match canonical_chain(chain, &state.imports) {
        Some(canonical) => canonical.join("."),
        // Not imported: a bare `open()`/`execa()` is some local function,
        // so only global APIs (`fetch`) and dotted paths may match.
        None if chain.len() == 1 && chain[0] != "fetch" => return,
        None => chain.join("."),
    };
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

/// `new Store(db)`: constructs the class, so it's an `Instantiates`
/// reference (the same edge Java/C# `new` and Go `&T{}` produce).
pub(super) fn handle_new(node: Node, state: &mut WalkState) {
    let Some(ctor) = node.child_by_field_name("constructor") else {
        return;
    };
    let chain = dotted_chain(ctor, state.src);
    state.refs.push(RawRef {
        chain: chain.clone().unwrap_or_default(),
        kind: EdgeKind::Instantiates,
        container: current_chain(state),
        span: span_of(node, state.file),
        resolvable: chain.is_some(),
    });
}

/// Records a call as a reference, and its effects.
pub(super) fn handle_call(node: Node, state: &mut WalkState) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let chain = dotted_chain(func, state.src);
    if let Some(c) = &chain {
        tag_effects_for_call(c, state);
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
