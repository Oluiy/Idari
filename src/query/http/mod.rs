//! Frontend-to-backend links: which served route (`[HttpGet("sales")]`)
//! each requested URL (`fetch("/api/sales")`) reaches. Matched by path
//! when asked (`paths.rs`), never stored as call edges, and always shown
//! tagged `[http]`: the link crosses a network boundary, and possibly a
//! language, on the strength of a URL pattern alone.
//!
//! A call with no matching route is reported too: it's either a route
//! Idari can't see (registered at runtime, another service) or a broken
//! link.

mod handlers;
mod paths;

use anyhow::Result;
use serde::Serialize;

use crate::graph::Confidence;
use crate::store::{HttpRow, HttpSide, Store};
use crate::testcode::is_test_code;

/// Most routes one call is linked to when several match equally well.
const MAX_TIES: usize = 3;

/// A frontend call matched to the backend route it reaches, with how sure the match is.
#[derive(Debug, Clone, Serialize)]
pub struct HttpLink {
    pub call: HttpRow,
    pub route: HttpRow,
    pub confidence: Confidence,
    /// The call is in test code. A test exercising an endpoint is a real
    /// caller, but it isn't the *frontend*, so `routes` keeps the two apart.
    pub is_test: bool,
}

/// Every route, every call-to-route link, and the calls that reach no route.
#[derive(Debug, Default, Serialize)]
pub struct HttpReport {
    pub routes: Vec<HttpRow>,
    pub links: Vec<HttpLink>,
    /// Calls that reach no route in this repo.
    pub unmatched: Vec<HttpRow>,
    /// The same, but made from test code. Kept apart so "check each one"
    /// stays about the app's own calls.
    pub unmatched_tests: Vec<HttpRow>,
}

impl HttpReport {
    /// Links into `symbol` (it handles the route) and out of it (it makes
    /// the request).
    pub fn for_symbol(&self, symbol: &str) -> (Vec<HttpLink>, Vec<HttpLink>) {
        let pick = |f: fn(&HttpLink) -> &HttpRow| -> Vec<HttpLink> {
            self.links
                .iter()
                .filter(|l| f(l).symbol == symbol)
                .cloned()
                .collect()
        };
        (pick(|l| &l.route), pick(|l| &l.call))
    }

    /// The calls reaching `route`, split: real callers first, test callers
    /// second. A test hitting an endpoint proves coverage, not a frontend.
    pub fn callers_of<'a>(&'a self, route: &HttpRow) -> (Vec<&'a HttpLink>, Vec<&'a HttpLink>) {
        self.links
            .iter()
            .filter(|l| {
                l.route.symbol == route.symbol
                    && l.route.line == route.line
                    && l.route.file == route.file
            })
            .partition(|l| !l.is_test)
    }
}

/// Routes registered only inside tests (a test server) aren't the app's
/// API: left out, so they never tie with the real route. Test *calls* stay,
/// flagged `is_test`, so callers can show coverage without calling a test
/// a frontend.
pub fn report(store: &Store) -> Result<HttpReport> {
    let mut routes = store.http_rows(HttpSide::Route)?;
    routes.retain(|r| !is_test_code(&r.file, &r.name));
    handlers::resolve(store, &mut routes)?;
    Ok(link(store.http_rows(HttpSide::Call)?, routes))
}

/// Each call to its best-matching routes. Several equally good routes are
/// all kept (up to `MAX_TIES`), as guesses: the URL alone can't choose.
pub fn link(calls: Vec<HttpRow>, routes: Vec<HttpRow>) -> HttpReport {
    let mut links = Vec::new();
    let mut unmatched = Vec::new();
    let mut unmatched_tests = Vec::new();
    for call in calls {
        let scored: Vec<(&HttpRow, Confidence, usize)> = routes
            .iter()
            .filter_map(|r| {
                let (c, s) = paths::score(
                    &call.path,
                    call.method.as_deref(),
                    &r.path,
                    r.method.as_deref(),
                )?;
                Some((r, c, s))
            })
            .collect();
        let Some(best) = scored.iter().map(|(_, _, s)| *s).max() else {
            if is_test_code(&call.file, &call.name) {
                unmatched_tests.push(call);
            } else {
                unmatched.push(call);
            }
            continue;
        };
        let top: Vec<_> = scored
            .into_iter()
            .filter(|(_, _, s)| *s == best)
            .take(MAX_TIES)
            .collect();
        let tied = top.len() > 1;
        for (route, confidence, _) in top {
            links.push(HttpLink {
                call: call.clone(),
                route: route.clone(),
                confidence: if tied { Confidence::Guess } else { confidence },
                is_test: is_test_code(&call.file, &call.name),
            });
        }
    }
    HttpReport {
        routes,
        links,
        unmatched,
        unmatched_tests,
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
