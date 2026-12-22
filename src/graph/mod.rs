//! Core graph model — ARCHITECTURE.md §4. Language-agnostic: nothing here
//! may depend on tree-sitter, SQLite, or any specific language.

mod attrs;
mod effects;
mod kinds;

use serde::Serialize;

pub use attrs::Attr;
pub use effects::EffectSet;
pub use kinds::{Confidence, EdgeKind, SymbolKind, Visibility};

/// The id is built from what a symbol *is*, not from where it lives, so a
/// symbol keeps the same id when its file moves. The parameter count
/// (`arity`) and parameter types (`param_hash`) are part of it because Java
/// and C# let two methods share a name as long as their parameters differ —
/// those are different symbols. Languages without that always pass `None`
/// for both (see docs/language-notes/).
pub type SymbolId = String; // blake3 hex digest; type alias keeps call sites readable

/// The stable id of a symbol: a hash of its language, module, container, name, kind and overload
/// shape.
pub fn symbol_id(
    lang: &str,
    module_path: &str,
    container_chain: &str,
    name: &str,
    kind: SymbolKind,
    arity: Option<u8>,
    param_hash: Option<&str>,
) -> SymbolId {
    let key = format!(
        "{lang}\u{1}{module_path}\u{1}{container_chain}\u{1}{name}\u{1}{kind:?}\u{1}{arity:?}\u{1}{param_hash:?}"
    );
    blake3::hash(key.as_bytes()).to_hex().to_string()
}

/// Where a definition or call sits: file plus start and end line/column.
#[derive(Debug, Clone, Serialize)]
pub struct Span {
    pub file: String, // repo-relative path, matches store::FileRecord::path
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

/// One definition in the index: function, class, method, field, … with where it is and what it
/// does.
#[derive(Debug, Clone, Serialize)]
pub struct Symbol {
    pub id: SymbolId,
    pub name: String,
    pub qualified: String,
    /// Dotted module path of the file this symbol's primary span lives in.
    /// Lets the store answer "what does module X export" without parsing
    /// `qualified` back apart — needed for import-target resolution
    /// (ARCHITECTURE.md §6) and Python's `__init__.py` re-export chase.
    pub module_path: String,
    pub kind: SymbolKind,
    /// How many parameters it takes. `None` in languages where two
    /// methods can't share a name, because there it adds nothing.
    pub arity: Option<u8>,
    pub param_hash: Option<String>,
    pub container: Option<SymbolId>,
    /// More than one span only for a partial class (C#) merged across
    /// files — ARCHITECTURE.md §4.1.
    pub spans: Vec<Span>,
    pub visibility: Visibility,
    pub signature: Option<String>,
    pub doc: Option<String>,
    pub attrs: Vec<Attr>,
    pub effects: EffectSet,
}

/// One link from `src` to `dst`: its kind, how sure Idari is, and the call site.
#[derive(Debug, Clone, Serialize)]
pub struct Edge {
    pub src: SymbolId,
    pub dst: SymbolId,
    pub kind: EdgeKind,
    pub confidence: Confidence,
    pub via: Option<Span>,
}

/// What reading and writing the graph looks like. `src/query/` depends on
/// this trait and never on SQLite directly, so it can be tested against an
/// in-memory store with no database present.
pub trait GraphStore {
    fn upsert_symbol(&self, symbol: &Symbol) -> anyhow::Result<()>;
    /// Adds an edge (duplicates are ignored).
    fn upsert_edge(&self, edge: &Edge) -> anyhow::Result<()>;
    /// Removes every symbol whose *only* spans are in `file` (cascades to
    /// that symbol's own edges/spans). A symbol with spans in other files
    /// too (partial class, Phase 3+) keeps its remaining spans.
    fn clear_file(&self, file: &str) -> anyhow::Result<()>;

    /// Every symbol with this exact bare name.
    fn find_by_name(&self, name: &str) -> anyhow::Result<Vec<Symbol>>;
    fn get(&self, id: &SymbolId) -> anyhow::Result<Option<Symbol>>;
    /// Who uses this symbol: each incoming edge with the symbol it comes from.
    fn callers(&self, id: &SymbolId) -> anyhow::Result<Vec<(Edge, Symbol)>>;
    /// What this symbol uses: each outgoing edge with the symbol it points to.
    fn callees(&self, id: &SymbolId) -> anyhow::Result<Vec<(Edge, Symbol)>>;
    /// The symbols named `name` whose module is exactly `module_path` (not
    /// a prefix): an import target's member (ARCHITECTURE.md §6), and the
    /// base case of the re-export chase. One indexed lookup, the hot path
    /// of import resolution (never "load the module, then filter").
    fn symbols_named_in_module(&self, module_path: &str, name: &str)
        -> anyhow::Result<Vec<Symbol>>;

    /// Per-binding import record (one row per name a file's imports bind
    /// locally, not one per statement — `from x import a, b as c` is two
    /// rows). `module` is the *resolved* target when known, else the raw
    /// text. `member` is the original (pre-alias) name for a from-import,
    /// `None` for a plain `import module` binding.
    fn upsert_import_binding(&self, binding: &ImportBinding) -> anyhow::Result<()>;
    /// Forgets a file's import bindings before it's re-indexed.
    fn clear_imports_of_file(&self, file: &str) -> anyhow::Result<()>;
    /// The binding a specific file gives a specific local name, if any —
    /// the lookup the re-export chase walks one hop at a time.
    fn find_import_binding(
        &self,
        file: &str,
        local_name: &str,
    ) -> anyhow::Result<Option<ImportBinding>>;
    /// A file's `import *` / `use x::*` bindings.
    fn wildcard_imports_of(&self, file: &str) -> anyhow::Result<Vec<ImportBinding>>;
}

/// What one import makes available in a file: a local name bound to a module (and member).
#[derive(Debug, Clone)]
pub struct ImportBinding {
    pub file: String,
    pub local_name: Option<String>, // None only for wildcard rows
    pub module: String,
    pub member: Option<String>,
    pub wildcard: bool,
    pub confidence: Confidence,
}
