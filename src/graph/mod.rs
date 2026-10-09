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

/// What a symbol is. Every language's constructs map onto these (a Rust struct is a `Class`, a
/// trait an `Interface`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Interface,
    Enum,
    Const,
    /// A property (`public int Count { get; set; }`): a data member.
    Property,
    /// A field of a type (`private readonly IRepo _repo;`): a data member.
    Field,
    Module,
    TypeAlias,
}

impl SymbolKind {
    /// Holds a value rather than running code: a constant, field or
    /// property. Where a shared instance or a lookup table can live.
    pub fn is_value(&self) -> bool {
        matches!(
            self,
            SymbolKind::Const | SymbolKind::Property | SymbolKind::Field
        )
    }

    /// The name stored in the database.
    pub fn as_str(&self) -> &'static str {
        match self {
            SymbolKind::Property => "property",
            SymbolKind::Field => "field",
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

    /// The reverse of `as_str`; unknown names read as a function.
    pub fn from_str(s: &str) -> Self {
        match s {
            "method" => SymbolKind::Method,
            "class" => SymbolKind::Class,
            "interface" => SymbolKind::Interface,
            "enum" => SymbolKind::Enum,
            "const" => SymbolKind::Const,
            "property" => SymbolKind::Property,
            "field" => SymbolKind::Field,
            "module" => SymbolKind::Module,
            "type_alias" => SymbolKind::TypeAlias,
            _ => SymbolKind::Function,
        }
    }
}

/// Who can use a symbol, as declared (`pub`, `private`, …), or `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Visibility {
    Public,
    Private,
    Internal,
    Unknown,
}

impl Visibility {
    /// The name stored in the database.
    pub fn as_str(&self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Private => "private",
            Visibility::Internal => "internal",
            Visibility::Unknown => "unknown",
        }
    }
    /// The reverse of `as_str`.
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
    /// Human labels of the effects present, in a fixed order. The one
    /// vocabulary `explain`, `changes` and effect tracing all share.
    pub fn labels(&self) -> Vec<&'static str> {
        [
            (self.io, "file I/O"),
            (self.net, "network"),
            (self.db, "database"),
            (self.env, "environment"),
            (self.process, "subprocess"),
            (self.global_mut, "mutates globals"),
        ]
        .into_iter()
        .filter_map(|(on, label)| on.then_some(label))
        .collect()
    }

    /// The effects as a comma-separated list (`io,db`), how they're stored.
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

    /// The reverse of `to_db_string`.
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

/// Attribute/decorator names that map an HTTP route onto the symbol:
/// ASP.NET (`[HttpGet]`, `[Route]`), Spring (`@GetMapping`), and the
/// verb-named decorators of Flask/FastAPI/Express-style routers
/// (`@app.get`, `@router.post`).
const ROUTE_ATTRS: &[&str] = &[
    "HttpGet",
    "HttpPost",
    "HttpPut",
    "HttpDelete",
    "HttpPatch",
    "Route",
    "GetMapping",
    "PostMapping",
    "PutMapping",
    "DeleteMapping",
    "PatchMapping",
    "RequestMapping",
    "get",
    "post",
    "put",
    "delete",
    "patch",
    "route",
];

impl Attr {
    /// Does this attribute expose the symbol as an HTTP endpoint?
    pub fn is_route(&self) -> bool {
        let last = self.name.rsplit('.').next().unwrap_or(&self.name);
        let last = last.split('(').next().unwrap_or(last);
        ROUTE_ATTRS.contains(&last)
    }

    /// Attributes Idari adds to *describe* a symbol, as opposed to ones
    /// that mean something invokes it without a visible call (a decorator,
    /// `#[test]`, `impl Trait`). Only the latter keep a symbol off `map`'s
    /// dead-code list. Add new descriptive tags here.
    pub fn is_informational(&self) -> bool {
        self.name == "fluent"
            || self.name == "lazy-init"
            || self.name.starts_with("delegates:")
            || self.name.starts_with("entries:")
            || self.name.starts_with("subscribes:")
            || self.name.starts_with("notifies:")
    }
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

/// How one symbol uses another: calls it, imports it, extends it, …
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum EdgeKind {
    Calls,
    Imports,
    Extends,
    Implements,
    Instantiates,
    /// `src` holds a collection of `dst` values (`Vec<Box<dyn Notifier>>`,
    /// `List<Listener>`, `Handler[]`). A list of an interface is how a
    /// codebase runs *all* of a family rather than picking one.
    Collects,
    /// `src` stores a reference to function `dst` in a lookup table
    /// (`{"index": index.run}`), to be called later by key.
    Registers,
    /// `src` uses function `dst` as a value without calling it: passed as
    /// an argument (`items.map(fn)`), stored in an object (`appliesTo:
    /// servesHttp`), returned. A real use, so `dst` isn't dead code.
    References,
    Reads,
    Writes,
}

impl EdgeKind {
    /// The name stored in the database.
    pub fn as_str(&self) -> &'static str {
        match self {
            EdgeKind::Calls => "calls",
            EdgeKind::Imports => "imports",
            EdgeKind::Extends => "extends",
            EdgeKind::Implements => "implements",
            EdgeKind::Instantiates => "instantiates",
            EdgeKind::Collects => "collects",
            EdgeKind::Registers => "registers",
            EdgeKind::References => "references",
            EdgeKind::Reads => "reads",
            EdgeKind::Writes => "writes",
        }
    }
    /// The reverse of `as_str`.
    pub fn from_str(s: &str) -> Self {
        match s {
            "imports" => EdgeKind::Imports,
            "extends" => EdgeKind::Extends,
            "implements" => EdgeKind::Implements,
            "instantiates" => EdgeKind::Instantiates,
            "collects" => EdgeKind::Collects,
            "registers" => EdgeKind::Registers,
            "references" => EdgeKind::References,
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
    /// The name stored in the database (and shown as a tag).
    pub fn as_str(&self) -> &'static str {
        match self {
            Confidence::Exact => "exact",
            Confidence::Likely => "likely",
            Confidence::Guess => "guess",
        }
    }
    /// The reverse of `as_str`.
    pub fn from_str(s: &str) -> Self {
        match s {
            "exact" => Confidence::Exact,
            "likely" => Confidence::Likely,
            _ => Confidence::Guess,
        }
    }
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

/// ARCHITECTURE.md §3, §7 (DIP) — `src/query/` depends on this trait, never
/// on `rusqlite` directly, so the query layer is testable with no SQLite
/// present in the test binary.
pub trait GraphStore {
    /// Adds a symbol, or updates it if its id already exists.
    fn upsert_symbol(&self, symbol: &Symbol) -> anyhow::Result<()>;
    /// Adds an edge (duplicates are ignored).
    fn upsert_edge(&self, edge: &Edge) -> anyhow::Result<()>;
    /// Removes every symbol whose *only* spans are in `file` (cascades to
    /// that symbol's own edges/spans). A symbol with spans in other files
    /// too (partial class, Phase 3+) keeps its remaining spans.
    fn clear_file(&self, file: &str) -> anyhow::Result<()>;

    /// Every symbol with this exact bare name.
    fn find_by_name(&self, name: &str) -> anyhow::Result<Vec<Symbol>>;
    /// The symbol with this id, if it exists.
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
