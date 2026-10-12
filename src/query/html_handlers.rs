//! Functions called from HTML: `<button onclick="loadMoreFeed()">`,
//! `<form onsubmit="return save(event)">`, `<a href="javascript:open()">`.
//! A plain-JS frontend wires most of its functions this way, and HTML isn't
//! an indexed language, so without this every one of them looked unused.
//!
//! Read at `map` time from HTML and template files, and from scripts too,
//! since a plain-JS app often builds its HTML in strings
//! (`` el.innerHTML = `<button onclick="resolveAlert(${id})">` ``). Respects
//! `.gitignore`; only names directly followed by `(` inside an event
//! attribute or a `javascript:` URL count.

use std::collections::HashSet;
use std::path::Path;

use ignore::WalkBuilder;

/// Files that hold HTML: markup and templates, and scripts that build it.
const MARKUP_EXTENSIONS: &[&str] = &[
    "html", "htm", "vue", "svelte", "cshtml", "razor", "erb", "php", "hbs", "js", "jsx", "ts",
    "tsx", "mjs",
];

/// Every function name called from an HTML event handler under `root`.
pub fn names_called_from_html(root: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    for entry in WalkBuilder::new(root).build().flatten() {
        let path = entry.path();
        let scanned = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| MARKUP_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
        if !scanned {
            continue;
        }
        if let Ok(html) = std::fs::read_to_string(path) {
            for code in handler_code(&html) {
                out.extend(called_names(code));
            }
        }
    }
    out
}

/// The JavaScript inside each `on…="…"` attribute and `javascript:` URL.
fn handler_code(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = html.as_bytes();
    let mut i = 0;
    while let Some(at) = html[i..].find('=') {
        let eq = i + at;
        i = eq + 1;
        // The attribute name before `=`.
        let name_start = html[..eq]
            .rfind(|c: char| c.is_whitespace())
            .map_or(0, |p| p + 1);
        let name = html[name_start..eq].trim().to_ascii_lowercase();
        let Some(&quote) = bytes.get(eq + 1) else {
            break;
        };
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        let Some(len) = html[eq + 2..].find(quote as char) else {
            break;
        };
        let value = &html[eq + 2..eq + 2 + len];
        if name.starts_with("on") && name.len() > 2 {
            out.push(value);
        } else if let Some(js) = value.trim().strip_prefix("javascript:") {
            out.push(js);
        }
    }
    out
}

/// Identifiers directly followed by `(`: `a.b(c(1))` gives `b` and `c`.
fn called_names(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in code.chars() {
        if c.is_alphanumeric() || c == '_' || c == '$' {
            word.push(c);
            continue;
        }
        if c == '(' && !word.is_empty() && !word.chars().next().unwrap().is_ascii_digit() {
            out.push(word.clone());
        }
        word.clear();
    }
    out
}

#[cfg(test)]
#[path = "html_handlers_tests.rs"]
mod tests;
