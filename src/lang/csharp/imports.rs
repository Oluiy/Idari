//! Import-producing handler: `using Some.Namespace;`.
//!
//! A C# `using` imports a whole namespace, not a specific member the way
//! Python's `from x import y` or Java's `import a.b.C` do — everything in
//! that namespace becomes usable unqualified. The closest existing shape
//! in the `RawImport` model is a wildcard import, so that's what this
//! produces; `src/index.rs`'s generic wildcard-chase tier resolves calls
//! against it the same way `from x import *` already does for Python.
//!
//! Not handled (documented gaps, each a safe no-op rather than a guess):
//! - `using static Some.Type;` — like Java's `import static`, the sought
//!   member lives one level deeper (inside a type) than the module-level
//!   lookup the generic resolver does.
//! - `using Alias = Some.Type;` — rare enough in practice that skipping it
//!   cleanly costs more code than it's worth resolving.
//! - `global using ...;` is extracted exactly like a non-global `using` —
//!   its defining trait (applying to every file in the project without
//!   each file repeating it) isn't modeled; each file's own `using`
//!   directives are resolved independently.

use tree_sitter::Node;

use crate::lang::{ImportedName, RawImport};

use super::walker::{current_chain, dotted_chain, span_of, WalkState};

/// Records a `using Namespace;` (aliases `using X = Y;` are skipped).
pub(super) fn handle_using_directive(node: Node, state: &mut WalkState) {
    if node.child_by_field_name("name").is_some() {
        return; // alias form `using X = Y;`
    }
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    if children.iter().any(|c| c.kind() == "static") {
        return; // `using static Some.Type;`
    }
    let Some(name_node) = children
        .into_iter()
        .find(|c| matches!(c.kind(), "identifier" | "qualified_name"))
    else {
        return;
    };
    let Some(chain) = dotted_chain(name_node, state.src) else {
        return;
    };

    state.imports.push(RawImport {
        module: chain.join("."),
        relative_level: 0,
        from_import: true,
        names: vec![ImportedName {
            name: "*".to_string(),
            alias: None,
            wildcard: true,
        }],
        type_only: false,
        span: span_of(node, state.file),
        container: current_chain(state),
    });
}
