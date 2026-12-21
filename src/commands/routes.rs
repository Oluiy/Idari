//! `idari routes` — every HTTP route the code serves, the frontend calls
//! that reach each one (tagged `[http]`), and the calls that reach nothing.

use std::path::Path;

use anstream::{print, println};
use anyhow::Result;

use crate::query;
use crate::render;

use super::open_populated_store;

/// Runs `idari routes`: routes, the calls reaching each, and calls reaching none.
pub fn run(path: &Path, json: bool, include_tests: bool) -> Result<()> {
    let store = open_populated_store(path)?;
    let report = query::http::report(&store)?;
    if json {
        println!("{}", render::routes_json(&report)?);
    } else {
        print!("{}", render::routes_dev(&report, include_tests));
    }
    Ok(())
}
