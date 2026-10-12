//! Reading the two sides of the comparison: source files as they were at a
//! git commit (from blobs, never touching the working tree), and as they
//! are on disk right now.
//!
//! Edge cases:
//! - `root` may be a subdirectory of the git repo — tree paths are re-based
//!   onto `root`, and anything outside it is skipped.
//! - Non-UTF-8 content and files over the size cap `idari index` uses are
//!   skipped silently: this is a diagnostic, not the authoritative index,
//!   so an unreadable file contributes nothing rather than failing the run.
//! - `--since` naming something that isn't a commit is a clear error.

use std::path::Path;

use anyhow::{Context, Result};

use crate::lang::Lang;
use crate::scan::{list_source_files, MAX_FILE_BYTES};

/// One source file's content at one point in time.
pub(super) struct SourceFile {
    pub(super) path: String, // repo-relative, forward slashes
    pub(super) content: String,
    pub(super) lang: Lang,
}

/// The working tree as it is right now, including uncommitted changes.
pub(super) fn working_tree(root: &Path) -> Result<Vec<SourceFile>> {
    let mut out = Vec::new();
    for (path, abs_path, lang) in list_source_files(root) {
        let Ok(metadata) = std::fs::metadata(&abs_path) else {
            continue;
        };
        if metadata.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&abs_path) else {
            continue;
        };
        out.push(SourceFile {
            path,
            content,
            lang,
        });
    }
    Ok(out)
}

/// Every source file as committed at `since`.
pub(super) fn at_commit(root: &Path, since: &str) -> Result<Vec<SourceFile>> {
    let repo = git2::Repository::discover(root)
        .context("not a git repository (or any parent directory)")?;
    let workdir = repo
        .workdir()
        .context("repository has no working directory (bare repo?)")?
        .canonicalize()
        .context("resolving repository working directory")?;
    // Empty when `root` is the repo root; otherwise the subdirectory to keep.
    let prefix = root
        .strip_prefix(&workdir)
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");

    // `changes` defaults to HEAD, so a repo with no commits yet hits this
    // first — worth naming the actual situation instead of echoing
    // libgit2's "revspec not found", which reads like a typo in the ref.
    let commit = repo
        .revparse_single(since)
        .with_context(|| {
            if since == "HEAD" {
                "this repo has no commits yet, so there's no 'before' to compare \
                 against. Commit once, then `idari changes` will show what \
                 happened since."
                    .to_string()
            } else {
                format!("resolving git ref '{since}'")
            }
        })?
        .peel_to_commit()
        .with_context(|| format!("'{since}' does not point at a commit"))?;
    let tree = commit.tree().context("reading commit tree")?;

    let mut out = Vec::new();
    tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
        if let Some(file) = read_blob(&repo, &prefix, dir, entry) {
            out.push(file);
        }
        git2::TreeWalkResult::Ok
    })
    .context("walking commit tree")?;
    Ok(out)
}

/// Files git sees as changed since `since` (committed or not, respecting
/// `.gitattributes` line-ending rules) that Idari doesn't parse: config,
/// Dockerfiles, project files. Nothing structural to diff, but a reviewer
/// should know `appsettings.json` changed. Paths relative to `root`.
pub(super) fn other_changed_files(root: &Path, since: &str) -> Result<Vec<String>> {
    let repo = git2::Repository::discover(root).context("not a git repository")?;
    let workdir = repo
        .workdir()
        .context("repository has no working directory")?
        .canonicalize()?;
    let prefix = root
        .strip_prefix(&workdir)
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");
    let tree = repo.revparse_single(since)?.peel_to_commit()?.tree()?;
    let mut opts = git2::DiffOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(true);
    let diff = repo.diff_tree_to_workdir_with_index(Some(&tree), Some(&mut opts))?;
    let mut out: Vec<String> = diff
        .deltas()
        .filter_map(|d| {
            d.new_file()
                .path()
                .or(d.old_file().path())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        })
        .filter_map(|p| {
            if prefix.is_empty() {
                Some(p)
            } else {
                p.strip_prefix(&format!("{prefix}/")).map(str::to_string)
            }
        })
        .filter(|p| {
            let is_source = p
                .rsplit_once('.')
                .and_then(|(_, ext)| Lang::from_extension(&ext.to_lowercase()))
                .is_some();
            !is_source && !crate::scan::is_generated(p)
        })
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// One tree entry → a `SourceFile`, or `None` if it's not a readable,
/// in-scope source file.
fn read_blob(
    repo: &git2::Repository,
    prefix: &str,
    dir: &str,
    entry: &git2::TreeEntry,
) -> Option<SourceFile> {
    if entry.kind() != Some(git2::ObjectType::Blob) {
        return None;
    }
    let full_path = format!("{dir}{}", entry.name().ok()?);
    let path = if prefix.is_empty() {
        full_path
    } else {
        full_path.strip_prefix(&format!("{prefix}/"))?.to_string() // outside `root`
    };
    if crate::scan::is_generated(&path) {
        return None;
    }
    let lang = path
        .rsplit_once('.')
        .and_then(|(_, ext)| Lang::from_extension(&ext.to_lowercase()))?;

    let blob = repo.find_blob(entry.id()).ok()?;
    if blob.size() as u64 > MAX_FILE_BYTES {
        return None;
    }
    let content = std::str::from_utf8(blob.content()).ok()?.to_string();
    Some(SourceFile {
        path,
        content,
        lang,
    })
}
