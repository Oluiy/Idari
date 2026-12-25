//! Go extraction and import resolution, split by concern like the other
//! languages.
//!
//! How the edge cases in docs/language-notes/go.md are handled:
//! - A package is a folder, so all its files share one module and can call each
//!   other without imports.
//! - Methods (`func (s *Server) Handle()`) get the receiver's type as their
//!   container (`definitions.rs`).
//! - An import's local name is the path's last part unless aliased. A package
//!   may declare a different name, so the default is an approximation.
//! - `import _ "x"` binds nothing and is skipped; `import . "x"` is a wildcard.
//! - The `go.mod` module prefix is stripped from import paths. Without a
//!   `go.mod`, every import is external.
//! - Visibility is exact: Go's rule is a leading uppercase letter.
//! - No `Implements` edges: a Go type satisfies an interface by having its
//!   methods, with nothing written down. `query::patterns` matches method sets
//!   instead.
//! - A generic function is one symbol.

mod definitions;
mod imports;
mod refs;
mod resolver;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::GoResolver;

/// Reads Go files: definitions, imports and references.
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
mod go_tests;
