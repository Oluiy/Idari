//! C# `SyntaxExtractor` + `ImportResolver` (ARCHITECTURE.md §3), split by
//! concern the same way as `python/`, `javascript/`, and `java/`.
//!
//! Edge cases from docs/language-notes/csharp.md and how each is handled:
//! - **Namespaces that don't match folders**: `module_path_for` derives the
//!   namespace from the directory path — same limitation as Java's
//!   Maven-convention heuristic, but *less* reliable here, since C#
//!   namespace/folder mismatches (a `RootNamespace` project setting, or
//!   older codebases that never bothered aligning them) are common, not
//!   the exception. This is the most likely reason a real C# repo's
//!   cross-file resolution comes out wrong; the honest fix is reading the
//!   file's actual `namespace` declaration, which needs project-aware
//!   extraction the current `SyntaxExtractor` trait deliberately doesn't
//!   allow (ARCHITECTURE.md's per-file-pure rule) — revisit if this proves
//!   costly in practice.
//! - **Partial classes**: *not* special-cased at all — a `partial class
//!   Foo` in this file and another in a sibling file (same directory, so
//!   same derived namespace) extract to `Definition`s with identical
//!   identity, get the same `SymbolId` in `src/index.rs`, and
//!   `Store::upsert_symbol` merges their spans (fixed alongside this
//!   language: it used to delete *all* of a symbol's spans on every write,
//!   which would have made one partial piece overwrite the other every
//!   time either file was re-indexed). See `definitions.rs`'s doc comment.
//! - Extension methods: extracted as ordinary static methods (`this` first
//!   parameter isn't given special treatment) — a call site using extension
//!   syntax (`x.Method()`) still resolves the normal way, since Idari
//!   never inspects parameter types to begin with.
//! - `global using`: extracted identically to a non-global `using` — its
//!   project-wide-without-repeating effect isn't modeled (`imports.rs`).
//! - Top-level statements (a `Program.cs` with no `Main` method): its
//!   `global_statement`s aren't specially collected into a synthetic
//!   `Main` — they just aren't visited as a distinct definition (the
//!   per-file synthetic `Module` symbol still captures top-level effects,
//!   same as every other language).
//! - Properties vs. fields: both extracted as `Const` — v1 doesn't
//!   distinguish "has getter/setter logic" from "is a plain value".
//! - `.csproj`/`.sln` project references: not read. Multi-project
//!   solutions are indexed as one flat file tree; a type in project A
//!   referencing project B still resolves fine (namespace-based lookup
//!   doesn't care about project boundaries) but there's no notion of
//!   "which project owns this file" for future features that might want it.
//! - Base list ambiguity (base class vs. interfaces): C#'s grammar doesn't
//!   distinguish them positionally beyond convention — every `base_list`
//!   entry is emitted as `Extends` (`definitions.rs`), not guessed at.

mod definitions;
mod imports;
mod refs;
mod resolver;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::CSharpResolver;

pub struct CSharpExtractor;

/// Directory-path heuristic (see module doc for why this — not the actual
/// `namespace` declaration — is the source of the module path).
pub fn module_path_for(rel_path: &str) -> String {
    let no_ext = rel_path.strip_suffix(".cs").unwrap_or(rel_path);
    let parts: Vec<&str> = no_ext.split('/').collect();
    match parts.split_last() {
        Some((_, dirs)) => dirs.join("."),
        None => String::new(),
    }
}

impl SyntaxExtractor for CSharpExtractor {
    fn language(&self) -> Lang {
        Lang::CSharp
    }

    fn parse(&self, src: &str, _file: &str) -> Option<Tree> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_c_sharp::LANGUAGE.into())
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
