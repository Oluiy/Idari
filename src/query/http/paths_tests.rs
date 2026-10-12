//! Tests for `query/http/paths.rs`.

use super::{score, segments, Seg};
use crate::graph::Confidence;

fn conf(call: &str, route: &str) -> Option<Confidence> {
    score(call, None, route, None).map(|(c, _)| c)
}

#[test]
fn segments_drop_host_query_and_computed_base() {
    let (s, base) = segments("https://shop.io/api/Sales/{}?page=2");
    assert_eq!(
        s,
        vec![Seg::Lit("api".into()), Seg::Lit("sales".into()), Seg::Any]
    );
    assert!(!base);
    let (s, base) = segments("{}/sales/:id");
    assert_eq!(s, vec![Seg::Lit("sales".into()), Seg::Any]);
    assert!(base);
    let (s, _) = segments("/clients{}");
    assert_eq!(s, vec![Seg::Lit("clients".into())]);
}

#[test]
fn whole_path_matches_are_likely() {
    assert_eq!(
        conf("/api/sales/{}", "api/Sales/{id}"),
        Some(Confidence::Likely)
    );
    assert_eq!(
        conf("/users/<int:id>", "/users/{}"),
        Some(Confidence::Likely)
    );
}

#[test]
fn computed_base_explains_a_missing_prefix() {
    assert_eq!(conf("{}/sales", "api/sales"), Some(Confidence::Likely));
}

#[test]
fn partial_matches_need_two_literals_else_guess() {
    assert_eq!(conf("/v2/api/sales", "api/sales"), Some(Confidence::Likely));
    assert_eq!(conf("/api/health", "/health"), Some(Confidence::Guess));
}

#[test]
fn mismatches_do_not_link() {
    assert_eq!(conf("/api/sales", "/api/clients"), None);
    assert_eq!(conf("/{}", "/{id}"), None);
    assert_eq!(
        score("/api/sales", Some("POST"), "/api/sales", Some("GET")),
        None
    );
    assert!(score("/api/sales", None, "/api/sales", Some("GET")).is_some());
}
