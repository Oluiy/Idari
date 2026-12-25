//! JavaScript and TypeScript extraction and import resolution. One extractor
//! serves both: the TypeScript grammar is built on the JavaScript one, so only
//! `parse()` picks a grammar, by file extension.
//!
//! Layout: `walker` walks the tree and dispatches; `definitions`, `imports` and
//! `refs` each produce one kind of output; `resolver` resolves imports, kept
//! apart because it needs `tsconfig.json`.
//!
//! How the edge cases in docs/language-notes/javascript-typescript.md are handled:
//! - ESM, `require('x')` and `import('x')` all become a `RawImport`. A computed
//!   `require(expr)` has no literal to read, so it stays an ordinary call.
//! - `tsconfig.json` `paths`/`baseUrl` are applied before calling a name
//!   external. Comments and trailing commas are stripped first.
//! - Re-exports (`export { x } from './y'`, `export *`) are `RawImport`s, so
//!   the re-export chase in `index/` handles them like Python's.
//! - `export { x }` with no `from` is a "self" import (`module: SELF`) that
//!   points back at this file.
//! - A default export is stored under the name `default`, the only name other
//!   files can import it by. Same-file uses of its own name still resolve.
//! - Not handled: monorepo workspaces (a bare name that isn't a tsconfig alias
//!   is external), `declare module` blocks in `.d.ts`, per-name `type` imports
//!   (only whole `import type` statements), and the members of TS enums and
//!   interfaces (only the declaration is a symbol).
//! - `<Foo />` counts as a call when the tag starts uppercase; lowercase tags
//!   are HTML elements.
//! - Decorators are kept as `Attr`s.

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
