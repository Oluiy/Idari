//! `idari routes`: every route the backend serves, which frontend calls
//! reach it, and the calls that reach nothing. Plus the `[http]` lines
//! `explain` shows. Every link is tagged `[http]`, and `[likely]`/`[guess]`
//! too: it was matched by URL pattern, not followed through code.

use anyhow::Result;

use crate::graph::Confidence;
use crate::query::http::{HttpLink, HttpReport};
use crate::store::HttpRow;

use super::style::{styled, COUNT, DIM, GUESS, HEADING, HTTP, LIKELY, NAME, PATH};

/// `[http] [likely]`: both tags, always.
pub(super) fn tags(confidence: Confidence) -> String {
    let conf = match confidence {
        Confidence::Guess => styled(GUESS, "[guess]"),
        _ => styled(LIKELY, "[likely]"),
    };
    format!("{} {conf}", styled(HTTP, "[http]"))
}

/// `GET /api/sales`.
fn endpoint(row: &HttpRow) -> String {
    let method = row.method.as_deref().unwrap_or("ANY");
    match row.path.as_str() {
        "{}" => format!("{method} (URL built in code)"),
        path => format!("{method} {path}"),
    }
}

/// Who: the symbol's name, or the file when it's file-level code.
fn who(row: &HttpRow) -> String {
    let name = if row.name.is_empty() {
        &row.file
    } else {
        &row.name
    };
    styled(NAME, name)
}

/// A row's location as `file:line`.
fn at(row: &HttpRow) -> String {
    styled(PATH, &format!("{}:{}", row.file, row.line))
}

/// One `explain` line: the other end of the link. `incoming` = this symbol
/// handles the route and the line names the frontend caller.
pub(super) fn link_line(link: &HttpLink, incoming: bool) -> String {
    let other = if incoming { &link.call } else { &link.route };
    format!(
        "    {} {} at {} {}\n",
        styled(DIM, &endpoint(&link.call)),
        who(other),
        at(other),
        tags(link.confidence)
    )
}

/// The routes report as JSON.
pub fn routes_json(report: &HttpReport) -> Result<String> {
    Ok(serde_json::to_string_pretty(report)?)
}

/// The routes report as text: each route with its callers, then calls that reach none.
pub fn routes_dev(report: &HttpReport) -> String {
    if report.routes.is_empty() && report.unmatched.is_empty() {
        return "No HTTP routes or HTTP calls found. (Index out of date? Run `idari index`.)\n"
            .to_string();
    }
    let mut out = format!(
        "{} ({})\n",
        styled(HEADING, "routes served"),
        styled(COUNT, &report.routes.len().to_string())
    );
    for route in &report.routes {
        out.push_str(&format!(
            "  {} -> {} at {}\n",
            styled(NAME, &endpoint(route)),
            who(route),
            at(route)
        ));
        let callers: Vec<_> = report
            .links
            .iter()
            .filter(|l| {
                l.route.symbol == route.symbol
                    && l.route.line == route.line
                    && l.route.file == route.file
            })
            .collect();
        for link in &callers {
            out.push_str(&format!(
                "      called by {} at {} {}\n",
                who(&link.call),
                at(&link.call),
                tags(link.confidence)
            ));
        }
        if callers.is_empty() {
            out.push_str(&format!(
                "      {}\n",
                styled(DIM, "no caller found in this repo")
            ));
        }
    }
    if !report.unmatched.is_empty() {
        out.push_str(&format!(
            "\n{} ({})\n",
            styled(HEADING, "calls that reach no route here"),
            styled(COUNT, &report.unmatched.len().to_string())
        ));
        out.push_str(&format!(
            "  {}\n",
            styled(
                DIM,
                "another service, a route registered at runtime, or a broken link: check each"
            )
        ));
        for call in &report.unmatched {
            out.push_str(&format!(
                "  {} from {} at {}\n",
                styled(NAME, &endpoint(call)),
                who(call),
                at(call)
            ));
        }
    }
    out.push_str(&format!(
        "\n{} {}\n",
        styled(HTTP, "[http]"),
        styled(
            DIM,
            "= matched by URL pattern, not followed through code; check it before relying on it"
        )
    ));
    out
}
