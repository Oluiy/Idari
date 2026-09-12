//! Core graph model — ARCHITECTURE.md §4. Language-agnostic: nothing here
//! may depend on tree-sitter, SQLite, or any specific language.

use serde::{Deserialize, Serialize};

/// ARCHITECTURE.md §4.2 — identity is content-derived, not file-derived, so
/// a symbol whose file moves (or whose definition spans several files, from
/// Phase 3 onward) keeps one stable id. `arity` + `param_hash` are part of
/// the key because Java/C# overloads share a name but are different symbols
/// (docs/language-notes/java.md, csharp.md); languages without overloading
/// (Python v1) always pass `arity = None, param_hash = None`.
pub type SymbolId = String; // blake3 hex digest; type alias keeps call sites readable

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Interface,
    Enum,
    Const,
    Module,
    TypeAlias,
}

impl SymbolKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Method => "method",
            SymbolKind::Class => "class",
            SymbolKind::Interface => "interface",
            SymbolKind::Enum => "enum",
            SymbolKind::Const => "const",
            SymbolKind::Module => "module",
            SymbolKind::TypeAlias => "type_alias",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "method" => SymbolKind::Method,
            "class" => SymbolKind::Class,
            "interface" => SymbolKind::Interface,
            "enum" => SymbolKind::Enum,
            "const" => SymbolKind::Const,
            "module" => SymbolKind::Module,
            "type_alias" => SymbolKind::TypeAlias,
            _ => SymbolKind::Function,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Visibility {
    Public,
    Private,
    Internal,
    Unknown,
}

impl Visibility {
    pub fn as_str(&self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Private => "private",
            Visibility::Internal => "internal",
            Visibility::Unknown => "unknown",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "public" => Visibility::Public,
            "private" => Visibility::Private,
            "internal" => Visibility::Internal,
            _ => Visibility::Unknown,
        }
    }
}

/// Syntactic side-effect flags (ARCHITECTURE.md §4.1). Detected by a
/// per-language, best-effort call-name heuristic — not proof, but useful
/// signal for `explain`. Stored as a sorted comma-joined string; small and
/// stable enough that a real bitflag type isn't worth it yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EffectSet {
    pub io: bool,
    pub net: bool,
    pub db: bool,
    pub env: bool,
    pub process: bool,
    pub global_mut: bool,
}

impl EffectSet {
    pub fn is_empty(&self) -> bool {
        !(self.io || self.net || self.db || self.env || self.process || self.global_mut)
    }

    pub fn to_db_string(&self) -> String {
        let mut parts = Vec::new();
        if self.io {
            parts.push("io");
        }
        if self.net {
            parts.push("net");
        }
        if self.db {
            parts.push("db");
        }
        if self.env {
            parts.push("env");
        }
        if self.process {
            parts.push("process");
        }
        if self.global_mut {
            parts.push("global_mut");
        }
        parts.join(",")
    }

    pub fn from_db_string(s: &str) -> Self {
        let mut e = EffectSet::default();
        for part in s.split(',') {
            match part {
                "io" => e.io = true,
                "net" => e.net = true,
                "db" => e.db = true,
                "env" => e.env = true,
                "process" => e.process = true,
                "global_mut" => e.global_mut = true,
                _ => {}
            }
        }
        e
    }
}

/// A decorator/annotation/modifier, kept typed rather than swallowed
/// (docs/language-notes: Python decorators, Java annotations, C# attributes
/// all map here — SOLID LSP: no per-language escape hatch downstream).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attr {
    pub name: String,
    pub type_only: bool, // e.g. import only reachable under `if TYPE_CHECKING:`
}

#[derive(Debug, Clone, Serialize)]
pub struct Span {
    pub file: String, // repo-relative path, matches store::FileRecord::path
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum EdgeKind {
    Calls,
    Imports,
    Extends,
    Implements,
    Instantiates,
    Reads,
    Writes,
}

impl EdgeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            EdgeKind::Calls => "calls",
            EdgeKind::Imports => "imports",
            EdgeKind::Extends => "extends",
            EdgeKind::Implements => "implements",
            EdgeKind::Instantiates => "instantiates",
            EdgeKind::Reads => "reads",
            EdgeKind::Writes => "writes",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "imports" => EdgeKind::Imports,
            "extends" => EdgeKind::Extends,
            "implements" => EdgeKind::Implements,
            "instantiates" => EdgeKind::Instantiates,
            "reads" => EdgeKind::Reads,
            "writes" => EdgeKind::Writes,
            _ => EdgeKind::Calls,
        }
    }
}

/// ARCHITECTURE.md §4.3 — the honesty mechanism. `Guess` must never be
/// silently upgraded to look like `Exact` anywhere in render/.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Confidence {
    Guess,
    Likely,
    Exact,
}

impl Confidence {
    pub fn as_str(&self) -> &'static str {
        match self {
            Confidence::Exact => "exact",
            Confidence::Likely => "likely",
            Confidence::Guess => "guess",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "exact" => Confidence::Exact,
            "likely" => Confidence::Likely,
            _ => Confidence::Guess,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Edge {
    pub src: SymbolId,
    pub dst: SymbolId,
    pub kind: EdgeKind,
    pub confidence: Confidence,
    pub via: Option<Span>,
}

/// ARCHITECTURE.md §3, §7 (DIP) — `src/query/` depends on this trait, never
/// on `rusqlite` directly, so the query layer is testable with no SQLite
/// present in the test binary.
pub trait GraphStore {
    fn upsert_symbol(&self, symbol: &Symbol) -> anyhow::Result<()>;
    fn upsert_edge(&self, edge: &Edge) -> anyhow::Result<()>;
    /// Removes every symbol whose *only* spans are in `file` (cascades to
    /// that symbol's own edges/spans). A symbol with spans in other files
    /// too (partial class, Phase 3+) keeps its remaining spans.
    fn clear_file(&self, file: &str) -> anyhow::Result<()>;

    fn find_by_name(&self, name: &str) -> anyhow::Result<Vec<Symbol>>;
    #[allow(dead_code)] // reserved: a direct by-id lookup for a future consumer (e.g. an `/api/symbol/:id` route) that already holds an id from an edge rather than a name to search by
    fn get(&self, id: &SymbolId) -> anyhow::Result<Option<Symbol>>;
    fn callers(&self, id: &SymbolId) -> anyhow::Result<Vec<(Edge, Symbol)>>;
    fn callees(&self, id: &SymbolId) -> anyhow::Result<Vec<(Edge, Symbol)>>;
    /// Symbols whose module is exactly `module_path` (not a prefix) —
    /// the module's direct, undelegated definitions. Used to resolve an
    /// import target's specific member (ARCHITECTURE.md §6) and as the
    /// base case of the re-export chase (docs/language-notes/python.md).
    fn symbols_in_module(&self, module_path: &str) -> anyhow::Result<Vec<Symbol>>;

    /// Per-binding import record (one row per name a file's imports bind
    /// locally, not one per statement — `from x import a, b as c` is two
    /// rows). `module` is the *resolved* target when known, else the raw
    /// text. `member` is the original (pre-alias) name for a from-import,
    /// `None` for a plain `import module` binding.
    fn upsert_import_binding(&self, binding: &ImportBinding) -> anyhow::Result<()>;
    fn clear_imports_of_file(&self, file: &str) -> anyhow::Result<()>;
    /// The binding a specific file gives a specific local name, if any —
    /// the lookup the re-export chase walks one hop at a time.
    fn find_import_binding(
        &self,
        file: &str,
        local_name: &str,
    ) -> anyhow::Result<Option<ImportBinding>>;
    fn wildcard_imports_of(&self, file: &str) -> anyhow::Result<Vec<ImportBinding>>;
}

#[derive(Debug, Clone)]
pub struct ImportBinding {
    pub file: String,
    pub local_name: Option<String>, // None only for wildcard rows
    pub module: String,
    pub member: Option<String>,
    pub wildcard: bool,
    pub confidence: Confidence,
}
