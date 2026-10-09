//! `idari explain <symbol>` — what it is, what it calls, what calls it.

use std::path::Path;

use anstream::{print, println};
use anyhow::Result;

use crate::query;
use crate::render::{self, Level};
use crate::store::Store;

use super::open_store;

/// How many hops `--level architect`'s blast radius follows.
const BLAST_RADIUS_DEPTH: u32 = 3;

/// Runs `idari explain`: every symbol with that name, at the chosen detail level.
pub fn run(path: &Path, symbol: &str, json: bool, level: Level) -> Result<()> {
    let store = open_store(path)?;
    let result = query::explain(&store, symbol)?;
    if json {
        println!("{}", render::explain_json(&result)?);
        return Ok(());
    }
    match level {
        Level::Novice => print!("{}", render::explain_novice(&result)),
        Level::Dev => print!("{}", render::explain_dev(&result)),
        Level::Architect => {
            let blast_radii = result
                .matches
                .iter()
                .map(|m| query::blast_radius(&store, &m.symbol.id, BLAST_RADIUS_DEPTH))
                .collect::<Result<Vec<_>>>()?;
            print!("{}", render::explain_architect(&result, &blast_radii));
        }
    }
    if level != Level::Novice {
        print_pattern_roles(&store, &result)?;
    }
    Ok(())
}

/// Where the symbol sits in a design pattern, if anywhere: "one of 5
/// Verifier implementations, chosen by verifier_for". Often the fastest
/// way to understand an unfamiliar type is to see its siblings.
fn print_pattern_roles(store: &Store, result: &query::ExplainResult) -> Result<()> {
    if result.matches.is_empty() {
        return Ok(());
    }
    let patterns = match &result.patterns {
        Some(p) => p.clone(),
        None => query::patterns::detect_in_store(store, false)?,
    };
    for m in &result.matches {
        for role in render::role_of(&m.symbol.qualified, &patterns) {
            println!("{}", render::role_line(&m.symbol.name, &role));
        }
    }
    Ok(())
}
