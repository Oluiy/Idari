//! JavaScript/TypeScript `SyntaxExtractor` + `ImportResolver`
//! (ARCHITECTURE.md §3). One extractor serves both languages — the common
//! subset of node kinds (imports, functions, classes, calls) is identical
//! between the `tree-sitter-javascript` and `tree-sitter-typescript`
//! grammars, since the latter is built on the former; only `parse()`
//! itself picks a grammar variant, by file extension.
//!
//! Split by concern rather than kept as one file: `walker` holds the
//! shared traversal state and the single dispatch point (`walk_node`);
//! `definitions`, `imports`, and `refs` each own one kind of thing they
//! produce (`Definition`/`RawImport`/`RawRef`) and don't know how they're
//! reached; `resolver` is the project-aware `ImportResolver`, kept apart
//! from extraction because it needs `tsconfig.json` state extraction never
//! touches (ARCHITECTURE.md §3's ISP rationale, applied within one
//! language, not just across the extractor/resolver boundary).
//!
//! Edge cases from docs/language-notes/javascript-typescript.md and how
//! each is handled:
//! - Module system mixing (ESM/CJS/dynamic `import()`): all three feed the
//!   same `RawImport` model. `require('x')` and `import('literal')` are
//!   detected as the initializer of a `const`/`let` declarator (optionally
//!   through `await`) and treated as a whole-module binding, same as
//!   `import * as ns from 'x'`. A *computed* `require(expr)`/`import(expr)`
//!   has no string literal to read, so it's simply never recognized as an
//!   import — it falls through as an ordinary (usually unresolvable) call,
//!   which is how "never silently guess" is satisfied here too.
//! - `tsconfig.json` `paths`/`baseUrl`: read once in `JsResolver::
//!   load_project`, applied to bare specifiers before falling back to
//!   "external". JSONC comments/trailing commas are stripped first since
//!   real-world `tsconfig.json` is rarely strict JSON.
//! - Barrel files / re-exports (`export { x } from './y'`, `export * from
//!   './y'`): modeled as `RawImport`s exactly like Python's `from x import
//!   y` / `import *`, so the *existing* re-export chase in `src/index.rs`
//!   (`resolve_name_in_module`) handles them with no new code.
//! - `export { x }` / `export default <named decl>` (no `from`): these
//!   don't bind a new local name, they expose an *existing* one under a
//!   possibly different external name. Modeled as a "self" `RawImport`
//!   (`module: SELF`) resolved by `JsResolver` to the importing file's own
//!   module — the re-export chase then finds the real local definition via
//!   one hop, the same mechanism as a cross-file re-export.
//! - Default vs. named exports: a default export is always stored under
//!   the symbol name `"default"`, not its original declared name (if any)
//!   — the only name any other file can ever import it by is `default`
//!   (`import Anything from './x'` binds freely), so that's the correct
//!   cross-file key. A same-file reference to its original name still
//!   resolves normally, since the `Definition` keeps that name for
//!   file-scope lookups.
//! - Monorepo workspaces (`package.json` `"workspaces"`): **not resolved**
//!   in v1 — a bare specifier that isn't a `tsconfig` alias is always
//!   treated as external. Documented gap, not a silent guess: it degrades
//!   to "no edge" rather than a wrong one.
//! - `.d.ts`: parsed like any other `.ts` file; ambient `declare`/`declare
//!   module` blocks are not specially unwrapped (documented gap).
//! - JSX component usage (`<Foo />`): extracted as a `Calls` reference,
//!   but only when the tag name starts uppercase — lowercase tags are DOM
//!   elements (`<div>`), not project symbols, and would just be noise.
//! - Decorators (Angular/NestJS): captured as `Attr`s, same treatment as
//!   Python decorators / Java annotations.
//!
//! Known Phase 3 simplifications:
//! - Per-specifier `import { type Foo, bar } from 'x'` type-only marking
//!   isn't done; only whole-statement `import type { ... }` is detected
//!   (a text-prefix check, not a grammar field — TS's grammar exposes this
//!   awkwardly enough that the cheap heuristic is the pragmatic choice).
//! - TS `enum` members and `interface`/`type` internals aren't extracted as
//!   individual symbols, only the declaration itself.

mod definitions;
mod exports;
mod imports;
mod refs;
mod resolver;
mod variables;
mod walker;

use tree_sitter::Tree;

use crate::lang::{Definition, Lang, RawImport, RawRef, SyntaxExtractor};

pub use resolver::JsResolver;

/// Sentinel `RawImport.module` value meaning "the importing file itself" —
/// how a same-file re-export (`export { x }`, `export default function
/// foo(){}`) is represented (see module doc comment above).
const SELF: &str = "\u{0}self";

/// Reads JavaScript and TypeScript files (JSX/TSX included).
pub struct JsExtractor;

/// A file's module path: its path without the extension (`src/a/util.ts` -> `src/a/util`).
pub fn module_path_for(rel_path: &str) -> String {
    for ext in [
        ".d.ts", ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs",
    ] {
        if let Some(base) = rel_path.strip_suffix(ext) {
            return base.to_string();
        }
    }
    rel_path.to_string()
}

impl SyntaxExtractor for JsExtractor {
    fn language(&self) -> Lang {
        Lang::JavaScript
    }

    fn parse(&self, src: &str, file: &str) -> Option<Tree> {
        let mut parser = tree_sitter::Parser::new();
        let lang = if file.ends_with(".tsx") {
            tree_sitter_typescript::LANGUAGE_TSX
        } else if file.ends_with(".ts")
            || file.ends_with(".mts")
            || file.ends_with(".cts")
            || file.ends_with(".d.ts")
        {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT
        } else {
            tree_sitter_javascript::LANGUAGE
        };
        parser.set_language(&lang.into()).ok()?;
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
