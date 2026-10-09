//! `idari tour` — per service: entry points, what they call, what they touch.

use std::path::Path;

use anstream::{print, println};
use anyhow::Result;

use crate::query;
use crate::render;

use super::open_populated_store;

/// Runs `idari tour`: entry points per service and what each reaches.
pub fn run(path: &Path, json: bool, include_tests: bool) -> Result<()> {
    let store = open_populated_store(path)?;
    let tour = query::tour::build(&store, include_tests)?;
    if json {
        println!("{}", render::tour_json(&tour)?);
    } else {
        print!("{}", render::tour_dev(&tour));
    }
    Ok(())
}
