//! One file per CLI subcommand: each takes already-parsed arguments, does
//! the work by calling into the library layers (`scan`, `index`, `query`,
//! `render`, `changes`, `web`), and prints the result. Argument parsing
//! itself lives in `src/cli/`; `main.rs` only connects the two.
//!
//! Printing uses `anstream`'s `print!`/`println!`, which strip the ANSI
//! color codes `render/` emits whenever output isn't a terminal (piped to a
//! file or `grep`) or `NO_COLOR` is set.

pub mod changes;
pub mod explain;
pub mod index;
pub mod map;
pub mod pin;
pub mod routes;
pub mod serve;
pub mod tour;

mod progress;

use std::path::Path;

use anyhow::{bail, Context, Result};

use crate::store::Store;

/// Opens (creating if needed) the index under `<path>/.idari/`.
pub(crate) fn open_store(path: &Path) -> Result<Store> {
    ensure_dir(path)?;
    let idari_dir = path.join(".idari");
    std::fs::create_dir_all(&idari_dir)
        .with_context(|| format!("creating {}", idari_dir.display()))?;
    Store::open(&idari_dir)
}

/// Opens the index and fails with a clear next step if nothing's in it.
pub(crate) fn open_populated_store(path: &Path) -> Result<Store> {
    let store = open_store(path)?;
    if store.file_count()? == 0 {
        bail!("index is empty — run `idari index` first");
    }
    if store.built_by_other_version()? {
        eprintln!(
            "note: this index was built by another idari version; run `idari index` to refresh it"
        );
    }
    Ok(store)
}

/// Fails with a clear message when `path` isn't a directory.
pub(crate) fn ensure_dir(path: &Path) -> Result<()> {
    if !path.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    Ok(())
}
