//! Walk a repo, hash files, and reconcile against the stored index.
//!
//! Edge cases handled here (see also ARCHITECTURE.md §5):
//! - `.gitignore` / `.git/info/exclude` / global gitignore are honored via
//!   the `ignore` crate's default filters; hidden files/dirs (dotfiles,
//!   including `.idari` and `.git` themselves) are skipped by default too.
//!   `.idari` is *also* excluded explicitly below so a future `--hidden`
//!   flag can never make Idari index its own database.
//! - Symlinks are never followed (`follow_links(false)`) — prevents
//!   symlink cycles from hanging the walk. A symlink that is itself a file
//!   entry is still read (the OS follows it for a single `read`), but a
//!   broken symlink is caught as a read error and skipped, not a crash.
//! - Oversized files (default cap 5 MiB) are skipped with a reason rather
//!   than hashed/held in memory — almost always vendored/minified/generated
//!   content that isn't hand-written source, and gitignore is expected to
//!   catch most of it anyway; this is the backstop for what isn't.
//! - Read errors (permission denied, file deleted between listing and
//!   reading, race with another process) are caught per-file and recorded
//!   as skips; one bad file never aborts the whole scan.
//! - Paths are stored repo-relative with forward slashes, so the index
//!   is stable across OSes and doesn't leak the absolute filesystem layout.
//! - A file whose path is not valid UTF-8 is skipped (rare on macOS/Windows,
//!   but a lossy conversion could silently point future reads at the wrong
//!   file, which is worse than not indexing it).
//! - Unchanged files (same content hash as last index) are not rewritten —
//!   this is what makes a second `idari index` run on an untouched repo a
//!   true no-op against the database.
//! - Files present in the index but no longer found on disk (deleted, or
//!   renamed — file-level rename is indistinguishable from delete+add; real
//!   move detection is symbol-level and lands in Phase 4) are removed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use ignore::WalkBuilder;

use crate::graph::GraphStore;
use crate::lang::Lang;
use crate::store::{FileRecord, Store};

/// Files larger than this are skipped as "almost certainly not hand-written
/// source" (vendored bundles, generated code, lockfiles that slipped past
/// gitignore). Not user-configurable yet; revisit if that proves wrong.
pub(crate) const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

/// Every file under `root` that's a v1-recognized source file per the same
/// rules `scan()` itself applies (gitignore/hidden/`.idari`/symlinks/valid
/// UTF-8 path) — shared with `src/changes.rs`, which needs the same file
/// set for its own (read-only, non-indexing) snapshot of a revision. Does
/// *not* apply the size cap or read content; that stays each caller's own
/// job since `scan()` needs it for skip-reporting and `changes` doesn't.
pub fn list_source_files(root: &Path) -> Vec<(String, PathBuf, Lang)> {
    let walker = WalkBuilder::new(root)
        .follow_links(false)
        .standard_filters(true)
        .filter_entry(|entry| entry.file_name() != ".idari")
        .build();

    let mut out = Vec::new();
    for entry in walker {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let abs_path = entry.path();
        let Some(rel_path) = relative_utf8_path(root, abs_path) else {
            continue;
        };
        let Some(lang) = abs_path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(|e| Lang::from_extension(&e.to_lowercase()))
        else {
            continue;
        };
        out.push((rel_path, abs_path.to_path_buf(), lang));
    }
    out
}

#[derive(Debug, Default)]
pub struct ScanOutcome {
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub removed: usize,
    pub skipped: Vec<(String, String)>, // (path, reason)
    /// Paths that were added or updated this run — what the indexer
    /// (src/index.rs) needs to (re)extract. Unchanged files are
    /// deliberately excluded (that's the incremental win).
    pub changed: Vec<String>,
}

pub fn scan(root: &Path, store: &Store) -> Result<ScanOutcome> {
    let root = root
        .canonicalize()
        .with_context(|| format!("resolving root {}", root.display()))?;

    let mut outcome = ScanOutcome::default();
    let mut seen: HashSet<String> = HashSet::new();
    let now = unix_now();

    for (rel_path, abs_path, lang) in list_source_files(&root) {
        let metadata = match std::fs::metadata(&abs_path) {
            Ok(m) => m,
            Err(e) => {
                outcome
                    .skipped
                    .push((rel_path, format!("stat failed: {e}")));
                continue;
            }
        };

        if metadata.len() > MAX_FILE_BYTES {
            outcome
                .skipped
                .push((rel_path, format!("exceeds {MAX_FILE_BYTES} byte cap")));
            continue;
        }

        let bytes = match std::fs::read(&abs_path) {
            Ok(b) => b,
            Err(e) => {
                // Broken symlink, permission denied, deleted mid-scan, etc.
                outcome
                    .skipped
                    .push((rel_path, format!("read failed: {e}")));
                continue;
            }
        };

        seen.insert(rel_path.clone());

        let hash = blake3::hash(&bytes).to_hex().to_string();

        match store.file_hash(&rel_path)? {
            Some(existing) if existing == hash => {
                outcome.unchanged += 1;
                continue; // true no-op: no write issued for this row
            }
            Some(_) => {
                // Stale symbols/edges from the old content must go before
                // the file row (and its hash) is overwritten — otherwise a
                // symbol whose only span was here would be orphaned with no
                // way to find it again (ARCHITECTURE.md §5).
                store.clear_file(&rel_path)?;
                outcome.updated += 1;
            }
            None => outcome.added += 1,
        }
        outcome.changed.push(rel_path.clone());

        let mtime = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0); // filesystem doesn't report mtime: not fatal, just untracked

        store.upsert_file(
            &FileRecord {
                path: rel_path,
                hash,
                lang: Some(lang.as_str().to_string()),
                size: metadata.len() as i64,
                mtime,
            },
            now,
        )?;
    }

    for indexed_path in store.all_file_paths()? {
        if !seen.contains(&indexed_path) {
            store.clear_file(&indexed_path)?; // graph rows first, same ordering reason as above
            store.delete_file(&indexed_path)?;
            outcome.removed += 1;
        }
    }

    Ok(outcome)
}

/// Repo-relative path with forward slashes, or `None` if any component
/// isn't valid UTF-8.
fn relative_utf8_path(root: &Path, abs: &Path) -> Option<String> {
    let rel = abs.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in rel.components() {
        parts.push(component.as_os_str().to_str()?.to_string());
    }
    Some(parts.join("/"))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
