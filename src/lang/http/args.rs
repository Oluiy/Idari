//! Reading the URL out of a call's or attribute's arguments, whatever the
//! language spells strings and argument lists like.

use tree_sitter::Node;

/// Wrappers around one argument (C# `argument`, `attribute_argument`).
const ARG_WRAPPERS: &[&str] = &["argument", "attribute_argument"];

/// Named-argument nodes: `path="/x"` (Python), `value = "/x"` (Java).
const NAMED_ARGS: &[&str] = &["keyword_argument", "element_value_pair", "pair"];

/// Names a URL argument goes by when passed by name.
const URL_ARG_NAMES: &[&str] = &["path", "value", "url", "template"];

/// Concatenation nodes: `API + "/x"`.
const CONCAT: &[&str] = &[
    "binary_expression",
    "binary_operator",
    "concatenated_string",
];

/// A node's source text (empty if it isn't valid UTF-8).
pub(super) fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

/// The argument-list node of a call, attribute, decorator or annotation.
pub(super) fn arg_list(node: Node) -> Option<Node> {
    node.child_by_field_name("arguments").or_else(|| {
        let mut c = node.walk();
        let found = node.named_children(&mut c).find(|n| {
            matches!(
                n.kind(),
                "argument_list"
                    | "attribute_argument_list"
                    | "annotation_argument_list"
                    | "arguments"
            )
        });
        found
    })
}

/// The argument nodes, unwrapped (`argument` -> its expression).
pub(super) fn args(list: Node) -> Vec<Node> {
    let mut c = list.walk();
    list.named_children(&mut c)
        .map(|a| {
            if ARG_WRAPPERS.contains(&a.kind()) {
                a.named_child(a.named_child_count().saturating_sub(1) as u32)
                    .unwrap_or(a)
            } else {
                a
            }
        })
        .filter(|a| a.kind() != "comment")
        .collect()
}

/// The first argument that is a URL, as a pattern (`/api/{}`), looking
/// at positional arguments and at `path=`/`value=` named ones.
pub(super) fn url_arg(list: Node, src: &str) -> Option<String> {
    args(list).into_iter().find_map(|a| {
        if NAMED_ARGS.contains(&a.kind()) {
            let key = a
                .child_by_field_name("name")
                .or_else(|| a.child_by_field_name("key"))
                .map(|k| text(k, src).trim_matches(['"', '\'']).to_ascii_lowercase())?;
            if !URL_ARG_NAMES.contains(&key.as_str()) {
                return None;
            }
            return a
                .child_by_field_name("value")
                .and_then(|v| url_text(v, src));
        }
        url_text(a, src)
    })
}

/// A string-ish expression as a URL pattern: literal parts kept,
/// anything computed (`${id}`, `{id}`, a variable) written `{}`. `None`
/// if it has no literal text at all.
pub(super) fn url_text(node: Node, src: &str) -> Option<String> {
    if CONCAT.contains(&node.kind()) {
        let mut c = node.walk();
        let parts: Vec<String> = node
            .named_children(&mut c)
            .map(|p| url_text(p, src).unwrap_or_else(|| "{}".to_string()))
            .collect();
        let joined = parts.concat();
        return joined
            .chars()
            .any(|ch| ch.is_alphanumeric())
            .then_some(joined);
    }
    string_literal(text(node, src))
}

/// The contents of a string literal in any supported language (`"x"`,
/// `'x'`, `` `x` ``, `f"x"`, `$"x"`, `@"x"`, `r"x"`), with interpolations
/// (`${a}`, `{a}`) as `{}`. `None` if `raw` isn't a string literal.
pub(super) fn string_literal(raw: &str) -> Option<String> {
    let body = raw.trim_start_matches(['f', 'F', 'r', 'R', 'b', 'u', '$', '@']);
    let quote = body
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let inner = body.trim_start_matches(quote).trim_end_matches(quote);
    let mut out = String::new();
    let mut depth = 0;
    for ch in inner.chars() {
        match ch {
            '{' => {
                if depth == 0 {
                    out.push_str("{}");
                }
                depth += 1;
            }
            '}' if depth > 0 => depth -= 1,
            '$' if depth == 0 => {} // `${` in a JS template
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    Some(out)
}

/// `GET` / `POST` / … named in `text` as an option: `method: 'POST'`,
/// `methods=["POST"]`, `method = RequestMethod.POST`.
pub(super) fn method_option(text: &str) -> Option<String> {
    let upper = text.to_ascii_uppercase();
    let at = upper.find("METHOD")?;
    // The verb right after it, not one later in the text (`body: getX()`).
    let window: String = upper[at..].chars().take(48).collect();
    ["GET", "POST", "PUT", "DELETE", "PATCH"]
        .into_iter()
        .filter_map(|m| window.find(m).map(|i| (i, m)))
        .min()
        .map(|(_, m)| m.to_string())
}
