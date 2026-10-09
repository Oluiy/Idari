//! `idari map` — hotspots, possibly-dead code, and import cycles.

use std::path::Path;

use anstream::{print, println};
use anyhow::Result;

use crate::query;
use crate::render::{self, Level};

use super::open_populated_store;

/// Runs `idari map`: hotspots, patterns, possibly-unused code and cycles.
pub fn run(path: &Path, json: bool, level: Level, include_tests: bool) -> Result<()> {
    let store = open_populated_store(path)?;
    let result = query::map::build_map(&store, path, include_tests)?;
    if json {
        println!("{}", render::map_json(&result)?);
        return Ok(());
    }
    match level {
        Level::Novice => print!("{}", render::map_novice(&result)),
        // `map`'s dev listing already contains everything an architect
        // view would add, so the two share one renderer.
        Level::Dev | Level::Architect => print!("{}", render::map_dev(&result)),
    }
    Ok(())
}
