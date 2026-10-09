//! C# `SyntaxExtractor` + `ImportResolver` (ARCHITECTURE.md §3), split by
//! concern the same way as `python/`, `javascript/`, and `java/`.
//!
//! Edge cases from docs/language-notes/csharp.md and how each is handled:
//! - **Module = the declared namespace** (`declared_namespace`), not the
//!   folder: `using A.B;` names a namespace, and folders only match
//!   namespaces by luck (from the right directory, with no `RootNamespace`
//!   override). Folder-based names once made every `using` fail when run
//!   from a repo root. `module_path_for` (the folder) is only the fallback
//!   for a file declaring no namespace. `using` doesn't re-export, so
//!   names aren't chased through a namespace's imports
//!   (`CSharpResolver::imports_reexport`).
//! - **Two path-heuristic footguns in the fallback**, found dogfooding
//!   against a real .NET monorepo, both handled in `module_path_for`:
//!   1. A bare `src`/`test`/`tests` directory (case-insensitive) is a
//!      build-layout wrapper, not a namespace segment — dropped outright,
//!      the same idea as Java's Maven-prefix stripping, just less rigidly
//!      positioned since .NET has no one fixed convention for where it
//!      appears.
//!   2. .NET commonly names a project directory `<Parent>.<Layer>` (e.g.
//!      `IdentityService/IdentityService.Application/`) — naively joining
//!      directory names with dots doubles the repeated part into
//!      `IdentityService.IdentityService.Application`. Fixed by splitting
//!      each directory on `.` too and dropping a leading sub-segment that
//!      repeats the immediately preceding one, not by string-matching
//!      "look for a duplicate anywhere" (which risks collapsing a
//!      genuinely-repeated but unrelated directory name).
//! - **Partial classes**: *not* special-cased at all — a `partial class
//!   Foo` in this file and another in any file declaring the same
//!   namespace extract to `Definition`s with identical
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
//! - Properties and fields are `Property`/`Field` (a `const` field stays
//!   `Const`), with their type kept in the signature.
//! - Calls through injected fields (`_svc.Run()`) are read by the field's
//!   declared type (`receivers.rs`).
//! - `.csproj` project references: read by `projects.rs`. A file only sees
//!   its own project and the ones it references (transitively), so two
//!   services that each define `IEntity` are never matched to each other.
//! - Base list ambiguity (base class vs. interfaces): C#'s grammar doesn't
//!   distinguish them positionally beyond convention — every `base_list`
//!   entry is emitted as `Extends` (`definitions.rs`), not guessed at.

mod definitions;
mod imports;
mod projects;
mod receivers;
mod refs;
mod resolver;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::CSharpResolver;

/// Reads C# files: definitions, `using`s and references.
pub struct CSharpExtractor;

/// The namespace a C# file declares: `namespace A.B { ... }` or file-scoped
/// `namespace A.B;` (the first one; a nested `namespace C` inside it makes
/// `A.B.C`). This, not the folder, is what `using A.B;` names, so a
/// file's module is its namespace. Folder paths only line up with
/// namespaces when Idari happens to run from the right directory: run from
/// the repo root, `backend/Svc/...` never matched `using Svc...;`, and every
/// `using` silently resolved to nothing. A plain text scan (no parse), so
/// every file's namespace is known before any file is resolved.
pub fn declared_namespace(src: &str) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    let mut depth = 0usize; // brace depth, to tell a nested namespace apart
    let mut ns_depth: Option<usize> = None;
    for line in src.lines() {
        let t = line.trim();
        if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
            continue;
        }
        if let Some(rest) = t.strip_prefix("namespace ") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
                .collect();
            if !name.is_empty() {
                let nested = ns_depth.is_some_and(|d| depth > d);
                if found.is_empty() || nested {
                    found.push(name);
                    ns_depth = Some(depth);
                }
                // `namespace A.B;` covers the whole file: nothing to nest.
                if rest.trim_end().ends_with(';') {
                    break;
                }
            }
        }
        depth += t.matches('{').count();
        depth = depth.saturating_sub(t.matches('}').count());
    }
    (!found.is_empty()).then(|| found.join("."))
}

/// Fallback module path from the folder, for a file declaring no namespace
/// (top-level statements in `Program.cs`). Starts at the project folder,
/// the first dotted directory (`IdentityService.Api/`), because a project's
/// default root namespace is its name: without that, `backend/Svc/Svc.Api/
/// Program.cs` became a `backend` module apart from the service it's in.
pub fn module_path_for(rel_path: &str) -> String {
    let no_ext = rel_path.strip_suffix(".cs").unwrap_or(rel_path);
    let parts: Vec<&str> = no_ext.split('/').collect();
    let Some((_, dirs)) = parts.split_last() else {
        return String::new();
    };
    let dirs = match dirs.iter().position(|d| d.contains('.')) {
        Some(project) => &dirs[project..],
        None => dirs,
    };

    let mut segments: Vec<&str> = Vec::new();
    for &dir in dirs {
        if dir.eq_ignore_ascii_case("src")
            || dir.eq_ignore_ascii_case("test")
            || dir.eq_ignore_ascii_case("tests")
        {
            continue; // build-layout wrapper, not a namespace segment
        }
        let sub: Vec<&str> = dir.split('.').collect();
        // Only a *dotted* directory name (sub.len() > 1) can be the
        // "<Parent>.<Layer>" naming pattern this targets — a plain,
        // undotted directory that happens to repeat its sibling (rare, but
        // a real distinct path) must NOT be collapsed the same way.
        let start = if sub.len() > 1 && segments.last() == sub.first() {
            1
        } else {
            0
        };
        segments.extend_from_slice(&sub[start..]);
    }
    segments.join(".")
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

#[cfg(test)]
mod csharp_tests;
