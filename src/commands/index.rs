//! `idari index [--full]` — scan the repo and (re)build the local index.

use std::path::Path;

use anstream::println;
use anyhow::{Context, Result};

use crate::{index, scan};

use super::open_store;
use super::progress::spinner;

/// Runs `idari index`: scans for changed files and re-indexes them (all of them after an upgrade or
/// with --full).
pub fn run(path: &Path, full: bool) -> Result<()> {
    let store = open_store(path)?;
    // Built by another Idari version: it may have extracted less (or
    // differently), so rebuild everything rather than trust unchanged files.
    let upgraded = !full && store.built_by_other_version()?;
    if upgraded {
        let by = match store.indexed_by()? {
            Some(v) => format!("idari {v}"),
            None => "an older idari".to_string(),
        };
        eprintln!(
            "index was built by {by}: rebuilding it all for {}",
            crate::store::IDARI_VERSION
        );
    }
    let full = full || upgraded;

    let bar = spinner();
    bar.set_message("Scanning files…");
    let outcome = store.transaction(|| scan::scan(path, &store, full))?;

    // `scan` canonicalizes its own root; `index` needs the same absolute
    // base to join repo-relative paths back into real files.
    let root = path
        .canonicalize()
        .with_context(|| format!("resolving {}", path.display()))?;

    // Changed files, plus unchanged ones that call into them (their links
    // were cleared with the changed file, so they're rebuilt too).
    let to_index: Vec<String> = outcome
        .changed
        .iter()
        .chain(&outcome.relinked)
        .cloned()
        .collect();
    if !to_index.is_empty() {
        bar.set_message(format!(
            "Extracting and resolving {} file(s)…",
            to_index.len()
        ));
        index::index_changed_files(&store, &root, &to_index)?;
    }
    bar.finish_and_clear();
    if full || store.indexed_by()?.is_none() {
        store.set_indexed_by_this_version()?;
    }

    println!(
        "{}",
        crate::render::index_summary(
            outcome.added,
            outcome.updated,
            outcome.unchanged,
            outcome.removed,
            store.file_count()?
        )
    );
    for (p, reason) in &outcome.skipped {
        eprintln!("skipped {p}: {reason}");
    }
    Ok(())
}
