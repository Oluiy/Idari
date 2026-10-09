//! `idari serve` — the local web UI over the current index.

use std::path::Path;

use anyhow::Result;

use crate::web;

use super::ensure_dir;

/// Runs `idari serve`: the web UI over this repo's index.
pub fn run(path: &Path, port: u16) -> Result<()> {
    ensure_dir(path)?;
    web::run(path.join(".idari"), port)
}
