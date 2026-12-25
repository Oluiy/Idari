//! Python extraction and import resolution.
//!
//! Layout: `walker` walks the tree and dispatches; `definitions`, `imports` and
//! `refs` each produce one kind of output; `resolver` resolves imports.
//!
//! How the edge cases in docs/language-notes/python.md are handled:
//! - Relative imports work out the current package, including when the
//!   importing file is itself an `__init__.py`.
//! - Namespace packages (no `__init__.py`): the module path comes from folders
//!   alone.
//! - Re-export chains through `__init__.py` are chased in `index/`, not here.
//! - `__all__` is stored as `__all__::name` attributes on the file's `Module`
//!   symbol.
//! - Imports inside `if`, `try` or a function are found like top-level ones.
//!   Inside `if TYPE_CHECKING:` they're marked `type_only`.
//! - Decorators are kept as `Attr`s and also read as calls, so `@app.route(...)`
//!   is a call.
//! - `getattr`, `eval` and other dynamic calls are marked unresolvable and never
//!   become an edge.
//! - Not handled: `sys.path` changes, and true lexical scope (file scope means
//!   every name in the file).
//! - `self.foo()` and `obj.method()` resolve by the last name only, at most
//!   `Likely`.
//! - Star imports without `__all__` take the names not starting with `_`, in
//!   `index/`.
//! - `arity`/`param_hash` are always `None`: Python has no overloads.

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
