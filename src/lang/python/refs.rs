//! Reference-producing handler: calls (including instantiations, treated
//! as an ordinary `Calls` edge — see docs/language-notes/python.md), plus
//! the syntactic effects heuristic (ARCHITECTURE.md §4.1) applied to call
//! targets.

use tree_sitter::Node;

use crate::graph::EdgeKind;
use crate::lang::RawRef;

use super::walker::{current_chain, dotted_chain, span_of, tag_effect, WalkState};

/// Calls that read or write files.
const IO_CALLS: &[&str] = &[
    "open",
    "os.remove",
    "os.rename",
    "os.mkdir",
    "os.makedirs",
    "os.rmdir",
    "shutil.copy",
    "shutil.move",
    "shutil.rmtree",
];
/// Calls that go over the network.
const NET_CALLS: &[&str] = &[
    "requests.get",
    "requests.post",
    "requests.put",
    "requests.delete",
    "requests.request",
    "urllib.request.urlopen",
    "socket.socket",
    "httpx.get",
    "httpx.post",
];
/// Calls that open a database connection.
const DB_CALLS: &[&str] = &[
    "sqlite3.connect",
    "psycopg2.connect",
    "pymongo.MongoClient",
    "redis.Redis",
    "redis.StrictRedis",
    "sqlalchemy.create_engine",
];
/// Calls that start another program.
const PROCESS_CALLS: &[&str] = &[
    "subprocess.run",
    "subprocess.call",
    "subprocess.Popen",
    "os.system",
    "os.popen",
];

/// Receivers that are, by near-universal convention, a database session or
/// connection: FastAPI's `db: AsyncSession = Depends(get_db)`, SQLAlchemy's
/// `session`, DB-API's `conn` / `cursor`.
const SESSION_NAMES: &[&str] = &["db", "session", "conn", "connection", "cursor", "cur"];

/// Methods on those that query or write.
const SESSION_CALLS: &[&str] = &[
    "execute",
    "executemany",
    "scalar",
    "scalars",
    "get",
    "add",
    "add_all",
    "delete",
    "merge",
    "commit",
    "flush",
    "refresh",
    "query",
    "fetchone",
    "fetchall",
    "fetchmany",
];

/// `db.execute(...)`, `self.session.commit()`, `cursor.fetchall()`.
fn is_session_call(chain: &[String]) -> bool {
    let [.., receiver, method] = chain else {
        return false;
    };
    SESSION_NAMES.contains(&receiver.as_str()) && SESSION_CALLS.contains(&method.as_str())
}

/// Marks the current definition with the effects a call chain implies.
fn tag_effects_for_call(chain: &[String], state: &mut WalkState) {
    let joined = chain.join(".");
    if IO_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.io = true);
    }
    if NET_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.net = true);
    }
    if DB_CALLS.contains(&joined.as_str()) || is_session_call(chain) {
        tag_effect(state, |e| e.db = true);
    }
    if joined == "os.getenv" || joined == "os.environ.get" {
        tag_effect(state, |e| e.env = true);
    }
    if PROCESS_CALLS.contains(&joined.as_str()) {
        tag_effect(state, |e| e.process = true);
    }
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
