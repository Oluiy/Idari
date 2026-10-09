//! Where a URL is *requested*: `fetch("/api/x")`, `axios.post(...)`,
//! `requests.get(...)`, `httpClient.GetAsync(...)`, `$.getJSON(...)`, and a
//! project's own wrappers (`apiFetch(...)`, `apiRequest(...)`). A call
//! counts only when its first argument reads as a URL: a path starting
//! with `/`, a full `http…` address, or a computed base plus a path
//! (`` `${API}/x` ``).

use tree_sitter::Tree;

use crate::lang::collections::enclosing_chain;
use crate::lang::Definition;

use super::args::{arg_list, args, method_option, text, url_text};
use super::routes::{in_annotation, is_registration, walk};
use super::HttpCall;

/// Call names (lowercase) that request a URL.
const CLIENT_NAMES: &[&str] = &[
    "fetch",
    "get",
    "post",
    "put",
    "delete",
    "patch",
    "request",
    "ajax",
    "getjson",
    "getasync",
    "postasync",
    "putasync",
    "deleteasync",
    "patchasync",
    "sendasync",
    "getfromjsonasync",
    "postasjsonasync",
    "putasjsonasync",
    "getstringasync",
];

/// Call-expression node kinds, across languages.
const CALLS: &[&str] = &["call_expression", "call", "invocation_expression"];

/// A project's own HTTP wrapper, by its name: `apiFetch`, `fetchJson`,
/// `apiRequest`, `api(...)`.
fn is_wrapper(name: &str) -> bool {
    name.contains("fetch") || name.contains("request") || name.starts_with("api")
}

/// Every call in the file that requests a URL.
pub(super) fn calls(tree: &Tree, src: &str, defs: &[Definition]) -> Vec<HttpCall> {
    walk(tree)
        .filter(|n| CALLS.contains(&n.kind()) && !in_annotation(*n))
        .filter_map(|call| {
            let callee = text(call.child_by_field_name("function")?, src);
            let mut segments = callee.rsplit('.');
            let name = segments.next()?.to_ascii_lowercase();
            let receiver = segments.next().unwrap_or("").to_ascii_lowercase();
            if !(CLIENT_NAMES.contains(&name.as_str()) || is_wrapper(&name)) {
                return None;
            }
            let arguments = args(arg_list(call)?);
            if is_registration(&receiver, &name, arguments.len()) {
                return None; // `app.get("/x", handler)` serves, it doesn't request
            }
            let path = url_text(*arguments.first()?, src).filter(|p| looks_like_url(p))?;
            let options = arguments.get(1).map_or("", |o| text(*o, src));
            // No method named anywhere: `fetch` defaults to GET, and so does
            // any request given only a URL (no options, no body).
            let method = verb_in_name(&name)
                .map(str::to_string)
                .or_else(|| method_option(options))
                .or_else(|| (name == "fetch" || arguments.len() == 1).then(|| "GET".to_string()));
            Some(HttpCall {
                caller: enclosing_chain(call, defs).unwrap_or_default(),
                method,
                path,
                line: call.start_position().row as u32 + 1,
            })
        })
        .collect()
}

/// `/api/x`, `https://host/api/x`, `{}/api/x` (a computed base first).
fn looks_like_url(path: &str) -> bool {
    let has_word = path.chars().any(|c| c.is_alphabetic());
    let shaped = path.starts_with('/')
        || path.starts_with("http://")
        || path.starts_with("https://")
        || path.starts_with("{}/");
    has_word && shaped && !path.contains(' ')
}

/// `get`, `getAsync`, `postAsJsonAsync`, `apiGet` -> the verb in the name.
fn verb_in_name(name: &str) -> Option<&'static str> {
    [
        ("get", "GET"),
        ("post", "POST"),
        ("put", "PUT"),
        ("delete", "DELETE"),
        ("patch", "PATCH"),
    ]
    .into_iter()
    .find(|(v, _)| name.starts_with(v) || name.ends_with(v))
    .map(|(_, m)| m)
}
