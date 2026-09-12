//! Language identification and the two traits from ARCHITECTURE.md §3.
//!
//! Split deliberately in two (ISP, ARCHITECTURE.md §7): `SyntaxExtractor` is
//! pure and per-file; `ImportResolver` needs whole-project context. Adding a
//! language means adding a file here and a registry line — nothing above
//! this module may change (OCP, ARCHITECTURE.md §7).

pub mod csharp;
pub mod java;
pub mod javascript;
pub mod python;

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

use tree_sitter::Tree;

use crate::graph::{Attr, Confidence, EdgeKind, EffectSet, Span, SymbolKind, Visibility};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Python,
    JavaScript,
    TypeScript,
    Java,
    CSharp,
}

impl Lang {
    /// Deliberately not guessed at for ambiguous extensions — only
    /// extensions unambiguous for the v1 target set are recognized.
    /// `.jsx`/`.tsx` map to JS/TS since JSX is a superset the same
    /// grammar's tolerant enough to parse (see docs/language-notes).
    pub fn from_extension(ext: &str) -> Option<Lang> {
        match ext {
            "py" | "pyi" => Some(Lang::Python),
            "js" | "jsx" | "mjs" | "cjs" => Some(Lang::JavaScript),
            "ts" | "tsx" | "mts" | "cts" => Some(Lang::TypeScript),
            "java" => Some(Lang::Java),
            "cs" => Some(Lang::CSharp),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Lang::Python => "python",
            Lang::JavaScript => "javascript",
            Lang::TypeScript => "typescript",
            Lang::Java => "java",
            Lang::CSharp => "csharp",
        }
    }

    #[allow(dead_code)] // reserved: a future `--lang` filter flag, or reading `Lang` back out of `files.lang` without a match arm at every call site
    pub fn from_str(s: &str) -> Option<Lang> {
        match s {
            "python" => Some(Lang::Python),
            "javascript" => Some(Lang::JavaScript),
            "typescript" => Some(Lang::TypeScript),
            "java" => Some(Lang::Java),
            "csharp" => Some(Lang::CSharp),
            _ => None,
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A name bound by an import: `import x`, `import x as y`, `from m import x`,
/// `from m import x as y`, or `from m import *` (`wildcard = true`, `name`
/// unused).
#[derive(Debug, Clone)]
pub struct ImportedName {
    pub name: String,
    pub alias: Option<String>,
    pub wildcard: bool,
}

/// One `import`/`from ... import ...` statement, not yet resolved to a file.
/// `container` is the dotted name-chain of the enclosing definition (empty
/// string = module level) — Python allows imports nested in `if`, `try`,
/// or function bodies (docs/language-notes/python.md), so this is captured
/// wherever it textually occurs, not just at module scope.
#[derive(Debug, Clone)]
pub struct RawImport {
    pub module: String,     // dotted path as written, no leading dots
    pub relative_level: u8, // count of leading dots; 0 = absolute
    /// `true` for `from module import ...` (names are members of `module`);
    /// `false` for `import module [as alias]` (names are the local
    /// bindings the statement creates, pointing at `module` itself).
    pub from_import: bool,
    pub names: Vec<ImportedName>,
    pub type_only: bool, // only reachable under `if TYPE_CHECKING:`
    #[allow(dead_code)]
    // reserved: pointing a future diagnostic (an unresolved-import warning) at the statement itself
    pub span: Span,
    pub container: String,
}

/// A call / instantiation / attribute reference, not yet resolved to a
/// symbol.
#[derive(Debug, Clone)]
pub struct RawRef {
    pub chain: Vec<String>, // dotted chain as written, e.g. ["requests", "get"]
    pub kind: EdgeKind,
    pub container: String, // enclosing definition's chain; "" = module level
    pub span: Span,
    /// `false` for dynamic dispatch (`getattr`, `eval`, computed calls) —
    /// such refs are never looked up, always emitted as `Guess`
    /// (ARCHITECTURE.md §4.3).
    pub resolvable: bool,
}

/// One definition extracted from a file. `container` is the dotted
/// name-chain of the enclosing class/function ("" = module level); the
/// indexer resolves it to a `SymbolId` once the whole file has been walked.
#[derive(Debug, Clone)]
pub struct Definition {
    pub name: String,
    pub kind: SymbolKind,
    pub container: String,
    pub arity: Option<u8>,
    pub param_hash: Option<String>,
    pub span: Span,
    pub signature: Option<String>,
    pub doc: Option<String>,
    pub attrs: Vec<Attr>,
    pub visibility: Visibility,
    pub effects: EffectSet,
}

/// Pure, per-file, no I/O, no project context — unit-testable against a
/// bare source string (ARCHITECTURE.md §3).
pub trait SyntaxExtractor: Send + Sync {
    #[allow(dead_code)] // reserved: the registry (extractor_for) already knows the Lang it built each extractor for; kept on the trait for a future consumer that only holds a `Box<dyn SyntaxExtractor>`
    fn language(&self) -> Lang;
    /// `file` is consulted only to pick a grammar *variant* by extension
    /// (TypeScript vs TSX need different grammars; JS/JSX share one) — it
    /// is not a doorway to whole-project state, which stays in
    /// `ImportResolver`.
    fn parse(&self, src: &str, file: &str) -> Option<Tree>;
    /// `file` is a label only (repo-relative path, for `Span`) — passing it
    /// doesn't make this project-aware; no method here may consult the
    /// filesystem or any other file's content.
    fn definitions(&self, tree: &Tree, src: &str, file: &str) -> Vec<Definition>;
    fn imports(&self, tree: &Tree, src: &str, file: &str) -> Vec<RawImport>;
    fn references(&self, tree: &Tree, src: &str, file: &str) -> Vec<RawRef>;
}

/// Whole-project state an `ImportResolver` needs. `modules` maps a dotted
/// module path to the repo-relative file that defines it — built once per
/// `idari index` run from every indexed file of that language, not
/// recomputed per file.
#[derive(Debug, Default)]
pub struct ProjectContext {
    #[allow(dead_code)]
    // reserved: no resolver needs the repo root yet (Java/C# derive paths from `modules` alone), but a future one doing real filesystem probing (e.g. package.json workspaces) will
    pub root: PathBuf,
    pub modules: HashMap<String, String>,
}

/// A single `paths` pattern from `tsconfig.json`'s `compilerOptions.paths`:
/// `"@app/*": ["src/*"]` becomes `PathAlias { prefix: "@app/", suffix: "", targets: ["src/"] }`.
/// Only the single-wildcard form is supported (ARCHITECTURE.md NON-GOALS —
/// this is data-as-config, not a build-tool reimplementation); an exact,
/// wildcard-free pattern is `prefix == pattern, suffix == ""`.
#[derive(Debug, Clone)]
pub struct PathAlias {
    pub prefix: String,
    pub suffix: String,
    pub targets: Vec<String>,
}

pub enum Resolved {
    /// Resolved to an indexed module (dotted path into `ProjectContext::modules`).
    Module(String),
    /// Recognized as a real import but not something Idari indexed
    /// (third-party package) — recorded as an external dependency, not a
    /// dangling edge (ARCHITECTURE.md §6).
    External(String),
    Unresolved,
}

/// Project-aware: maps an import's *module* to a file. Resolving a specific
/// *name* within that module (including re-export chains) is generic across
/// languages and lives in `src/index.rs`.
pub trait ImportResolver: Send + Sync {
    /// Called once per `idari index` run, before any `resolve_module` call,
    /// so a resolver can read whole-project config (`tsconfig.json`,
    /// `.csproj`) that isn't derivable from `ctx.modules` alone. Default
    /// no-op — Python needs nothing beyond the module map.
    fn load_project(
        &mut self,
        _root: &std::path::Path,
        _ctx: &ProjectContext,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    fn resolve_module(
        &self,
        raw: &RawImport,
        from_module: &str,
        ctx: &ProjectContext,
    ) -> (Resolved, Confidence);
}

pub fn extractor_for(lang: Lang) -> Option<Box<dyn SyntaxExtractor>> {
    match lang {
        Lang::Python => Some(Box::new(python::PythonExtractor)),
        Lang::Java => Some(Box::new(java::JavaExtractor)),
        Lang::CSharp => Some(Box::new(csharp::CSharpExtractor)),
        Lang::JavaScript | Lang::TypeScript => Some(Box::new(javascript::JsExtractor)),
    }
}

pub fn resolver_for(lang: Lang) -> Option<Box<dyn ImportResolver>> {
    match lang {
        Lang::Python => Some(Box::new(python::PythonResolver)),
        Lang::Java => Some(Box::new(java::JavaResolver)),
        Lang::CSharp => Some(Box::new(csharp::CSharpResolver)),
        Lang::JavaScript | Lang::TypeScript => Some(Box::new(javascript::JsResolver::default())),
    }
}

/// Module path for a repo-relative file path — inherently per-language
/// (Java/C# derive it from directory structure instead of dots), so this
/// dispatches rather than living in `src/index.rs`.
pub fn module_path_for(lang: Lang, rel_path: &str) -> String {
    match lang {
        Lang::Python => python::module_path_for(rel_path),
        Lang::Java => java::module_path_for(rel_path),
        Lang::CSharp => csharp::module_path_for(rel_path),
        Lang::JavaScript | Lang::TypeScript => javascript::module_path_for(rel_path),
    }
}
