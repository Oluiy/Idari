//! Python `SyntaxExtractor` + `ImportResolver` (ARCHITECTURE.md §3).
//!
//! Split by concern rather than kept as one file (matching `javascript/`'s
//! layout): `walker` holds the shared traversal state and the single
//! dispatch point (`walk_node`); `definitions`, `imports`, and `refs` each
//! own one kind of thing they produce and don't know how they're reached;
//! `resolver` is the project-aware `ImportResolver`.
//!
//! Edge cases from docs/language-notes/python.md and how each is handled:
//!
//! - Relative imports / `__init__.py` packages: `PythonResolver` inspects
//!   whether the importing file is itself an `__init__.py` (via `ctx`) to
//!   compute "current package" before applying `relative_level` dots.
//! - Namespace packages (no `__init__.py`): `module_path_for` derives the
//!   dotted path purely from directory structure, never checking for
//!   `__init__.py`'s existence.
//! - `__init__.py` re-export chains: not resolved here — `resolve_module`
//!   only resolves the *module*; chasing a specific re-exported *name*
//!   through a chain of imports is generic across languages and lives in
//!   `src/index.rs` (`resolve_name_in_module`), using the per-binding
//!   `imports_raw` rows this file populates.
//! - `__all__`: parsed from a top-level `__all__ = [...]` assignment and
//!   attached as `Attr`s (prefixed `__all__::`) on the synthetic per-file
//!   Module definition — reuses `Definition.attrs` rather than a new type.
//! - Conditional / function-local imports: the walker recurses into every
//!   block regardless of nesting, so `import` inside `if`/`try`/a function
//!   body is captured the same as a module-level one.
//! - `if TYPE_CHECKING:` blocks: detected by scanning the `if` condition's
//!   text for `TYPE_CHECKING`; imports found while inside such a block are
//!   flagged `type_only`.
//! - Decorators: captured as `Attr`s (dotted name only, arguments dropped)
//!   on the decorated definition, and also walked as ordinary expressions
//!   so a decorator call like `@app.route(...)` still yields a `Calls` ref.
//! - `getattr`/`eval`/dynamic dispatch: a call whose function expression
//!   isn't a plain identifier/attribute chain has no `dotted_chain`, so its
//!   `RawRef` is marked `resolvable: false` and the indexer never turns it
//!   into a fabricated edge — this is *how* "never silently guess" is
//!   satisfied for this case, not a special-cased name list.
//! - `sys.path` mutation: not solved (ARCHITECTURE.md: documented limit,
//!   not special-cased).
//! - Star imports without `__all__`: handled in `src/index.rs`'s module
//!   public-surface computation (falls back to non-underscore top-level
//!   names), not here.
//!
//! Known Phase 2 simplifications (revisit if real use shows they matter):
//! - Reference resolution treats "file scope" as *all* definitions in the
//!   file by bare name, not true lexical scoping — a local variable
//!   shadowing an outer function name isn't distinguished. Multi-segment
//!   chains (`self.foo()`, `obj.method()`) are resolved by their *last*
//!   segment only, capped at `Likely` confidence, since resolving the
//!   receiver's type is real type inference and out of scope (docs/NON-GOALS.md).
//! - `arity`/`param_hash` are always `None` for Python — Python has no
//!   overload-based identity (docs/language-notes/python.md).

mod definitions;
mod imports;
mod refs;
mod resolver;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::PythonResolver;

/// Reads Python files: definitions, imports and references.
pub struct PythonExtractor;

/// `pkg/sub/__init__.py` -> `pkg.sub`; `pkg/sub/mod.py` -> `pkg.sub.mod`;
/// top-level `foo.py` -> `foo`. Presence of `__init__.py` is irrelevant to
/// this mapping (namespace packages work the same way).
pub fn module_path_for(rel_path: &str) -> String {
    let no_ext = rel_path
        .rsplit_once('.')
        .map(|(base, _)| base)
        .unwrap_or(rel_path);
    let parts: Vec<&str> = no_ext.split('/').collect();
    let parts: Vec<&str> = match parts.as_slice() {
        [.., last] if *last == "__init__" => parts[..parts.len() - 1].to_vec(),
        _ => parts,
    };
    parts.join(".")
}

impl SyntaxExtractor for PythonExtractor {
    fn language(&self) -> Lang {
        Lang::Python
    }

    fn parse(&self, src: &str, _file: &str) -> Option<Tree> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_python::LANGUAGE.into())
            .ok()?;
        parser.parse(src, None)
    }

    fn definitions(&self, tree: &Tree, src: &str, file: &str) -> Vec<Definition> {
        walker::walk(tree, src, file).defs
    }
    fn imports(&self, tree: &Tree, src: &str, file: &str) -> Vec<RawImport> {
        walker::walk(tree, src, file).imports
    }
    fn references(&self, tree: &Tree, src: &str, file: &str) -> Vec<RawRef> {
        walker::walk(tree, src, file).refs
    }
}
