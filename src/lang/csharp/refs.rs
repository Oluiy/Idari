//! Reference-producing handlers: invocations and `new` (both regular and
//! target-typed `new()`, though the latter has no written type to resolve
//! — see `handle_object_creation`), plus the syntactic effects heuristic.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, dotted_chain, span_of, tag_effect, WalkState};

/// Types whose use means file I/O.
const IO_TYPES: &[&str] = &["StreamReader", "StreamWriter", "FileStream"];
/// Calls that read or write files.
const IO_CALLS: &[&str] = &[
    "File.ReadAllText",
    "File.WriteAllText",
    "File.ReadAllBytes",
    "File.WriteAllBytes",
    "Directory.CreateDirectory",
];
/// Types whose use means network access.
const NET_TYPES: &[&str] = &["HttpClient", "TcpClient", "Socket"];
/// Database connection types.
const DB_TYPES: &[&str] = &["SqlConnection", "NpgsqlConnection", "MySqlConnection"];
/// Entity Framework Core / Dapper calls that run a query or write: the
/// usual way ASP.NET code touches its database.
const DB_CALLS: &[&str] = &[
    "SaveChanges",
    "SaveChangesAsync",
    "ToListAsync",
    "ToArrayAsync",
    "FirstOrDefaultAsync",
    "FirstAsync",
    "SingleOrDefaultAsync",
    "SingleAsync",
    "AnyAsync",
    "CountAsync",
    "FindAsync",
    "AddAsync",
    "AddRangeAsync",
    "ExecuteSqlRaw",
    "ExecuteSqlRawAsync",
    "ExecuteSqlInterpolatedAsync",
    "FromSqlRaw",
    "FromSqlInterpolated",
    "ExecuteUpdateAsync",
    "ExecuteDeleteAsync",
    "QueryAsync",
    "QueryFirstOrDefaultAsync",
    "ExecuteAsync",
    "BeginTransactionAsync",
];
/// Calls that start another program.
const PROCESS_CALLS: &[&str] = &["Process.Start"];

/// Marks the current definition with the effects a call chain implies.
fn tag_effects(chain: &[String], state: &mut WalkState) {
    let joined = chain.join(".");
    let last = chain.last().map(String::as_str).unwrap_or("");
    if IO_TYPES.contains(&last) || IO_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.io = true);
    }
    if NET_TYPES.contains(&last) {
        tag_effect(state, |e| e.net = true);
    }
    // A call on something (`_db.SaveChangesAsync()`), not a bare local
    // function that happens to share the name.
    if DB_TYPES.contains(&last) || (chain.len() > 1 && DB_CALLS.contains(&last)) {
        tag_effect(state, |e| e.db = true);
    }
    if PROCESS_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.process = true);
    }
    if joined == "Environment.GetEnvironmentVariable" {
        tag_effect(state, |e| e.env = true);
    }
}

/// Records a method call as a reference, with its receiver typed where the declaration says.
pub(super) fn handle_invocation(node: Node, state: &mut WalkState) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let chain = dotted_chain(func, state.src);
    match &chain {
        Some(c) => tag_effects(c, state),
        // `_db.Sales.Where(..).ToListAsync()`: the end of a LINQ chain.
        None => {
            if crate::lang::dynamic_method_name(func, state.src)
                .is_some_and(|m| DB_CALLS.contains(&m.as_str()))
            {
                tag_effect(state, |e| e.db = true);
            }
        }
    }
    // `_service.Run()` -> `IService.Run()`, from the field's declared type.
    let chain = chain.map(|c| super::receivers::typed_chain(c, state));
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
