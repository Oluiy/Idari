//! HTTP routes and HTTP calls, read from any language's syntax tree: the
//! raw material for linking a frontend `fetch("/api/sales")` to the
//! backend handler `[HttpGet("sales")]` (`query::http` does the matching).
//!
//! - `routes.rs`: where a URL is *served*. Attributes/decorators
//!   (`[HttpGet("x")]`, `@GetMapping`, `@router.get`, `@Get()`) and route
//!   registration calls (`app.get("/x", h)`, `app.MapGet`, `mux.HandleFunc`).
//! - `clients.rs`: where a URL is *requested* (`fetch`, `axios.get`,
//!   `requests.post`, `HttpClient.GetAsync`, wrappers like `apiFetch`).
//! - `args.rs`: reading a call's or attribute's URL argument as a path
//!   pattern (`${API}/clients/${id}` -> `{}/clients/{}`).
//!
//! One shared pass for every language, like `collections.rs`: frameworks
//! differ in names, which live in the lists at the top of each file. To
//! support another framework, add its names there.

mod args;
mod clients;
mod routes;

use tree_sitter::Tree;

use super::{Definition, Lang};

/// A URL this code serves.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteDef {
    /// Chain (`Class.method`) of the handler definition, or the reference
    /// it's registered by (`listSales`, `h.Logout`) when passed by name.
    pub handler: String,
    /// `GET`, `POST`, …; `None` when any method is accepted.
    pub method: Option<String>,
    /// The full route template (`api/Sales/{id}`), class prefixes applied.
    pub path: String,
    pub line: u32,
}

/// A URL this code requests.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpCall {
    /// Chain of the definition making the call (`""` = file level).
    pub caller: String,
    /// `None` when the call doesn't say (a wrapper like `apiFetch`).
    pub method: Option<String>,
    /// The URL as a pattern: literal text, `{}` for anything computed.
    pub path: String,
    pub line: u32,
}

/// Everything HTTP one file says: the routes it serves and the URLs it requests.
#[derive(Debug, Default)]
pub struct HttpFacts {
    pub routes: Vec<RouteDef>,
    pub calls: Vec<HttpCall>,
}

/// Every route and HTTP call in one parsed file.
pub fn extract(lang: Lang, tree: &Tree, src: &str, defs: &[Definition]) -> HttpFacts {
    let mut routes = routes::routes(lang, tree, src, defs);
    let mut calls = clients::calls(tree, src, defs);
    routes.sort_by_key(|r| r.line);
    calls.sort_by_key(|c| c.line);
    HttpFacts { routes, calls }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
