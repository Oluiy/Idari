//! Java extraction and import resolution, split by concern like the other
//! languages.
//!
//! How the edge cases in docs/language-notes/java.md are handled:
//! - The package comes from the folder, minus a `src/main/java` or
//!   `src/test/java` prefix, not from the `package` line. A file whose
//!   `package` line doesn't match its folder gets a wrong module.
//! - Nested classes get the outer class as their container.
//! - Anonymous classes (`new Foo() { ... }`) aren't read, so their methods are
//!   missing.
//! - Overloads aren't told apart yet (`arity`/`param_hash` are `None`). A call
//!   to one comes out as a `Guess` among them, never a wrong `Exact`.
//! - Static imports are read but not linked to their member.
//! - Records are `Class`. Annotations are kept as `Attr`s.
//! - Several top-level types in one file each get their own symbol.
//! - A same-package call needs no import in Java, but here it resolves by the
//!   project-wide name search, so it's `Likely` or `Guess`, never `Exact`.

mod definitions;
mod imports;
mod receivers;
mod refs;
mod resolver;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::JavaResolver;

/// Reads Java files: definitions, imports and references.
pub struct JavaExtractor;

/// `src/main/java/com/example/Foo.java` -> `com.example`;
/// `com/example/Foo.java` (no Maven prefix) -> `com.example` (the whole
/// directory path is assumed to mirror the package, the fallback for
/// non-Maven layouts).
pub fn module_path_for(rel_path: &str) -> String {
    let no_ext = rel_path.strip_suffix(".java").unwrap_or(rel_path);
    let parts: Vec<&str> = no_ext.split('/').collect();
    let Some((_, rest)) = parts.split_last() else {
        return String::new();
    }; // drop the filename itself
    let dirs: Vec<&str> = rest.to_vec();

    for marker in [["src", "main", "java"], ["src", "test", "java"]] {
        if let Some(pos) = dirs.windows(3).position(|w| w == marker) {
            return dirs[pos + 3..].join(".");
        }
    }
    dirs.join(".")
}

impl SyntaxExtractor for JavaExtractor {
    fn language(&self) -> Lang {
        Lang::Java
    }

    fn parse(&self, src: &str, _file: &str) -> Option<Tree> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_java::LANGUAGE.into())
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
