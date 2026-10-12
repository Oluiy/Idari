//! Does a requested URL (`${API}/sales/${id}`) hit a served route
//! (`api/Sales/{id}`)? Compared segment by segment from the end, because
//! the front of a client URL is often computed (a base URL, a host) and
//! the front of a route often comes from a prefix Idari can't see.
//!
//! - Literal segments compare case-insensitively (ASP.NET routing does).
//! - A parameter (`{id}`, `:id`, `<int:id>`, `*`) or a computed part
//!   (`{}`) matches any one segment.
//! - The scheme and host, the query string, and computed segments at the
//!   front of a client URL are dropped.

use crate::graph::Confidence;

/// One path segment: literal text, or a parameter that matches anything.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Seg {
    Lit(String),
    Any,
}

/// A URL or route template as segments, plus whether a computed base was
/// dropped from its front (`${API}/x` -> `x`, computed base).
pub(super) fn segments(path: &str) -> (Vec<Seg>, bool) {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let path = match path.split_once("://") {
        Some((_, rest)) => rest.split_once('/').map_or("", |(_, p)| p),
        None => path,
    };
    let mut segs: Vec<Seg> = path
        .split('/')
        .filter(|s| !s.is_empty() && *s != "~")
        .map(|s| {
            // `/clients${query}`: a computed part glued to a literal is a
            // query string or suffix; the literal is the segment.
            let s = match s.find("{}") {
                Some(at) if at > 0 && !s[..at].contains('{') => &s[..at],
                _ => s,
            };
            let param =
                s.contains('{') || s.starts_with(':') || s.starts_with('<') || s.starts_with('*');
            if param {
                Seg::Any
            } else {
                Seg::Lit(s.to_ascii_lowercase())
            }
        })
        .collect();
    let lead = segs.iter().take_while(|s| **s == Seg::Any).count();
    segs.drain(..lead);
    (segs, lead > 0)
}

/// How sure a call to `call` (with `call_method`) reaches `route`: `None`
/// when it can't. Methods must agree when both are known.
pub(super) fn score(
    call: &str,
    call_method: Option<&str>,
    route: &str,
    route_method: Option<&str>,
) -> Option<(Confidence, usize)> {
    if let (Some(a), Some(b)) = (call_method, route_method) {
        if !a.eq_ignore_ascii_case(b) {
            return None;
        }
    }
    let (c, computed_base) = segments(call);
    let (r, _) = segments(route);
    if c.is_empty() || r.is_empty() {
        return None;
    }
    let mut literals = 0;
    for (a, b) in c.iter().rev().zip(r.iter().rev()) {
        match (a, b) {
            (Seg::Lit(x), Seg::Lit(y)) if x == y => literals += 1,
            (Seg::Lit(_), Seg::Lit(_)) => return None,
            _ => {}
        }
    }
    if literals == 0 {
        return None;
    }
    // Same length: the whole path lines up. Shorter or longer: one side
    // has a prefix the other doesn't show, so ask for more evidence, unless
    // the call's missing front is a computed base URL, which explains it.
    let whole = c.len() == r.len();
    let explained = computed_base && c.len() < r.len();
    let likely = (whole || explained) || literals >= 2;
    let confidence = if likely {
        Confidence::Likely
    } else {
        Confidence::Guess
    };
    Some((confidence, literals * 2 + usize::from(whole)))
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
