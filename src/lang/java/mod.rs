//! Java `SyntaxExtractor` + `ImportResolver` (ARCHITECTURE.md §3), split by
//! concern the same way as `python/` and `javascript/`.
//!
//! Edge cases from docs/language-notes/java.md and how each is handled:
//! - Package ↔ directory mapping: **not** read from the file's own
//!   `package` declaration (the extraction traits take a path, not file
//!   content — ARCHITECTURE.md's `SyntaxExtractor` signature is
//!   deliberately per-file-pure with no project I/O). `module_path_for`
//!   instead derives the package from the directory path, stripping a
//!   conventional Maven/Gradle `src/main/java`/`src/test/java` prefix if
//!   present. Right for the standard layout the large majority of real
//!   Java projects use; a non-standard layout (or a `package` statement
//!   that doesn't match its directory — legal but unusual) will produce a
//!   wrong module path. Documented gap, not a silent one.
//! - Nested/inner classes: any `class_declaration` (etc.) inside another
//!   type's body becomes a definition whose `container` chain includes the
//!   outer type — handled automatically by the same container-chain
//!   mechanism as Python's nested classes, no special code.
//! - Anonymous classes (`new Foo() { ... }`): the anonymous body isn't
//!   walked as a class definition — `object_creation_expression`'s
//!   trailing `class_body` is simply not descended into as a type.
//!   Documented gap: methods overridden anonymously aren't extracted.
//! - Overloads (same name, different signature): `arity`/`param_hash`
//!   stay `None` for now (matching Python's v1 scope) — two overloads of
//!   the same method currently collide into one flat `by_name` bucket at
//!   file-scope resolution, which is a known imprecision, not a crash (it
//!   degrades to `Guess` among the overloads, never a wrong `Exact`).
//! - Static imports: extracted but not resolved to their specific member
//!   (see `imports.rs`) — produces no edge, not a wrong one.
//! - Records: modeled as `Class` (no distinct `SymbolKind` for records in
//!   v1 — same simplification TS's `enum`/`interface` internals get).
//! - Annotations: captured as `Attr`s, same treatment as Python decorators.
//! - Multiple top-level types per file: handled automatically — every
//!   top-level `class_declaration`/etc. gets `container == ""` and its own
//!   `name`, so distinct top-level types in one file never collide.
//! - Same-package visibility without an import: Java doesn't require
//!   importing a class from the same package, but Idari doesn't special-
//!   case this — such a call resolves via the generic project-wide
//!   bare-name tier (`Likely`/`Guess`) in `src/index.rs`, never `Exact`,
//!   even though the language guarantees it unambiguously. Confidence is
//!   undersold here, never oversold — consistent with the rest of the
//!   codebase's honesty rule.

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
