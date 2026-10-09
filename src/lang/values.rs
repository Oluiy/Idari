//! Functions used as values: `items.map(format)`, `{ appliesTo: servesHttp
//! }`, `app.get("/", handler)`, `return next`. None of those is a call, yet
//! each keeps the function alive, and missing them made `map`'s dead-code
//! list wrong 3 times out of 4 on a real TypeScript repo.
//!
//! A name counts only in a *value position*: an argument, an object/dict
//! value, an array element, a return value, or the right-hand side of an
//! assignment. Its parent node decides that, so the callee of a call and
//! the object in `a.b` never count. Most such names are variables; the
//! resolver keeps a `References` edge only when it lands on a function
//! (see `index::resolve`), so a variable can't masquerade as a use.
//!
//! One shared pass for every language, like `collections.rs`; the per-
//! language part is only which parent node kinds are value positions.

use std::collections::HashSet;

use tree_sitter::{Node, Tree};

use crate::graph::EdgeKind;

use super::collections::{enclosing_chain, span_of};
use super::tables::reference_chain;
use super::{Definition, Lang, RawRef};

/// Parent node kinds whose (relevant) children are values. `None` = every
/// named child; `Some(field)` = only the child in that field.
fn value_positions(lang: Lang) -> &'static [(&'static str, Option<&'static str>)] {
    match lang {
        Lang::JavaScript | Lang::TypeScript => &[
            ("arguments", None),
            ("array", None),
            ("pair", Some("value")),
            ("variable_declarator", Some("value")),
            ("assignment_expression", Some("right")),
            ("return_statement", None),
            ("object", None), // shorthand `{ handler }`
            // `isDaily ? fmtDay : fmtHour`, `handler ?? fallback`
            ("ternary_expression", None),
            ("binary_expression", None),
            ("parenthesized_expression", None),
        ],
        Lang::Python => &[
            ("argument_list", None),
            ("keyword_argument", Some("value")),
            ("list", None),
            ("pair", Some("value")),
            ("assignment", Some("right")),
            ("return_statement", None),
            ("conditional_expression", None), // `a if flag else b`
            ("boolean_operator", None),       // `handler or fallback`
        ],
        Lang::Go => &[
            ("argument_list", None),
            ("literal_element", None),
            ("expression_list", None), // `return f`, `x := f`
        ],
        Lang::Rust => &[
            ("arguments", None),
            ("array_expression", None),
            ("tuple_expression", None),
            ("return_expression", None),
            ("field_initializer", Some("value")),
        ],
        Lang::Java => &[("argument_list", None)], // `A::run` method references
        Lang::CSharp => &[("argument", None)],
    }
}

/// Every function-shaped name in a value position, as a `References`
/// reference from its enclosing definition (or the module, at top level).
/// `skip` holds start positions already recorded as table registrations.
pub fn value_refs(
    lang: Lang,
    tree: &Tree,
    src: &str,
    file: &str,
    defs: &[Definition],
    skip: &HashSet<(u32, u32)>,
) -> Vec<RawRef> {
    let positions = value_positions(lang);
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        if let Some((_, field)) = positions.iter().find(|(kind, _)| *kind == node.kind()) {
            let values: Vec<Node> = match field {
                Some(f) => node.child_by_field_name(f).into_iter().collect(),
                None => children.clone(),
            };
            for value in values {
                let span = span_of(value, file);
                if skip.contains(&(span.start_line, span.start_col)) {
                    continue;
                }
                let Some(chain) = reference_chain(value, src) else {
                    continue;
                };
                out.push(RawRef {
                    chain,
                    kind: EdgeKind::References,
                    container: enclosing_chain(value, defs).unwrap_or_default(),
                    span,
                    resolvable: true,
                });
            }
        }
        stack.extend(children);
    }
    out
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
