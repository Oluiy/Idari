//! What a function or method *body* does, as informational tags the
//! pattern detectors read. They describe behaviour, so they work without
//! type annotations (untyped Python and JavaScript included).
//!
//! - `lazy-init`: creates something once, on first use. Either a once-
//!   primitive (`sync.Once`, `OnceLock`, `get_or_init`, `Lazy::new`), or a
//!   nil check followed by an assignment to the checked name
//!   (`if instance == nil { instance = ... }`, `if cls._instance is None:`).
//!   The Singleton detector's lazy rule (`query::patterns::singleton`).
//! - `subscribes:<field>`: adds to one of its own list fields
//!   (`self.listeners.append(l)`, `this.subs.push(fn)`,
//!   `s.subs = append(s.subs, l)`).
//! - `notifies:<field>`: loops over one of its own list fields
//!   (`for l in self.listeners`, `for (const l of this.subs)`,
//!   `range s.subs`, `this.subs.forEach(...)`) and calls each element as a
//!   statement (`l(event)`, `l.Update(e)`); a loop that only reads its
//!   elements is a lookup, not a notification.
//!   Together with `subscribes:` on the same field: an Observer subject
//!   (`query::patterns::observer`).
//!
//! These are text patterns over the body's source, so they're recorded as
//! evidence for a detector to weigh (tagged `Likely` there), never as
//! edges. To recognise another spelling, add it to the lists below.

use tree_sitter::{Node, Tree};

use crate::graph::{Attr, SymbolKind};

use super::Definition;

/// Calls/types that create a value once and reuse it.
const ONCE_MARKERS: &[&str] = &[
    "sync.Once",
    ".Do(func",
    "OnceLock",
    "OnceCell",
    "get_or_init",
    "get_or_try_init",
    "Lazy::new",
    "LazyLock",
    "lazy_static",
    "Lazy<",
];

/// How a nil/None/null check is spelled, after the checked name.
const NIL_CHECKS: &[&str] = &[
    "== nil",
    "is None",
    "== null",
    "=== null",
    "=== undefined",
    ".is_none()",
];

/// Adding to a list, after `self.<field>`.
const ADD_CALLS: &[&str] = &[
    ".append(",
    ".push(",
    ".add(",
    ".Add(",
    ".insert(",
    ".push_back(",
];

/// Words that begin iterating a list, before `self.<field>`.
const LOOP_PREFIXES: &[&str] = &["in ", "in &", "of ", "range "];

/// Iterating by callback, after `self.<field>`.
const CALLBACK_LOOPS: &[&str] = &[".forEach(", ".iter().for_each(", ".for_each("];

/// Names meaning "this object"; Go's receiver name is added per method.
const SELF_NAMES: &[&str] = &["self", "this", "cls"];

/// Tags every function/method in `defs` whose body shows one of the shapes.
pub fn annotate_bodies(tree: &Tree, src: &str, defs: &mut [Definition]) {
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if let Some(i) = function_defined_at(node, defs) {
            let body = node.utf8_text(src.as_bytes()).unwrap_or("");
            let mut selves: Vec<String> = SELF_NAMES.iter().map(|s| s.to_string()).collect();
            selves.extend(super::shapes::go_receiver_name(node, src));

            if is_lazy_init(body, &selves) {
                defs[i].attrs.push(tag("lazy-init".to_string()));
            }
            for field in fields_used(body, &selves, is_add) {
                defs[i].attrs.push(tag(format!("subscribes:{field}")));
            }
            for field in fields_used(body, &selves, notifies_each) {
                defs[i].attrs.push(tag(format!("notifies:{field}")));
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
}

/// An attribute marking a detected body shape (Idari's own tags, not source attributes).
fn tag(name: String) -> Attr {
    Attr {
        name,
        type_only: false,
    }
}

/// The definition whose body is exactly this node, if any.
fn function_defined_at(node: Node, defs: &[Definition]) -> Option<usize> {
    // Start *and* end: a Python class body (`block`) starts exactly where
    // its first method does, and must not be read as that method's body.
    let (start, end) = (node.start_position(), node.end_position());
    defs.iter().position(|d| {
        matches!(d.kind, SymbolKind::Function | SymbolKind::Method)
            && d.span.start_line == start.row as u32 + 1
            && d.span.start_col == start.column as u32
            && d.span.end_line == end.row as u32 + 1
            && d.span.end_col == end.column as u32
    })
}

/// A once-primitive, or `if X <nil check>` followed later by `X = ...`.
/// `X` must be shared (a module-level name or `cls.X`): a field of this
/// object (`self.db`, `c.conn`) is lazy per instance, not one-per-program.
fn is_lazy_init(body: &str, selves: &[String]) -> bool {
    if ONCE_MARKERS.iter().any(|m| body.contains(m)) {
        return true;
    }
    let per_instance = |name: &str| {
        selves
            .iter()
            .filter(|s| !s.is_empty() && s.as_str() != "cls")
            .any(|s| name.starts_with(&format!("{s}.")))
    };
    body.match_indices("if ").any(|(i, _)| {
        let rest = body[i + 3..].trim_start_matches(['(', '!', ' ']);
        let rest = rest.strip_prefix("not ").unwrap_or(rest);
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
            .collect();
        if per_instance(&name) {
            return false;
        }
        let after = rest[name.len()..].trim_start();
        let checked =
            !name.is_empty() && NIL_CHECKS.iter().any(|c| after.starts_with(c.trim_start()));
        // `if (!instance)` / `if not instance:` spell the check before the name.
        let cond = body[i + 3..].trim_start_matches(['(', ' ']);
        let negated = cond.starts_with('!') || cond.starts_with("not ");
        (checked || (negated && !name.is_empty())) && assigns(&body[i..], &name)
    })
}

/// `name = ...` (not `==`) somewhere in `text`.
fn assigns(text: &str, name: &str) -> bool {
    text.match_indices(&format!("{name} =")).any(|(i, m)| {
        let next = text[i + m.len()..].chars().next();
        next != Some('=')
    })
}

/// Fields `self.<field>` that `test(body, "self.<field>")` holds for.
fn fields_used(body: &str, selves: &[String], test: fn(&str, &str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for me in selves.iter().filter(|s| !s.is_empty()) {
        let prefix = format!("{me}.");
        for (i, _) in body.match_indices(&prefix) {
            // Not the tail of a longer name (`myself.x`).
            let before = body[..i].chars().last();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let field: String = body[i + prefix.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let path = format!("{prefix}{field}");
            if !field.is_empty() && !out.contains(&field) && test(body, &path) {
                out.push(field);
            }
        }
    }
    out
}

/// Whether `body` adds something to the collection at `path` (`push`, `append`, `add`, …).
fn is_add(body: &str, path: &str) -> bool {
    ADD_CALLS
        .iter()
        .any(|call| body.contains(&format!("{path}{call}")))
        || body.contains(&format!("{path} = append({path}"))
}

/// Loops over `path` and calls each element as a statement (`fn(event)`,
/// `l.Update(e)`): notifying. A loop that only reads its elements
/// (`if k.starts_with(..)`, `total += i.price()`) is a lookup, not this.
fn notifies_each(body: &str, path: &str) -> bool {
    loop_vars(body, path)
        .iter()
        .any(|v| called_as_statement(body, v))
}

/// The element names of every loop over `path`.
fn loop_vars(body: &str, path: &str) -> Vec<String> {
    let mut vars = Vec::new();
    for p in LOOP_PREFIXES {
        for (i, _) in body.match_indices(&format!("{p}{path}")) {
            // `for handler in`, `for (const l of`, `for _, l := range`.
            let before = body[..i].trim_end().trim_end_matches(":=").trim_end();
            let start = before.trim_end_matches(is_ident_char).len();
            vars.push(before[start..].to_string());
        }
    }
    for opener in CALLBACK_LOOPS {
        for (i, m) in body.match_indices(&format!("{path}{opener}")) {
            // `forEach((l) =>`, `forEach(async l =>`, `for_each(|l|`.
            let rest = body[i + m.len()..].trim_start_matches(['(', '|', ' ']);
            let rest = rest.strip_prefix("async ").unwrap_or(rest);
            vars.push(rest.chars().take_while(|c| is_ident_char(*c)).collect());
        }
    }
    vars.retain(|v| !v.is_empty() && v != "_");
    vars
}

/// `var(...)` or `var.method(...)` starting a statement (after a line
/// break, `{`, `;`, `:`, `=>` or a closure's `|l|`).
fn called_as_statement(body: &str, var: &str) -> bool {
    body.match_indices(var).any(|(i, _)| {
        let before = &body[..i];
        if before.chars().last().is_some_and(is_ident_char) {
            return false;
        }
        let line_start = before
            .rsplit('\n')
            .next()
            .is_some_and(|l| l.trim().is_empty());
        let after_opener = before.trim_end().ends_with(['{', ';', ':', '>', '|']);
        let after = &body[i + var.len()..];
        let method = after
            .strip_prefix('.')
            .map(|m| m.trim_start_matches(is_ident_char));
        (line_start || after_opener)
            && (after.starts_with('(') || method.is_some_and(|m| m.starts_with('(')))
    })
}

/// Whether `c` can be part of an identifier.
fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
#[path = "bodies_tests.rs"]
mod tests;
