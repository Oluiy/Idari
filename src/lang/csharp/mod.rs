//! C# extraction and import resolution, split by concern like the other
//! languages.
//!
//! How the edge cases in docs/language-notes/csharp.md are handled:
//! - A file's module is its declared namespace, because `using A.B;` names a
//!   namespace. The folder (`module_path_for`) is only the fallback for a file
//!   with no namespace. `using` doesn't re-export, so names aren't chased
//!   through it.
//! - The folder fallback drops `src`/`test`/`tests` folders, and removes the
//!   repeat in .NET's `<Parent>/<Parent>.<Layer>/` layout so it doesn't come out
//!   as `Parent.Parent.Layer`.
//! - Partial classes need no special code: every piece gets the same
//!   `SymbolId`, and `Store::upsert_symbol` merges their spans.
//! - Extension methods are ordinary static methods; `x.Method()` resolves
//!   normally.
//! - `global using` is treated like `using`; its project-wide effect isn't
//!   modelled.
//! - Top-level statements (no `Main`) are covered by the file's `Module` symbol.
//! - Properties and fields are `Property`/`Field` (`const` stays `Const`), with
//!   their type in the signature.
//! - Calls through injected fields (`_svc.Run()`) use the field's declared type
//!   (`receivers.rs`).
//! - `.csproj` references (`projects.rs`): a file only sees its own project and
//!   the ones it references, so two services' `IEntity` are never matched.
//! - Every entry in a base list is `Extends`; the grammar can't tell a base
//!   class from an interface.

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
