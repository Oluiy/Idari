//! Orchestrates extraction + resolution + persistence for changed files
//! (ARCHITECTURE.md §6 pipeline). Generic over language via `lang::`'s
//! registry — the two-pass structure and the re-export chase below never
//! branch on `Lang` directly.
//!
//! Two passes, not one, and the reason is a correctness edge case: if
//! changed files A and B import each other, resolving A's references while
//! B hasn't been persisted yet would wrongly mark them external. So:
//! **pass 1** extracts and persists every changed file's own symbols and
//! import bindings; **pass 2** resolves references, by which point every
//! changed file's symbols are already queryable through the store exactly
//! like any pre-existing, unchanged file's.
//!
//! Known Phase 2 limitation, documented rather than silently accepted:
//! edges are only recomputed for files that were themselves re-parsed this
//! run. If file A starts exporting a new symbol, an unchanged file B that
//! already imports from A does not get a new edge until B itself changes
//! or a full reindex is requested. Acceptable for v1; revisit if it proves
//! confusing in practice.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;

use crate::graph::{
    symbol_id, Confidence, Edge, GraphStore, ImportBinding, Symbol, SymbolId, SymbolKind,
};
use crate::lang::{self, Lang, ProjectContext, RawImport, RawRef, Resolved};
use crate::store::Store;

struct FileWork {
    file: String,
    chain_to_id: HashMap<String, SymbolId>,
    by_name: HashMap<String, Vec<SymbolId>>,
    refs: Vec<RawRef>,
}

/// Re-extracts and re-resolves every file in `changed` (repo-relative
/// paths). Safe to call with files from more than one language; each is
/// dispatched to its own `SyntaxExtractor`/`ImportResolver` via `lang::`.
pub fn index_changed_files(store: &Store, root: &Path, changed: &[String]) -> Result<()> {
    let mut by_lang: HashMap<Lang, Vec<String>> = HashMap::new();
    for path in changed {
        if let Some(ext) = path.rsplit_once('.').map(|(_, e)| e) {
            if let Some(l) = Lang::from_extension(ext) {
                by_lang.entry(l).or_default().push(path.clone());
            }
        }
    }

    for (l, files) in by_lang {
        let (Some(extractor), Some(mut resolver)) = (lang::extractor_for(l), lang::resolver_for(l))
        else {
            continue; // no extractor/resolver registered for this language yet
        };

        // Whole-project context: every indexed file of this language, not
        // just the changed ones — an unchanged file is still a valid
        // import target.
        let mut ctx = ProjectContext {
            root: root.to_path_buf(),
            ..Default::default()
        };
        for path in store.files_by_lang(l.as_str())? {
            let mp = lang::module_path_for(l, &path);
            ctx.modules.insert(mp, path);
        }
        resolver.load_project(root, &ctx)?;

        // -- pass 1: extract + persist symbols + import bindings --------
        let mut work = Vec::with_capacity(files.len());
        for file in &files {
            let src = match std::fs::read_to_string(root.join(file)) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("skipping {file}: {e}"); // e.g. non-UTF-8 despite extension match
                    continue;
                }
            };
            let Some(tree) = extractor.parse(&src, file) else {
                eprintln!("skipping {file}: failed to parse");
                continue;
            };

            let defs = extractor.definitions(&tree, &src, file);
            let imports = extractor.imports(&tree, &src, file);
            let refs = extractor.references(&tree, &src, file);
            let module_path = lang::module_path_for(l, file);

            let module_def_idx = defs.iter().position(|d| d.kind == SymbolKind::Module);
            let module_symbol_id = module_def_idx.map(|i| {
                symbol_id(
                    l.as_str(),
                    &module_path,
                    "",
                    &defs[i].name,
                    defs[i].kind,
                    None,
                    None,
                )
            });

            // Pass over defs computing ids first, writing nothing yet: a
            // top-level def's `container` FK points at the Module symbol,
            // but python.rs always appends the Module def *last* — insert
            // order must not follow extraction order, or that FK fails
            // against a row that doesn't exist yet.
            let mut chain_to_id = HashMap::new();
            let mut by_name: HashMap<String, Vec<SymbolId>> = HashMap::new();
            let mut prepared: Vec<Symbol> = Vec::with_capacity(defs.len());

            for def in &defs {
                let id = symbol_id(
                    l.as_str(),
                    &module_path,
                    &def.container,
                    &def.name,
                    def.kind,
                    def.arity,
                    def.param_hash.as_deref(),
                );
                let chain_key = if def.kind == SymbolKind::Module {
                    String::new()
                } else if def.container.is_empty() {
                    def.name.clone()
                } else {
                    format!("{}.{}", def.container, def.name)
                };
                chain_to_id.insert(chain_key, id.clone());
                by_name
                    .entry(def.name.clone())
                    .or_default()
                    .push(id.clone());

                let container_id = if def.kind == SymbolKind::Module {
                    None
                } else if def.container.is_empty() {
                    module_symbol_id.clone()
                } else {
                    chain_to_id.get(&def.container).cloned()
                };
                let qualified = if def.kind == SymbolKind::Module {
                    module_path.clone()
                } else if def.container.is_empty() {
                    format!("{module_path}.{}", def.name)
                } else {
                    format!("{module_path}.{}.{}", def.container, def.name)
                };

                prepared.push(Symbol {
                    id,
                    name: def.name.clone(),
                    qualified,
                    module_path: module_path.clone(),
                    kind: def.kind,
                    arity: def.arity,
                    param_hash: def.param_hash.clone(),
                    container: container_id,
                    spans: vec![def.span.clone()],
                    visibility: def.visibility,
                    signature: def.signature.clone(),
                    doc: def.doc.clone(),
                    attrs: def.attrs.clone(),
                    effects: def.effects.clone(),
                });
            }

            // Insert parents before children: the Module row first (nothing
            // else can depend on it not existing), then the rest in the
            // order extraction produced them, which is already
            // parent-before-child for nested class/function bodies.
            if let Some(i) = module_def_idx {
                store.upsert_symbol(&prepared[i])?;
            }
            for (i, sym) in prepared.iter().enumerate() {
                if Some(i) != module_def_idx {
                    store.upsert_symbol(sym)?;
                }
            }

            store.clear_imports_of_file(file)?;
            persist_import_bindings(store, resolver.as_ref(), &ctx, file, &module_path, &imports)?;

            work.push(FileWork {
                file: file.clone(),
                chain_to_id,
                by_name,
                refs,
            });
        }

        // -- pass 2: resolve references into edges -----------------------
        for fw in &work {
            resolve_file_refs(store, &ctx, fw)?;
        }
    }

    Ok(())
}

fn persist_import_bindings(
    store: &Store,
    resolver: &dyn lang::ImportResolver,
    ctx: &ProjectContext,
    file: &str,
    module_path: &str,
    imports: &[RawImport],
) -> Result<()> {
    for raw in imports {
        let (resolved, confidence) = resolver.resolve_module(raw, module_path, ctx);
        let target = match &resolved {
            Resolved::Module(m) => m.clone(),
            Resolved::External(pkg) => pkg.clone(),
            Resolved::Unresolved => continue, // e.g. malformed relative import past the repo root
        };
        for name in &raw.names {
            if name.wildcard {
                store.upsert_import_binding(&ImportBinding {
                    file: file.to_string(),
                    local_name: None,
                    module: target.clone(),
                    member: None,
                    wildcard: true,
                    confidence,
                })?;
                continue;
            }
            let bound = name.alias.clone().unwrap_or_else(|| name.name.clone());
            let member = if raw.from_import {
                Some(name.name.clone())
            } else {
                None
            };
            store.upsert_import_binding(&ImportBinding {
                file: file.to_string(),
                local_name: Some(bound),
                module: target.clone(),
                member,
                wildcard: false,
                confidence,
            })?;
        }
    }
    Ok(())
}

fn resolve_file_refs(store: &Store, ctx: &ProjectContext, fw: &FileWork) -> Result<()> {
    for r in &fw.refs {
        if !r.resolvable || r.chain.is_empty() {
            continue; // dynamic dispatch: nothing to point to, not a guess among candidates
        }
        let Some(src_id) = fw.chain_to_id.get(&r.container) else {
            continue;
        };
        let head = &r.chain[0];
        let last = r.chain.last().unwrap();
        let multi = r.chain.len() > 1;

        let (mut candidates, mut confidence) = tier_file_scope(fw, last, multi);

        if candidates.is_empty() {
            (candidates, confidence) = tier_imported(store, ctx, &fw.file, head, last, multi)?;
        }
        if candidates.is_empty() {
            (candidates, confidence) = tier_wildcard(store, ctx, &fw.file, last)?;
        }
        if candidates.is_empty() {
            (candidates, confidence) = tier_project_wide(store, last, multi)?;
        }
        if candidates.is_empty() {
            continue; // unresolvable to anything indexed: likely a builtin or third-party symbol
        }

        for dst in candidates {
            store.upsert_edge(&Edge {
                src: src_id.clone(),
                dst,
                kind: r.kind,
                confidence,
                via: Some(r.span.clone()),
            })?;
        }
    }
    Ok(())
}

fn cap_multi(conf: Confidence, multi: bool) -> Confidence {
    if multi && conf == Confidence::Exact {
        Confidence::Likely
    } else {
        conf
    }
}

/// Tier 1 (ARCHITECTURE.md §6, "file scope"): a flat bare-name lookup
/// across this file's own definitions. Not true lexical scoping (a local
/// variable shadowing an outer function isn't distinguished) — a
/// documented Phase 2 simplification (docs/language-notes/python.md).
fn tier_file_scope(fw: &FileWork, last: &str, multi: bool) -> (Vec<SymbolId>, Confidence) {
    match fw.by_name.get(last) {
        Some(ids) if ids.len() == 1 => (ids.clone(), cap_multi(Confidence::Exact, multi)),
        Some(ids) if !ids.is_empty() => (ids.clone(), Confidence::Guess),
        _ => (vec![], Confidence::Guess),
    }
}

/// Tier 2: the name this file actually imported. `head` is looked up as a
/// local binding; for `from x import y`, chases re-exports via
/// `resolve_name_in_module`.
fn tier_imported(
    store: &Store,
    ctx: &ProjectContext,
    file: &str,
    head: &str,
    last: &str,
    multi: bool,
) -> Result<(Vec<SymbolId>, Confidence)> {
    let Some(binding) = store.find_import_binding(file, head)? else {
        return Ok((vec![], Confidence::Guess));
    };
    let (module, name) = match &binding.member {
        Some(member) => (binding.module.clone(), member.clone()), // `from x import y [as head]`
        None => (binding.module.clone(), last.to_string()), // `import x [as head]` -> head.<last>
    };
    let found = resolve_name_in_module(store, ctx, &module, &name, 3)?;
    Ok(match found.len() {
        0 => (vec![], Confidence::Guess),
        1 => (
            vec![found[0].id.clone()],
            cap_multi(binding.confidence, multi),
        ),
        _ => (found.into_iter().map(|s| s.id).collect(), Confidence::Guess),
    })
}

/// Tier 3: `from x import *` — check each wildcard source's public surface.
fn tier_wildcard(
    store: &Store,
    ctx: &ProjectContext,
    file: &str,
    last: &str,
) -> Result<(Vec<SymbolId>, Confidence)> {
    let mut candidates = Vec::new();
    for w in store.wildcard_imports_of(file)? {
        candidates.extend(
            resolve_name_in_module(store, ctx, &w.module, last, 3)?
                .into_iter()
                .map(|s| s.id),
        );
    }
    // Multiple wildcard sources can't be told apart without knowing each
    // module's exact export set beyond name matching, so never Exact here
    // — even a single hit stays Guess, unlike the other tiers.
    Ok((candidates, Confidence::Guess))
}

/// Tier 4 (last resort): a project-wide bare-name search with no import to
/// justify it. Unique hit is `Likely`, not `Exact` — there's no textual
/// evidence connecting the two, just a name match.
fn tier_project_wide(
    store: &Store,
    last: &str,
    _multi: bool,
) -> Result<(Vec<SymbolId>, Confidence)> {
    let found = store.find_by_name(last)?;
    Ok(match found.len() {
        0 => (vec![], Confidence::Guess),
        1 => (vec![found[0].id.clone()], Confidence::Likely),
        _ => (found.into_iter().map(|s| s.id).collect(), Confidence::Guess),
    })
}

/// Resolves `name` within `module`, chasing re-export chains (the
/// `__init__.py` pattern from docs/language-notes/python.md) up to `depth`
/// hops — a cap, not a cycle detector, but sufficient: a legitimate
/// re-export chain is rarely more than one or two hops deep, and a cyclic
/// one (A re-exports from B re-exports from A) degrades to "not found"
/// instead of hanging.
fn resolve_name_in_module(
    store: &Store,
    ctx: &ProjectContext,
    module: &str,
    name: &str,
    depth: u8,
) -> Result<Vec<Symbol>> {
    if depth == 0 {
        return Ok(vec![]);
    }
    let direct: Vec<Symbol> = store
        .symbols_in_module(module)?
        .into_iter()
        .filter(|s| s.name == name)
        .collect();
    if !direct.is_empty() {
        return Ok(direct);
    }
    let Some(file) = ctx.modules.get(module) else {
        return Ok(vec![]);
    };

    if let Some(binding) = store.find_import_binding(file, name)? {
        let member = binding.member.unwrap_or_else(|| name.to_string());
        let found = resolve_name_in_module(store, ctx, &binding.module, &member, depth - 1)?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    for w in store.wildcard_imports_of(file)? {
        let found = resolve_name_in_module(store, ctx, &w.module, name, depth - 1)?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(vec![])
}
