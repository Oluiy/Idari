//! Orchestrates extraction + resolution + persistence for changed files
//! (ARCHITECTURE.md §6 pipeline). Generic over language via `lang::`'s
//! registry — nothing here branches on `Lang` directly.
//!
//! Layout:
//! - `extract.rs` — pass 1: parse one file, persist its symbols and imports
//! - `resolve.rs` — pass 2: turn one file's references into edges
//! - `tiers.rs`   — the resolution tiers pass 2 tries, strongest first
//!
//! Two passes, not one, for a correctness reason: if changed files A and B
//! import each other, resolving A's references before B is persisted would
//! wrongly mark them external. So pass 1 persists every changed file's own
//! symbols and imports; by pass 2, all of them are queryable exactly like
//! any unchanged file's.
//!
//! Which files are re-resolved: the changed ones, plus unchanged files
//! that already linked into them (`scan::ScanOutcome::relinked`), since
//! clearing a changed file deletes the links pointing at it.
//!
//! Known limitation: a *new* link isn't found in an unchanged file. If A
//! starts defining a name that unchanged B already calls, B gets no edge
//! until B changes, or `idari index --full`.

mod extract;
mod resolve;
mod tiers;

#[cfg(test)]
mod fixture_tests;

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;

use crate::lang::{self, Lang, ProjectContext};
use crate::store::Store;

use extract::{analyze_all, persist, LangContext};
use resolve::resolve_file_refs;

/// Re-extracts and re-resolves every file in `changed` (repo-relative
/// paths), each dispatched to its own language's extractor/resolver.
/// Method names so common across libraries (`Close`, `Get`, `Set`) that a
/// match on the name alone, with the receiver's type unknown, isn't
/// evidence. Shared by resolution and `explain`'s untyped callers.
pub fn is_common_method_name(name: &str) -> bool {
    tiers::COMMON_METHOD_NAMES.contains(&name)
}

/// Re-indexes these files: reads them, extracts, stores, then resolves their links.
pub fn index_changed_files(store: &Store, root: &Path, changed: &[String]) -> Result<()> {
    let mut sources = Vec::with_capacity(changed.len());
    for file in changed {
        match std::fs::read_to_string(root.join(file)) {
            Ok(src) => sources.push((file.clone(), src)),
            // e.g. non-UTF-8 despite an extension match: skip, don't abort
            Err(e) => eprintln!("skipping {file}: {e}"),
        }
    }
    index_sources(store, root, &sources)
}

/// Indexes file contents that never touched the disk (a git snapshot) into
/// a throwaway in-memory store. Same pipeline as `idari index`, so the
/// graph is exactly as precise; used by `changes` to compare the *old*
/// commit's call graph with the new one. Project config (tsconfig paths,
/// go.mod) is read from `root` as it is now.
pub fn index_in_memory(root: &Path, sources: &[(String, String)]) -> Result<Store> {
    let store = Store::open_in_memory()?;
    for (path, src) in sources {
        let lang = path
            .rsplit_once('.')
            .and_then(|(_, ext)| Lang::from_extension(ext));
        store.upsert_file(
            &crate::store::FileRecord {
                path: path.clone(),
                hash: String::new(),
                lang: lang.map(|l| l.as_str().to_string()),
                size: src.len() as i64,
                mtime: 0,
            },
            0,
        )?;
    }
    index_sources(&store, root, sources)?;
    Ok(store)
}

/// `index_sources_in`, as one database transaction.
fn index_sources(store: &Store, root: &Path, sources: &[(String, String)]) -> Result<()> {
    store.transaction(|| index_sources_in(store, root, sources))
}

/// Indexes already-read sources, language by language: pass 1 (symbols), then pass 2 (links).
fn index_sources_in(store: &Store, root: &Path, sources: &[(String, String)]) -> Result<()> {
    let content: HashMap<&str, &str> = sources
        .iter()
        .map(|(path, src)| (path.as_str(), src.as_str()))
        .collect();
    let paths: Vec<String> = sources.iter().map(|(p, _)| p.clone()).collect();
    for (lang, files) in group_by_language(&paths) {
        let (Some(extractor), Some(mut resolver)) =
            (lang::extractor_for(lang), lang::resolver_for(lang))
        else {
            continue; // no extractor/resolver registered for this language
        };

        let mut project = project_context(store, root, lang, &files, &content)?;
        project.imports_reexport = resolver.imports_reexport();
        resolver.load_project(root, &project)?;
        let lc = LangContext {
            lang,
            resolver: resolver.as_ref(),
            project: &project,
        };

        // Parse every file on all cores, then write the results in order.
        let inputs: Vec<(&str, &str)> = files
            .iter()
            .map(|f| (f.as_str(), content[f.as_str()]))
            .collect();
        let mut work = Vec::with_capacity(files.len());
        for analysis in analyze_all(lang, extractor.as_ref(), &inputs) {
            work.push(persist(store, &lc, analysis)?);
        }
        for fw in &work {
            resolve_file_refs(store, &lc, fw)?;
        }
    }
    Ok(())
}

/// The changed files grouped by language; files of unknown languages are dropped.
fn group_by_language(changed: &[String]) -> HashMap<Lang, Vec<String>> {
    let mut by_lang: HashMap<Lang, Vec<String>> = HashMap::new();
    for path in changed {
        let lang = path
            .rsplit_once('.')
            .and_then(|(_, ext)| Lang::from_extension(ext));
        if let Some(lang) = lang {
            by_lang.entry(lang).or_default().push(path.clone());
        }
    }
    by_lang
}

/// Every indexed file of this language, not just the changed ones — an
/// unchanged file is still a valid import target. Each is listed under the
/// module it declares (a C# namespace), as recorded when it was indexed,
/// or read from the content for the files being indexed now; so an import
/// resolves the same whichever directory Idari runs from.
fn project_context(
    store: &Store,
    root: &Path,
    lang: Lang,
    batch: &[String],
    content: &HashMap<&str, &str>,
) -> Result<ProjectContext> {
    let mut ctx = ProjectContext {
        root: root.to_path_buf(),
        ..Default::default()
    };
    for (path, module) in store.file_modules(lang.as_str())? {
        let module = module.unwrap_or_else(|| lang::module_path_for(lang, &path));
        ctx.modules.insert(module, path);
    }
    for path in batch {
        let module = lang::module_path_of(lang, path, content[path.as_str()]);
        ctx.modules.insert(module, path.clone());
    }
    Ok(ctx)
}
