//! The fixed vocabularies of the graph: what a symbol is, who can use it,
//! how two symbols are linked, and how sure Idari is of a link. Each one
//! is stored as the short word its `as_str` returns.

use serde::Serialize;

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
