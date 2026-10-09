//! `idari changes --since <ref>` — structural drift since a git ref.
//! Everything, including pattern conformance and the callers of changed
//! signatures, comes from `changes::diff`, which graphs both snapshots in
//! memory: `.idari/` is never read or written here.

use std::path::Path;

use anstream::{print, println};
use anyhow::Result;

use crate::{changes, render};

/// Runs `idari changes`: the structural diff since `since`, as text or JSON.
pub fn run(path: &Path, since: &str, json: bool, include_tests: bool) -> Result<()> {
    let report = changes::diff(path, since, include_tests)?;
    if json {
        println!("{}", render::changes_json(&report)?);
    } else {
        print!("{}", render::changes_dev(&report));
    }
    Ok(())
}
