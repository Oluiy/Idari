//! Per-language conventions the language-agnostic layers (`index/`,
//! `query/`) need to ask about. Every "Go does X, Python does Y" rule
//! outside the language folders lives here, so a shared layer never names
//! a language itself, and adding one means editing `src/lang/` only.

use crate::graph::{Attr, Confidence};

use super::Lang;

/// The language a file is written in, from its extension.
pub fn lang_of(path: &str) -> Option<Lang> {
    path.rsplit_once('.')
        .and_then(|(_, ext)| Lang::from_extension(&ext.to_lowercase()))
}

/// Languages that can call each other's code directly. TypeScript and
/// JavaScript import each other; anything else is a different world, so a
/// name match across them is a coincidence.
pub fn same_family(a: Lang, b: Lang) -> bool {
    let family = |l: Lang| match l {
        Lang::TypeScript => Lang::JavaScript,
        other => other,
    };
    family(a) == family(b)
}

/// How a module path is joined: `crate::a::b` in Rust, `a.b` elsewhere.
pub fn path_separator(lang: Lang) -> &'static str {
    match lang {
        Lang::Rust => "::",
        _ => ".",
    }
}

/// Whether a type implements an interface just by having its methods,
/// without declaring it (Go). Elsewhere implementing is written down.
pub fn implements_by_method_set(lang: Lang) -> bool {
    lang == Lang::Go
}

/// Whether a free (top-level) function can be reached as `x.name()`.
/// Not in Rust or Go, where only methods have a receiver; in Python and JS
/// an object can hold any function, so it can.
pub fn free_function_callable_as_method(lang: Lang) -> bool {
    !matches!(lang, Lang::Rust | Lang::Go)
}

/// A name the module lists as its public exports, from the attribute the
/// extractor recorded on the per-file module symbol (Python's `__all__`,
/// recorded as `__all__::Name` by `lang::python::walker`).
pub fn exported_name(attr: &Attr) -> Option<&str> {
    attr.name.strip_prefix("__all__::")
}

/// How a type cleans itself up when it goes out of scope (RAII), if it
/// does: Rust's `impl Drop`, Python's `__enter__`/`__exit__`, C#'s
/// `Dispose()`. `has_method(name)` asks whether the type defines a method;
/// `drop_impl` whether its `drop` is an `impl Drop`.
pub fn cleanup_hook(
    lang: Lang,
    has_method: impl Fn(&str) -> bool,
    drop_impl: bool,
) -> Option<(&'static str, Confidence)> {
    match lang {
        Lang::Rust if drop_impl => Some(("impl Drop", Confidence::Exact)),
        Lang::Python if has_method("__enter__") && has_method("__exit__") => {
            Some(("__enter__/__exit__", Confidence::Exact))
        }
        // `Dispose` is a convention, not proof of `IDisposable`.
        Lang::CSharp if has_method("Dispose") => Some(("Dispose()", Confidence::Likely)),
        _ => None,
    }
}

/// Method names so common across libraries that a match on the name alone,
/// with the receiver's type unknown, is noise rather than evidence:
/// `rows.Close()` is a database cursor, not the project's own `Store.Close`.
#[rustfmt::skip]
const COMMON_METHOD_NAMES: &[&str] = &[
    "Close", "close", "Get", "get", "Set", "set", "Read", "read", "Write", "write", "String",
    "Error", "Len", "len", "Next", "next", "Scan", "Err", "Open", "open", "Start", "start",
    "Stop", "stop", "Run", "run", "Do", "Add", "add", "Delete", "delete", "Update", "update",
    "Send", "send", "Exec", "Query", "Wait", "Lock", "Unlock", "Reset", "reset", "Flush",
    "Init", "init", "New", "new", "Load", "load", "Save", "save", "Parse", "parse", "Apply",
    "apply", "Handle", "handle", "Call", "call", "Push", "push", "Pop", "pop", "Map", "map",
    "Filter", "filter", "Find", "find", "Has", "has", "Contains", "contains", "Clone", "clone",
    "Equals", "equals", "ToString", "toString", "to_string", "Keys", "Values", "Items",
];

/// True for a name in the list above. Used by resolution and by
/// `explain`'s untyped callers.
pub fn is_common_method_name(name: &str) -> bool {
    COMMON_METHOD_NAMES.contains(&name)
}
