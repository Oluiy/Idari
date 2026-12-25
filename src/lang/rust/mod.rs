//! Rust extraction and import resolution, split by concern like the other
//! languages.
//!
//! How the edge cases in docs/language-notes/rust.md are handled:
//! - Files map to modules by path: `src/lib.rs`/`src/main.rs` is `crate`,
//!   `src/a/mod.rs` and `src/a.rs` are `crate::a`. `mod` declarations aren't
//!   read, so `#[path = "…"]` modules and files never `mod`-ed in come out wrong.
//! - An `impl` block is a container, not a symbol: its `fn`s become the type's
//!   methods.
//! - `function_item` is used for free functions and methods alike, so the
//!   walker tracks whether it's inside a type.
//! - `impl Trait for Type` emits an `Implements` edge.
//! - `use a::{b, c::{d, e}}` becomes one `RawImport` per name.
//! - A bare path is a local module if one is in scope (`mod resolver;`), else
//!   a third-party crate. In a 2015-edition crate some local paths show as
//!   external.
//! - Building a type without a call (`Foo { .. }`, a unit struct as a value,
//!   a derived `Foo::default()`) is recorded as `Instantiates`.
//! - Macros aren't read: a macro isn't a symbol, a macro call isn't a call, and
//!   code a macro generates is invisible.
//! - Enum variants and struct fields aren't separate symbols.

mod definitions;
mod imports;
mod refs;
mod resolver;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::RustResolver;

/// Reads Rust files: definitions, `use`s and references.
pub struct RustExtractor;

/// `src/lib.rs` -> `crate`; `src/a/mod.rs` -> `crate::a`;
/// `src/a/b.rs` -> `crate::a::b`. A file outside `src/` keeps its
/// directory path under `crate` so it still lands somewhere sensible
/// (build scripts, `tests/`, `examples/`) rather than colliding at the
/// root.
pub fn module_path_for(rel_path: &str) -> String {
    let no_ext = rel_path.strip_suffix(".rs").unwrap_or(rel_path);
    let mut parts: Vec<&str> = no_ext.split('/').filter(|s| !s.is_empty()).collect();

    // A leading `src/` is the crate root marker, not a module segment.
    if parts.first() == Some(&"src") {
        parts.remove(0);
    }

    match parts.last() {
        // `lib.rs`/`main.rs` at the crate root *are* the crate.
        Some(&"lib") | Some(&"main") if parts.len() == 1 => return "crate".to_string(),
        // `a/mod.rs` is the module `a`, not `a::mod`.
        Some(&"mod") => {
            parts.pop();
        }
        _ => {}
    }

    if parts.is_empty() {
        "crate".to_string()
    } else {
        format!("crate::{}", parts.join("::"))
    }
}

impl SyntaxExtractor for RustExtractor {
    fn language(&self) -> Lang {
        Lang::Rust
    }

    fn parse(&self, src: &str, _file: &str) -> Option<Tree> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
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

#[cfg(test)]
mod rust_tests;
