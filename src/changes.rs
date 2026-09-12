//! `idari changes --since <git-ref>`: a structural diff between a past
//! commit and the current working tree — the drift detector (plan §"the
//! four commands").
//!
//! Deliberately independent of the persisted `.idari` index and the
//! `src/index.rs` resolution pipeline: every fact this command reports
//! (symbol identity, effects, raw import text, file layout) is already
//! present on a bare `Definition`/`RawImport` *before* cross-file
//! resolution ever runs, so this reads two point-in-time snapshots — the
//! old commit via git blobs, the new one via the working tree — and diffs
//! the extracted facts directly. No SQLite, no writes, safe to run without
//! ever having run `idari index`.
//!
//! Symbol identity here is intentionally *not* the persisted `SymbolId`
//! (which bakes in the module path — exactly what changed when a symbol
//! moves). Instead, a `move_key` covers everything the persisted id does
//! *except* the file: language, container chain, name, kind, arity,
//! param_hash. Two definitions sharing a move_key in both snapshots but
//! different files are reported as "moved" — but *only* when that key is
//! unique on both sides. Two unrelated classes that happen to share a name
//! (`Foo.bar` defined in two different files) would collide in a flat
//! move-key space; rather than guess which pairing is the "real" move
//! (ARCHITECTURE.md §4.3's rule applies here too), an ambiguous key is left
//! to fall through as an independent add/remove on each side.
//!
//! Edge cases:
//! - `root` may be a subdirectory of the git repo, not the repo root
//!   itself — paths from the git tree are re-based onto `root` by stripping
//!   the workdir-to-root prefix.
//! - A path outside `root` (if `root` is a subdirectory) is simply not
//!   yielded by the tree walk's prefix filter.
//! - Non-UTF-8 blob content, and blobs over the same size cap `idari index`
//!   applies, are skipped silently — this command is a diagnostic, not the
//!   authoritative index, so an unreadable file just doesn't contribute
//!   facts rather than failing the whole comparison.
//! - `--since` naming something that isn't a commit (a blob, a tree) is a
//!   clear error, not a confusing downstream failure.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::graph::{Attr, EffectSet, SymbolKind};
use crate::lang::{self, Lang};
use crate::scan::{list_source_files, MAX_FILE_BYTES};

#[derive(Serialize, Clone)]
pub struct SymbolFact {
    pub qualified: String,
    pub kind: SymbolKind,
    pub file: String,
    pub attrs: Vec<Attr>,
    #[serde(skip)]
    effects: EffectSet,
}

#[derive(Serialize)]
pub struct ChangeReport {
    pub since: String,
    pub added: Vec<SymbolFact>,
    pub removed: Vec<SymbolFact>,
    /// (new fact, file it moved *from*)
    pub moved: Vec<(SymbolFact, String)>,
    /// (symbol, newly-gained effect names)
    pub new_effects: Vec<(SymbolFact, Vec<&'static str>)>,
    pub new_external_deps: Vec<String>,
    pub removed_external_deps: Vec<String>,
    pub new_top_level_dirs: Vec<String>,
    pub removed_top_level_dirs: Vec<String>,
}

struct Snapshot {
    symbols: HashMap<String, Vec<SymbolFact>>,
    externals: HashSet<String>,
    top_level_dirs: HashSet<String>,
}

pub fn diff(root: &Path, since: &str) -> Result<ChangeReport> {
    let root = root
        .canonicalize()
        .with_context(|| format!("resolving {}", root.display()))?;
    let old = extract_snapshot(read_old_snapshot(&root, since)?);
    let new = extract_snapshot(read_new_snapshot(&root)?);

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut moved = Vec::new();
    let mut new_effects = Vec::new();

    let all_keys: HashSet<&String> = old.symbols.keys().chain(new.symbols.keys()).collect();
    for key in all_keys {
        match (old.symbols.get(key), new.symbols.get(key)) {
            (None, Some(nv)) => added.extend(nv.iter().cloned()),
            (Some(ov), None) => removed.extend(ov.iter().cloned()),
            (Some(ov), Some(nv)) if ov.len() == 1 && nv.len() == 1 => {
                let (o, n) = (&ov[0], &nv[0]);
                if o.file != n.file {
                    moved.push((n.clone(), o.file.clone()));
                }
                let gained = gained_effects(&o.effects, &n.effects);
                if !gained.is_empty() {
                    new_effects.push((n.clone(), gained));
                }
            }
            // Ambiguous on one or both sides: too uncertain to claim a
            // specific pairing moved or changed — never guess.
            _ => {}
        }
    }

    Ok(ChangeReport {
        since: since.to_string(),
        added,
        removed,
        moved,
        new_effects,
        new_external_deps: new.externals.difference(&old.externals).cloned().collect(),
        removed_external_deps: old.externals.difference(&new.externals).cloned().collect(),
        new_top_level_dirs: new
            .top_level_dirs
            .difference(&old.top_level_dirs)
            .cloned()
            .collect(),
        removed_top_level_dirs: old
            .top_level_dirs
            .difference(&new.top_level_dirs)
            .cloned()
            .collect(),
    })
}

fn gained_effects(old: &EffectSet, new: &EffectSet) -> Vec<&'static str> {
    let mut out = Vec::new();
    if new.io && !old.io {
        out.push("file I/O");
    }
    if new.net && !old.net {
        out.push("network");
    }
    if new.db && !old.db {
        out.push("database");
    }
    if new.env && !old.env {
        out.push("environment");
    }
    if new.process && !old.process {
        out.push("subprocess");
    }
    if new.global_mut && !old.global_mut {
        out.push("mutates globals");
    }
    out
}

fn move_key(
    lang: Lang,
    container: &str,
    name: &str,
    kind: SymbolKind,
    arity: Option<u8>,
    param_hash: Option<&str>,
) -> String {
    format!("{lang}\u{1}{container}\u{1}{name}\u{1}{kind:?}\u{1}{arity:?}\u{1}{param_hash:?}")
}

fn extract_snapshot(files: Vec<(String, String, Lang)>) -> Snapshot {
    let mut internal_modules = HashSet::new();
    let mut top_level_dirs = HashSet::new();
    for (rel_path, _, file_lang) in &files {
        internal_modules.insert(lang::module_path_for(*file_lang, rel_path));
        if let Some((dir, _)) = rel_path.split_once('/') {
            top_level_dirs.insert(dir.to_string());
        }
    }

    let mut symbols: HashMap<String, Vec<SymbolFact>> = HashMap::new();
    let mut externals = HashSet::new();

    for (rel_path, content, file_lang) in &files {
        let Some(extractor) = lang::extractor_for(*file_lang) else {
            continue;
        };
        let Some(tree) = extractor.parse(content, rel_path) else {
            continue;
        };
        let module_path = lang::module_path_for(*file_lang, rel_path);

        for def in extractor.definitions(&tree, content, rel_path) {
            if def.kind == SymbolKind::Module {
                continue;
            }
            let key = move_key(
                *file_lang,
                &def.container,
                &def.name,
                def.kind,
                def.arity,
                def.param_hash.as_deref(),
            );
            let qualified = if def.container.is_empty() {
                format!("{module_path}.{}", def.name)
            } else {
                format!("{module_path}.{}.{}", def.container, def.name)
            };
            symbols.entry(key).or_default().push(SymbolFact {
                qualified,
                kind: def.kind,
                file: rel_path.clone(),
                attrs: def.attrs,
                effects: def.effects,
            });
        }

        for imp in extractor.imports(&tree, content, rel_path) {
            let is_relative = imp.module.starts_with('.') || imp.relative_level > 0;
            if is_relative || imp.module.is_empty() {
                continue;
            }
            // Python binds `import a.b.c` under top segment `a` — check
            // that, not the full dotted path, against indexed modules.
            let top_segment = imp.module.split('.').next().unwrap_or(&imp.module);
            if !internal_modules.contains(&imp.module) && !internal_modules.contains(top_segment) {
                externals.insert(imp.module.clone());
            }
        }
    }

    Snapshot {
        symbols,
        externals,
        top_level_dirs,
    }
}

fn read_new_snapshot(root: &Path) -> Result<Vec<(String, String, Lang)>> {
    let mut out = Vec::new();
    for (rel_path, abs_path, file_lang) in list_source_files(root) {
        let Ok(metadata) = std::fs::metadata(&abs_path) else {
            continue;
        };
        if metadata.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&abs_path) else {
            continue;
        };
        out.push((rel_path, content, file_lang));
    }
    Ok(out)
}

fn read_old_snapshot(root: &Path, since: &str) -> Result<Vec<(String, String, Lang)>> {
    let repo = git2::Repository::discover(root)
        .context("not a git repository (or any parent directory)")?;
    let workdir = repo
        .workdir()
        .context("repository has no working directory (bare repo?)")?
        .canonicalize()
        .context("resolving repository working directory")?;
    // `root` may be the repo root itself (prefix empty) or a subdirectory
    // of it — either way, tree paths get re-based onto `root` below.
    let prefix = root
        .strip_prefix(&workdir)
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");

    let obj = repo
        .revparse_single(since)
        .with_context(|| format!("resolving git ref '{since}'"))?;
    let commit = obj
        .peel_to_commit()
        .with_context(|| format!("'{since}' does not point at a commit"))?;
    let tree = commit.tree().context("reading commit tree")?;

    let mut out = Vec::new();
    tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
        if entry.kind() != Some(git2::ObjectType::Blob) {
            return git2::TreeWalkResult::Ok;
        }
        let Ok(name) = entry.name() else {
            return git2::TreeWalkResult::Ok;
        };
        let full_path = format!("{dir}{name}");

        let rel_path = if prefix.is_empty() {
            full_path
        } else {
            match full_path.strip_prefix(&format!("{prefix}/")) {
                Some(rest) => rest.to_string(),
                None => return git2::TreeWalkResult::Ok, // outside `root`
            }
        };

        let Some(file_lang) = rel_path
            .rsplit_once('.')
            .and_then(|(_, ext)| Lang::from_extension(&ext.to_lowercase()))
        else {
            return git2::TreeWalkResult::Ok;
        };

        if let Ok(blob) = repo.find_blob(entry.id()) {
            if (blob.size() as u64) <= MAX_FILE_BYTES {
                if let Ok(text) = std::str::from_utf8(blob.content()) {
                    out.push((rel_path, text.to_string(), file_lang));
                }
            }
        }
        git2::TreeWalkResult::Ok
    })
    .context("walking commit tree")?;

    Ok(out)
}
