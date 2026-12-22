//! Decorators, annotations and similar tags on a symbol.

use serde::{Deserialize, Serialize};

/// A decorator/annotation/modifier, kept typed rather than swallowed
/// (docs/language-notes: Python decorators, Java annotations, C# attributes
/// all map here, so code further down never branches per language).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attr {
    pub name: String,
    pub type_only: bool, // e.g. import only reachable under `if TYPE_CHECKING:`
}

/// Attribute/decorator names that map an HTTP route onto the symbol:
/// ASP.NET (`[HttpGet]`, `[Route]`), Spring (`@GetMapping`), and the
/// verb-named decorators of Flask/FastAPI/Express-style routers
/// (`@app.get`, `@router.post`).
const ROUTE_ATTRS: &[&str] = &[
    "HttpGet",
    "HttpPost",
    "HttpPut",
    "HttpDelete",
    "HttpPatch",
    "Route",
    "GetMapping",
    "PostMapping",
    "PutMapping",
    "DeleteMapping",
    "PatchMapping",
    "RequestMapping",
    "get",
    "post",
    "put",
    "delete",
    "patch",
    "route",
];

impl Attr {
    /// Does this attribute expose the symbol as an HTTP endpoint?
    pub fn is_route(&self) -> bool {
        let last = self.name.rsplit('.').next().unwrap_or(&self.name);
        let last = last.split('(').next().unwrap_or(last);
        ROUTE_ATTRS.contains(&last)
    }

    /// Attributes Idari adds to *describe* a symbol, as opposed to ones
    /// that mean something invokes it without a visible call (a decorator,
    /// `#[test]`, `impl Trait`). Only the latter keep a symbol off `map`'s
    /// dead-code list. Add new descriptive tags here.
    pub fn is_informational(&self) -> bool {
        self.name == "fluent"
            || self.name == "lazy-init"
            || self.name.starts_with("delegates:")
            || self.name.starts_with("entries:")
            || self.name.starts_with("subscribes:")
            || self.name.starts_with("notifies:")
    }
}
