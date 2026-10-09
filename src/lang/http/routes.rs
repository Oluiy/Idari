//! Where a URL is *served*, in two shapes:
//!
//! 1. An attribute/decorator on the handler: ASP.NET `[HttpGet("x")]`,
//!    Spring `@GetMapping("x")`, FastAPI/Flask `@router.get("x")`, NestJS
//!    `@Get("x")`. A prefix on the class (`[Route("api/[controller]")]`,
//!    `@RequestMapping`, `@Controller`) or on the router object
//!    (`APIRouter(prefix=...)`, `Blueprint(url_prefix=...)`) is prepended.
//! 2. A registration call: Express `app.get("/x", handler)`, ASP.NET
//!    minimal APIs `app.MapGet("/x", ...)`, Go `mux.HandleFunc("/x", h)`,
//!    gin/echo `r.GET("/x", h)`.

use std::collections::HashMap;

use tree_sitter::{Node, Tree};

use crate::graph::SymbolKind;
use crate::lang::{Definition, Lang};

use super::args::{arg_list, method_option, text, url_arg, url_text};
use super::RouteDef;

/// Syntax nodes that annotate a definition, across languages.
const ANNOTATIONS: &[&str] = &["attribute", "annotation", "marker_annotation", "decorator"];

/// What an `attribute` node sits in when it's an annotation (C#
/// `[HttpGet]`, Rust `#[get]`) rather than member access (Python `a.get`).
const ATTRIBUTE_LISTS: &[&str] = &["attribute_list", "attribute_item"];

/// Annotations that put a prefix on every route of a class.
const CLASS_PREFIXES: &[&str] = &["route", "requestmapping", "controller"];

/// Receivers that route-registration calls are made on (`app.get(...)`).
const ROUTE_RECEIVERS: &[&str] = &[
    "app", "router", "server", "r", "e", "g", "mux", "http", "routes", "group", "v1", "v2",
];

/// Call nodes, across languages.
const CALLS: &[&str] = &[
    "call_expression",
    "call",
    "invocation_expression",
    "method_invocation",
];

/// The HTTP method an annotation or registration name stands for (all
/// lowercase): `Some(None)` means "any method" (`[Route]`, `app.all`).
fn verb(name: &str) -> Option<Option<&'static str>> {
    let name = name.trim_start_matches("http").trim_start_matches("map");
    let name = name.trim_end_matches("mapping");
    Some(Some(match name {
        "get" => "GET",
        "post" => "POST",
        "put" => "PUT",
        "delete" => "DELETE",
        "patch" => "PATCH",
        "route" | "request" | "api_route" | "all" | "handle" | "handlefunc" | "" => {
            return Some(None)
        }
        _ => return None,
    }))
}

/// Every route the file serves: annotated handlers, plus registration calls (not in Java).
pub(super) fn routes(lang: Lang, tree: &Tree, src: &str, defs: &[Definition]) -> Vec<RouteDef> {
    let mut out = annotated(tree, src, defs, &router_prefixes(src));
    if lang != Lang::Java {
        out.extend(registered(tree, src, defs));
    }
    out
}

/// One annotation, read.
struct Annotation<'a> {
    def: &'a Definition,
    /// Lowercase last name segment: `httpget`, `get`, `route`.
    name: String,
    /// The object it's called on (`router` in `@router.get`).
    receiver: String,
    path: Option<String>,
    text: String,
    /// ASP.NET (`[HttpGet("/x")]`): there a leading `/` ignores the class
    /// prefix. Spring, NestJS and Flask always apply it.
    slash_is_absolute: bool,
}

/// Routes from attributes and decorators, with class and router prefixes applied.
fn annotated(
    tree: &Tree,
    src: &str,
    defs: &[Definition],
    router_prefixes: &HashMap<String, String>,
) -> Vec<RouteDef> {
    let found: Vec<Annotation> = walk(tree)
        .filter(|n| is_annotation(*n))
        .filter_map(|n| read_annotation(n, src, defs))
        .collect();

    // Class-level prefixes, by the class's chain.
    let prefixes: HashMap<String, String> = found
        .iter()
        .filter(|a| matches!(a.def.kind, SymbolKind::Class | SymbolKind::Interface))
        .filter(|a| CLASS_PREFIXES.contains(&a.name.as_str()))
        .filter_map(|a| Some((chain(a.def), a.path.clone()?)))
        .collect();

    // Per handler, merged across its annotations (`[HttpGet]` + `[Route("x")]`):
    // the method from whichever names one, the path from whichever has one.
    let mut per_def: Vec<(&Definition, Option<&'static str>, Option<String>, bool)> = Vec::new();
    for a in found
        .iter()
        .filter(|a| matches!(a.def.kind, SymbolKind::Method | SymbolKind::Function))
    {
        let Some(named) = verb(&a.name) else { continue };
        let method = named.or_else(|| method_option(&a.text).and_then(|m| known_verb(&m)));
        let path = match router_prefixes.get(&a.receiver) {
            Some(prefix) => a.path.as_ref().map(|p| join(prefix, p)),
            None => a.path.clone(),
        };
        match per_def.iter_mut().find(|(d, ..)| std::ptr::eq(*d, a.def)) {
            Some(entry) => {
                entry.1 = entry.1.or(method);
                if entry.2.as_deref().is_none_or(str::is_empty) {
                    entry.2 = path;
                }
            }
            None => per_def.push((a.def, method, path, a.slash_is_absolute)),
        }
    }

    per_def
        .into_iter()
        .map(|(def, method, path, slash_is_absolute)| {
            let path = path.unwrap_or_default();
            let class = prefixes.get(&def.container).cloned().unwrap_or_default();
            let absolute = (slash_is_absolute && path.starts_with('/')) || path.starts_with("~/");
            let full = if class.is_empty() {
                path
            } else if absolute {
                path.trim_start_matches('~').to_string()
            } else {
                join(&class, &path)
            };
            RouteDef {
                handler: chain(def),
                method: method.map(str::to_string),
                path: aspnet_tokens(&full, def),
                line: def.span.start_line,
            }
        })
        .collect()
}

/// Reads one annotation: its name, receiver, path argument and the definition it's on.
fn read_annotation<'a>(node: Node, src: &str, defs: &'a [Definition]) -> Option<Annotation<'a>> {
    // A decorator wraps a call (`@router.get("/x")`) or a bare name.
    let inner = if node.kind() == "decorator" {
        node.named_child(0)?
    } else {
        node
    };
    let callee = inner
        .child_by_field_name("name")
        .or_else(|| inner.child_by_field_name("function"))
        .unwrap_or(inner);
    let callee_text = text(callee, src);
    let mut segments = callee_text.rsplit(['.', ':']).filter(|s| !s.is_empty());
    let name = segments
        .next()?
        .trim_start_matches('@')
        .to_ascii_lowercase();
    let receiver = segments.next().unwrap_or("").to_string();
    // `[HttpPost(Topics.Ledger)]`: a path from a constant is computed (`{}`).
    let path = arg_list(inner).and_then(|l| {
        url_arg(l, src).or_else(|| (!super::args::args(l).is_empty()).then(|| "{}".to_string()))
    });
    Some(Annotation {
        def: target_def(node, defs)?,
        name,
        receiver,
        path,
        text: text(inner, src).to_string(),
        slash_is_absolute: node.kind() == "attribute",
    })
}

/// Whether a node is an annotation (`attribute` counts only inside a C#/Rust attribute list).
fn is_annotation(node: Node) -> bool {
    match node.kind() {
        "attribute" => node
            .parent()
            .is_some_and(|p| ATTRIBUTE_LISTS.contains(&p.kind())),
        kind => ANNOTATIONS.contains(&kind),
    }
}

/// Whether `node` is part of an annotation (`@router.get("/x")` is a call
/// inside a decorator): read as a route there, never as a call.
pub(super) fn in_annotation(node: Node) -> bool {
    std::iter::successors(node.parent(), |n| n.parent()).any(is_annotation)
}

/// Whether a call named `name` on `receiver` with `arg_count` arguments
/// registers a route (`app.get("/x", handler)`) rather than requesting a
/// URL (`http.get(url)`, one argument). Names in lowercase.
pub(super) fn is_registration(receiver: &str, name: &str, arg_count: usize) -> bool {
    ROUTE_RECEIVERS.contains(&receiver) && verb(name).is_some() && arg_count >= 2
}

/// The last `.`/`::` segment of a call's callee, lowercase: `get` for
/// `app.get(...)`, `route` for `Router::new().route(...)`.
fn call_name(call: Node, src: &str) -> Option<String> {
    let callee = text(call.child_by_field_name("function")?, src);
    Some(
        callee
            .rsplit(['.', ':'])
            .next()?
            .trim()
            .to_ascii_lowercase(),
    )
}

/// Registration calls: `app.get("/x", handler)`, `.route("/x", get(h))`.
fn registered(tree: &Tree, src: &str, defs: &[Definition]) -> Vec<RouteDef> {
    walk(tree)
        .filter(|n| CALLS.contains(&n.kind()) && !in_annotation(*n))
        .filter_map(|call| {
            let callee = call.child_by_field_name("function")?;
            let callee_text = text(callee, src);
            let mut segments = callee_text.rsplit('.');
            let name = segments.next()?.to_ascii_lowercase();
            let receiver = segments.next()?.trim().to_ascii_lowercase();
            let args = super::args::args(arg_list(call)?);
            let [first, .., last] = args.as_slice() else {
                return None; // one argument: a client call like `http.get(url)`
            };
            // `.route("/x", get(handler))`: verb and handler in the wrapper.
            let wrapped = (name == "route" && args.len() == 2 && CALLS.contains(&last.kind()))
                .then(|| {
                    let v = verb(&call_name(*last, src)?)?;
                    let inner = *super::args::args(arg_list(*last)?).last()?;
                    Some((v, inner))
                })
                .flatten();
            let (v, last) = match wrapped {
                Some(found) => found,
                None if is_registration(&receiver, &name, args.len()) => (verb(&name)?, *last),
                None => return None,
            };
            let path = url_text(*first, src).filter(|p| p.starts_with('/'))?;
            // A handler passed by name, else the code registering it.
            let handler = match last.kind() {
                "identifier"
                | "member_expression"
                | "selector_expression"
                | "attribute"
                | "scoped_identifier" => {
                    // `h.Logout`, `handlers::explain` -> `h.Logout`, `handlers.explain`:
                    // the receiver helps pick the right `Logout` in another file.
                    let parts: Vec<&str> = text(last, src)
                        .split(['.', ':'])
                        .filter(|p| !p.is_empty())
                        .collect();
                    parts[parts.len().saturating_sub(2)..].join(".")
                }
                _ => crate::lang::collections::enclosing_chain(call, defs).unwrap_or_default(),
            };
            Some(RouteDef {
                handler,
                method: v.map(str::to_string),
                path,
                line: first.start_position().row as u32 + 1, // not `call`: a chained builder starts every route on one line
            })
        })
        .collect()
}

/// `router = APIRouter(prefix="/x")` / `bp = Blueprint(..., url_prefix="/x")`:
/// router variable name -> its prefix. Read from the text: one line each.
fn router_prefixes(src: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in src.lines() {
        let Some((name, rest)) = line.split_once('=') else {
            continue;
        };
        if !(rest.contains("APIRouter(") || rest.contains("Blueprint(")) {
            continue;
        }
        let Some(at) = rest.find("prefix") else {
            continue;
        };
        let value = rest[at..].split(['"', '\'']).nth(1).unwrap_or("");
        out.insert(name.trim().to_string(), value.to_string());
    }
    out
}

/// The definition an annotation belongs to: the decorated one (Python's
/// `decorated_definition`), else the nearest enclosing declaration that
/// starts where a definition does (C#/Java attributes and TS decorators
/// are inside the declaration they annotate).
fn target_def<'a>(node: Node, defs: &'a [Definition]) -> Option<&'a Definition> {
    if let Some(parent) = node.parent().filter(|p| p.kind() == "decorated_definition") {
        return def_starting_at(parent.child_by_field_name("definition")?, defs);
    }
    // TypeScript: a decorator comes just before what it decorates, as a
    // sibling (`@Get() findOne()` in a class body, `@Controller() export class`).
    if node.kind() == "decorator" {
        let mut next = node.next_named_sibling();
        while let Some(n) = next.filter(|n| n.kind() == "decorator") {
            next = n.next_named_sibling();
        }
        if let Some(d) = next.and_then(|n| def_starting_at(n, defs)) {
            return Some(d);
        }
    }
    let mut cur = node.parent();
    while let Some(n) = cur {
        if let Some(d) = def_starting_at(n, defs) {
            return Some(d);
        }
        cur = n.parent();
    }
    None
}

/// The definition that starts exactly where this node does.
fn def_starting_at<'a>(node: Node, defs: &'a [Definition]) -> Option<&'a Definition> {
    let (row, col) = (
        node.start_position().row as u32 + 1,
        node.start_position().column as u32,
    );
    defs.iter().find(|d| {
        d.kind != SymbolKind::Module && d.span.start_line == row && d.span.start_col == col
    })
}

/// A definition's chain: `Class.method`, or just its name at top level.
fn chain(d: &Definition) -> String {
    if d.container.is_empty() {
        d.name.clone()
    } else {
        format!("{}.{}", d.container, d.name)
    }
}

/// `api` + `sales/{id}` -> `api/sales/{id}`.
fn join(prefix: &str, path: &str) -> String {
    match (prefix.trim_end_matches('/'), path.trim_start_matches('/')) {
        ("", p) => p.to_string(),
        (a, "") => a.to_string(),
        (a, p) => format!("{a}/{p}"),
    }
}

/// ASP.NET's `[controller]` and `[action]` tokens: the controller class's
/// name without `Controller`, and the method's name.
fn aspnet_tokens(path: &str, def: &Definition) -> String {
    if !path.contains('[') {
        return path.to_string();
    }
    let class = def.container.rsplit('.').next().unwrap_or("");
    path.replace("[controller]", class.trim_end_matches("Controller"))
        .replace("[action]", &def.name)
}

/// A method read from text (`methods=["POST"]`) as one of the five verbs.
fn known_verb(method: &str) -> Option<&'static str> {
    ["GET", "POST", "PUT", "DELETE", "PATCH"]
        .into_iter()
        .find(|m| *m == method)
}

/// Every node in the tree, depth-first.
pub(super) fn walk(tree: &Tree) -> impl Iterator<Item = Node<'_>> {
    let mut stack = vec![tree.root_node()];
    std::iter::from_fn(move || {
        let node = stack.pop()?;
        let mut c = node.walk();
        stack.extend(node.named_children(&mut c));
        Some(node)
    })
}
