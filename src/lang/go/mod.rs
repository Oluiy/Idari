//! Go `SyntaxExtractor` + `ImportResolver` (ARCHITECTURE.md §3), split by
//! concern the same way as the other language modules.
//!
//! Edge cases from docs/language-notes/go.md and how each is handled:
//! - **Package = directory**: Go's unit of importable code is the
//!   directory, not the file — every `.go` file in a directory shares one
//!   package. So `module_path_for` is the directory path, and all files in
//!   a package land in the same module automatically, which is what makes
//!   cross-file references *within* a package resolve without any import
//!   at all (Go requires none). No special case needed: they're the same
//!   module, so file-scope's sibling lookup already covers it.
//! - **Methods via receivers**: `func (s *Server) Handle()` attaches
//!   `Handle` to `Server` through a receiver rather than nesting, so the
//!   receiver's type name is dug out and used as the container
//!   (`definitions.rs`) — otherwise every Go method would look like a
//!   free function.
//! - **Import path vs. bound name**: the local name defaults to the path's
//!   last segment, which is convention, not a rule — a package may declare
//!   a name that differs from its directory. An aliased import is exact;
//!   the default case is a documented approximation.
//! - `import _ "x"` (side-effect only) binds nothing and is skipped;
//!   `import . "x"` dumps names into file scope and is modeled as a
//!   wildcard, reusing the same path as Python's `from x import *`.
//! - **`go.mod` module prefix**: import paths are absolute
//!   (`github.com/org/repo/internal/store`); the prefix is read once in
//!   `GoResolver::load_project` and stripped. No go.mod → everything reads
//!   as external, a visible degradation rather than a wrong answer.
//! - **Exported vs. unexported** is a real language rule in Go (leading
//!   uppercase), not a convention, so `Visibility` is exact here — unlike
//!   Python's underscore heuristic.
//! - Deliberately not modeled: interface *satisfaction*. Go interfaces are
//!   structural — a type implements one by having the methods, with
//!   nothing written down to read. Detecting that needs real type
//!   analysis, which NON-GOALS.md rules out, so no `Implements` edges are
//!   emitted for Go rather than guessed at.
//! - Generics (type parameters) are parsed but not modeled as distinct
//!   symbols; a generic function is one symbol, as in every other language
//!   here.

mod definitions;
mod imports;
mod refs;
mod resolver;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::GoResolver;

pub struct GoExtractor;

/// The package's directory, repo-relative — Go's importable unit.
/// `internal/store/db.go` -> `internal/store`; a root-level `main.go` ->
/// `""` (the root package).
pub fn module_path_for(rel_path: &str) -> String {
    match rel_path.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => String::new(),
    }
}

impl SyntaxExtractor for GoExtractor {
    fn language(&self) -> Lang {
        Lang::Go
    }

    fn parse(&self, src: &str, _file: &str) -> Option<Tree> {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_go::LANGUAGE.into()).ok()?;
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

#[cfg(test)]
mod tests {
    use super::module_path_for;

    #[test]
    fn package_is_the_directory() {
        assert_eq!(module_path_for("internal/store/db.go"), "internal/store");
        assert_eq!(module_path_for("main.go"), "");
    }
}
