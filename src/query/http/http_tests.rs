//! Tests for `query/http/mod.rs`.

use super::link;
use crate::graph::Confidence;
use crate::store::HttpRow;

fn row(symbol: &str, method: Option<&str>, path: &str) -> HttpRow {
    HttpRow {
        symbol: symbol.into(),
        name: symbol.into(),
        file: "f".into(),
        method: method.map(Into::into),
        path: path.into(),
        line: 1,
        handler: None,
    }
}

#[test]
fn links_each_call_to_its_route_and_reports_the_rest() {
    let routes = vec![
        row("List", Some("GET"), "api/Sales"),
        row("Create", Some("POST"), "api/Sales"),
        row("Get", Some("GET"), "api/Sales/{id}"),
    ];
    let calls = vec![
        row("load", Some("GET"), "/api/sales"),
        row("save", Some("POST"), "/api/sales"),
        row("one", None, "/api/sales/{}"),
        row("gone", Some("GET"), "/api/refunds"),
    ];
    let r = link(calls, routes);
    let pairs: Vec<_> = r
        .links
        .iter()
        .map(|l| {
            (
                l.call.symbol.as_str(),
                l.route.symbol.as_str(),
                l.confidence,
            )
        })
        .collect();
    assert_eq!(
        pairs,
        vec![
            ("load", "List", Confidence::Likely),
            ("save", "Create", Confidence::Likely),
            ("one", "Get", Confidence::Likely),
        ]
    );
    assert_eq!(r.unmatched.len(), 1);
    assert_eq!(r.unmatched[0].symbol, "gone");
}

#[test]
fn equally_good_routes_are_all_guesses() {
    let routes = vec![
        row("A", Some("GET"), "a/items"),
        row("B", Some("GET"), "b/items"),
    ];
    let r = link(vec![row("c", None, "{}/items")], routes);
    assert_eq!(r.links.len(), 2);
    assert!(r.links.iter().all(|l| l.confidence == Confidence::Guess));
}

/// Same row, but in a file `is_test_code` recognises.
fn test_row(symbol: &str, method: Option<&str>, path: &str) -> HttpRow {
    HttpRow {
        file: "tests/test_api.py".into(),
        ..row(symbol, method, path)
    }
}

/// A test hitting an endpoint is a real caller, but not a frontend one:
/// `callers_of` keeps the two apart so `routes` can summarise the tests.
#[test]
fn test_calls_are_flagged_and_split_from_app_callers() {
    let route = row("List", Some("GET"), "api/sales");
    let r = link(
        vec![
            row("loadSales", Some("GET"), "/api/sales"),
            test_row("test_list_sales", Some("GET"), "/api/sales"),
            row("callCdn", Some("GET"), "https://cdn.example.com/lib.js"),
            test_row(
                "test_calls_cdn",
                Some("GET"),
                "https://cdn.example.com/lib.js",
            ),
        ],
        vec![route.clone()],
    );
    assert_eq!(r.links.len(), 2);
    // A call reaching nothing is split the same way.
    assert_eq!(
        r.unmatched
            .iter()
            .map(|c| c.symbol.as_str())
            .collect::<Vec<_>>(),
        ["callCdn"]
    );
    assert_eq!(
        r.unmatched_tests
            .iter()
            .map(|c| c.symbol.as_str())
            .collect::<Vec<_>>(),
        ["test_calls_cdn"]
    );
    let (app, tests) = r.callers_of(&route);
    assert_eq!(
        app.iter()
            .map(|l| l.call.symbol.as_str())
            .collect::<Vec<_>>(),
        ["loadSales"]
    );
    assert_eq!(
        tests
            .iter()
            .map(|l| l.call.symbol.as_str())
            .collect::<Vec<_>>(),
        ["test_list_sales"]
    );
}
