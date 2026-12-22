//! "Holds a collection of X" references: `Vec<Box<dyn Notifier>>`,
//! `List<Listener>`, `Handler[]`,
//! `[]Hook`. A list of an interface is how code runs *every*
//! implementation instead of picking one.
//!
//! One shared pass for every language rather than a hook in each walker:
//! collection types appear in fields, parameters, return types and locals,
//! which every walker handles differently. Each type node is attributed to
//! the innermost definition whose span contains it, using the same
//! `container.name` key `index::extract` builds, so the edge comes out of
//! the struct/class holding the field or the function using the list.
//!
//! Text-level on purpose: a type annotation is written text, and the
//! handful of collection spellings below cover the common cases, in both
//! generic syntaxes (`Vec<X>` and Python's `list[X]`). Python only yields
//! edges where code is annotated. Maps aren't treated as collections of
//! their values.

use tree_sitter::Tree;

use crate::graph::EdgeKind;

use super::nodes::{enclosing_chain, span_of};
use super::{Definition, Lang, RawRef};

/// Grammar node kinds that can hold a collection type, per language.
fn type_node_kinds(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Rust => &["generic_type"],
        Lang::Go => &["slice_type"],
        Lang::TypeScript | Lang::JavaScript => &["array_type", "generic_type"],
        Lang::Java => &["generic_type", "array_type"],
        Lang::CSharp => &["generic_name", "array_type"],
        Lang::Python => &["generic_type"],
    }
}

/// Generic collection types, per language: `Vec<T>`, `List<T>`, `[]T`, … whose element type is what
/// matters.
const COLLECTIONS: &[&str] = &[
    // Rust
    "Vec",
    "VecDeque",
    "BTreeSet",
    // Rust and Java
    "HashSet",
    "LinkedList",
    // Java
    "List",
    "ArrayList",
    "Set",
    "Collection",
    "Iterable",
    // C#
    "IList",
    "ICollection",
    "IEnumerable",
    "IReadOnlyList",
    "IReadOnlyCollection",
    // TypeScript
    "Array",
    "ReadonlyArray",
    // Python (builtins and `typing` / `collections.abc`)
    "list",
    "set",
    "frozenset",
    "Sequence",
    "MutableSequence",
    "AbstractSet",
    "MutableSet",
];
/// Pointer/ownership wrappers around the element: `Box<dyn X>` holds an X.
const WRAPPERS: &[&str] = &["Box", "Arc", "Rc", "RefCell", "Mutex", "RwLock"];
/// Built-in types with no project methods: an element of these is never a family.
const PRIMITIVES: &[&str] = &[
    "string", "str", "String", "int", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64",
    "usize", "isize", "f32", "f64", "bool", "byte", "rune", "char", "float", "double", "long",
    "short", "any", "number", "object", "Object", "error", "unknown", "void", "bytes", "Any",
    "None", "dict",
];

/// The element type path of a collection type, or `None` if `ty` isn't a
/// collection or holds a primitive. `Vec<Box<dyn a::Notifier + Send>>` ->
/// `["a", "Notifier"]`; `[]*Hook` -> `["Hook"]`; `Listener[]` -> `["Listener"]`.
pub fn collection_element(ty: &str) -> Option<Vec<String>> {
    let ty: String = ty.split_whitespace().collect::<Vec<_>>().join(" ");
    let inner = if let Some(rest) = ty.strip_prefix("[]") {
        rest.to_string() // Go slice
    } else if let Some(elem) = ty.strip_suffix("[]") {
        elem.to_string() // TS / Java / C# array
    } else {
        let (outer, args) = split_generic(&ty)?;
        if !COLLECTIONS.contains(&last_segment(outer)) {
            return None;
        }
        first_generic_arg(args)?.to_string()
    };
    let element = unwrap_element(inner.trim());
    let path: Vec<String> = element
        .split([':', '.'])
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let last = path.last()?;
    let is_name = last.chars().all(|c| c.is_alphanumeric() || c == '_');
    (is_name && !PRIMITIVES.contains(&last.as_str())).then_some(path)
}

/// Strips pointers, `dyn`/`impl`, trait bounds, wrappers and the element's
/// own generic arguments, leaving a bare type path.
fn unwrap_element(mut s: &str) -> &str {
    loop {
        s = s.trim().trim_start_matches(['*', '&']).trim();
        for kw in ["dyn ", "impl ", "mut ", "readonly "] {
            s = s.strip_prefix(kw).unwrap_or(s);
        }
        // Unwrap `Box<..>`/`Arc<..>` before touching bounds: the `+ Send`
        // inside `Arc<dyn X + Send>` belongs to the inner type.
        if let Some((outer, args)) = split_generic(s) {
            if WRAPPERS.contains(&last_segment(outer)) {
                s = first_generic_arg(args).unwrap_or(s);
                continue;
            }
        }
        s = s.split(" + ").next().unwrap_or(s).trim();
        return match split_generic(s) {
            Some((outer, _)) => outer, // `Handler<Req>` -> `Handler`
            None => s,
        };
    }
}

/// `Vec<A, B>` -> (`Vec`, `A, B`); Python's `list[A]` -> (`list`, `A`).
/// Whichever bracket opens first decides, so `list[Vec<X>]` and
/// `Vec<list[X]>` each split at their own outer bracket.
fn split_generic(s: &str) -> Option<(&str, &str)> {
    let open = s.find(['<', '['])?;
    let close = if s.as_bytes()[open] == b'<' { '>' } else { ']' };
    let args = s.get(open + 1..)?.strip_suffix(close)?;
    Some((s[..open].trim(), args))
}

/// First top-level argument of `A<B, C>, D` -> `A<B, C>`.
fn first_generic_arg(args: &str) -> Option<&str> {
    let mut depth = 0i32;
    for (i, c) in args.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => return Some(args[..i].trim()),
            _ => {}
        }
    }
    Some(args.trim()).filter(|a| !a.is_empty())
}

/// `a::b::C` or `a.b.C` -> `C`.
fn last_segment(path: &str) -> &str {
    path.rsplit([':', '.']).next().unwrap_or(path)
}

/// Every collection-typed annotation in `tree`, as a `Collects` reference
/// from the innermost enclosing definition.
pub fn collection_refs(
    lang: Lang,
    tree: &Tree,
    src: &str,
    file: &str,
    defs: &[Definition],
) -> Vec<RawRef> {
    let kinds = type_node_kinds(lang);
    let mut out = Vec::new();
    if kinds.is_empty() {
        return out;
    }
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if kinds.contains(&node.kind()) {
            let text = node.utf8_text(src.as_bytes()).unwrap_or("");
            if let (Some(chain), Some(container)) =
                (collection_element(text), enclosing_chain(node, defs))
            {
                out.push(RawRef {
                    chain,
                    kind: EdgeKind::Collects,
                    container,
                    span: span_of(node, file),
                    resolvable: true,
                });
                continue; // `Vec<Vec<X>>`: one edge, not one per nesting level
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

#[cfg(test)]
#[path = "collections_tests.rs"]
mod tests;
