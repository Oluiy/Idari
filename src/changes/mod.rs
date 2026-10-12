//! `idari changes --since <git-ref>`: a structural diff between a past
//! commit and the current working tree — the drift detector.
//!
//! Layout:
//! - `sources.rs`        — read files at a commit (git blobs) and on disk
//! - `facts.rs`          — turn one side's files into comparable facts
//! - `snapshot_graph.rs` — each side's call graph (effects, callers)
//! - `conformance.rs`    — does new code follow the patterns already in use?
//! - `mod.rs`            — diff the two sides into a `ChangeReport`
//!
//! Independent of the persisted `.idari` index: symbol identity, raw
//! imports and file layout come from bare `Definition`/`RawImport`s. Side
//! effects, callers and pattern checks need a call graph, so each snapshot
//! is also indexed into a throwaway in-memory store (never written to
//! disk). Safe to run without ever having run `idari index`.
//!
//! Symbol identity here is *not* the persisted `SymbolId`, which bakes in
//! the module path — exactly what changes when a symbol moves. Instead a
//! file-independent `move_key` is used, and two definitions sharing one
//! across snapshots in different files count as "moved" — but only when the
//! key is unique on both sides. Two unrelated same-named symbols would
//! collide; rather than guess the pairing, an ambiguous key falls through
//! as an independent add/remove.

mod conformance;
mod facts;
mod snapshot_graph;
mod sources;
mod wiring;

#[cfg(test)]
mod changes_tests;
#[cfg(test)]
mod conformance_tests;

pub use conformance::{Finding, Severity};
pub use wiring::WiringChange;

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::query::effects::EffectSource;
use crate::testcode::is_test_code;

pub use facts::SymbolFact;

/// Everything `idari changes` reports, in review order.
#[derive(Serialize)]
pub struct ChangeReport {
    pub since: String,
    /// New HTTP endpoints (added symbols carrying a route attribute): new
    /// surface exposed to the outside, the first thing to review.
    pub new_endpoints: Vec<SymbolFact>,
    /// Startup wiring changed in an edited file: DI registrations,
    /// middleware (and its order), route mapping (`wiring.rs`).
    pub wiring: Vec<WiringChange>,
    /// Non-source files git sees as changed: config, Dockerfiles.
    pub other_changed_files: Vec<String>,
    /// Same function, different parameter list or signature. The riskiest
    /// change there is: a caller still passing the old arguments may bind
    /// them to the wrong parameters without any compile error.
    pub signature_changes: Vec<SignatureChange>,
    /// New code checked against the patterns the old code followed (see
    /// `conformance.rs`): warnings first, then notes.
    pub conformance: Vec<Finding>,
    pub added: Vec<SymbolFact>,
    pub removed: Vec<SymbolFact>,
    /// (new fact, file it moved *from*)
    pub moved: Vec<(SymbolFact, String)>,
    /// Code that existed before and now has a side effect it didn't have:
    /// "this used to be pure and now touches the network". Effects are
    /// traced through helpers on *both* sides, so a function that always
    /// wrote files through a helper isn't listed.
    pub gained_effects: Vec<(SymbolFact, Vec<EffectSource>)>,
    /// Brand-new code that has side effects.
    pub new_code_effects: Vec<(SymbolFact, Vec<EffectSource>)>,
    pub new_external_deps: Vec<String>,
    pub removed_external_deps: Vec<String>,
    pub new_top_level_dirs: Vec<String>,
    pub removed_top_level_dirs: Vec<String>,
    /// Files that appeared/disappeared but contributed *zero* symbols above
    /// (pure re-exports, config, nothing Idari recognizes as a definition)
    /// — otherwise a whole new file would go unmentioned.
    pub new_files: Vec<String>,
    pub removed_files: Vec<String>,
    /// New/removed test files whose symbols are hidden by default (not
    /// missing): listed separately so they aren't mislabelled as having
    /// no symbols. `--include-tests` shows their contents.
    pub new_test_files: Vec<String>,
    pub removed_test_files: Vec<String>,
    /// Every file that didn't exist at `since`, including ones that also
    /// contributed symbols to `added` — used by the text renderer to
    /// label a group of `added` entries as belonging to a new file.
    /// `new_files` above deliberately excludes those to avoid repeating
    /// the same fact twice; this doesn't.
    pub entirely_new_files: Vec<String>,
    /// Source files present on both sides whose content differs. When no
    /// structural change is found, this is what tells the user the command
    /// did see their edits: they just didn't change any structure.
    pub edited_files: Vec<String>,
}

/// A function whose parameters changed, with the callers that need re-checking.
#[derive(Serialize)]
pub struct SignatureChange {
    pub symbol: SymbolFact,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Call sites still pointing at it (`file:line`), from the working
    /// tree's graph: the places to re-check.
    pub callers: Vec<String>,
}

/// Compares the code at git ref `since` with the working tree, structurally.
pub fn diff(root: &Path, since: &str, include_tests: bool) -> Result<ChangeReport> {
    let root = root
        .canonicalize()
        .with_context(|| format!("resolving {}", root.display()))?;
    let old_files = sources::at_commit(&root, since)?;
    let new_files_src = sources::working_tree(&root)?;
    let old = facts::snapshot(&old_files);
    let new = facts::snapshot(&new_files_src);
    let old_content: std::collections::HashMap<&str, &str> = old_files
        .iter()
        .map(|f| (f.path.as_str(), f.content.as_str()))
        .collect();
    // Compared ignoring line endings: with `* text=auto`, git stores LF
    // while a Windows checkout has CRLF, and that isn't an edit (it once
    // reported 843 edited files when git saw 10).
    let mut edited_files: Vec<String> = new_files_src
        .iter()
        .filter(|f| {
            old_content
                .get(f.path.as_str())
                .is_some_and(|old| !same_ignoring_line_endings(old, &f.content))
        })
        .map(|f| f.path.clone())
        .collect();
    edited_files.sort();
    let new_content: std::collections::HashMap<&str, &str> = new_files_src
        .iter()
        .map(|f| (f.path.as_str(), f.content.as_str()))
        .collect();
    let wiring: Vec<WiringChange> = edited_files
        .iter()
        .filter_map(|f| wiring::compare(f, old_content[f.as_str()], new_content[f.as_str()]))
        .collect();
    // Best effort: a failure here (odd repo state) only drops this list.
    let other_changed_files = sources::other_changed_files(&root, since).unwrap_or_default();
    // Independent, so built side by side.
    let (old_graph, new_graph) = std::thread::scope(|s| {
        let old = s.spawn(|| snapshot_graph::SnapshotGraph::build(&root, &old_files));
        let new = snapshot_graph::SnapshotGraph::build(&root, &new_files_src);
        (old.join().expect("old snapshot graph"), new)
    });
    let keep = |f: &SymbolFact| include_tests || !is_test_code(&f.file, &f.qualified);

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut moved = Vec::new();
    let mut signature_changes = Vec::new();
    // (old, new) versions of every symbol present on both sides.
    let mut matched: Vec<(SymbolFact, SymbolFact)> = Vec::new();

    let all_keys: HashSet<&String> = old.symbols.keys().chain(new.symbols.keys()).collect();
    for key in all_keys {
        match (old.symbols.get(key), new.symbols.get(key)) {
            (None, Some(nv)) => added.extend(nv.iter().filter(|f| keep(f)).cloned()),
            (Some(ov), None) => removed.extend(ov.iter().filter(|f| keep(f)).cloned()),
            (Some(ov), Some(nv)) if ov.len() == 1 && nv.len() == 1 => {
                let (o, n) = (&ov[0], &nv[0]);
                if !keep(n) {
                    continue;
                }
                if o.file != n.file {
                    moved.push((n.clone(), o.file.clone()));
                }
                if normalized(&o.signature) != normalized(&n.signature) {
                    signature_changes.push(signature_change(o, n));
                }
                matched.push((o.clone(), n.clone()));
            }
            // Ambiguous on one or both sides: too uncertain to claim a
            // specific pairing moved or changed — never guess.
            _ => {}
        }
    }
    for (o, n) in pair_signature_changes(&mut removed, &mut added) {
        signature_changes.push(signature_change(&o, &n));
        matched.push((o, n));
    }
    // Call sites still using each changed function, from the new graph.
    for change in &mut signature_changes {
        change.callers = new_graph.callers_of(&change.symbol);
    }

    // Effects, traced through helpers, each side against its own graph.
    let gained_effects: Vec<(SymbolFact, Vec<EffectSource>)> = matched
        .into_iter()
        .filter_map(|(o, n)| {
            let before: HashSet<&str> = old_graph.effects(&o).iter().map(|e| e.effect).collect();
            let gained: Vec<EffectSource> = new_graph
                .effects(&n)
                .into_iter()
                .filter(|e| !before.contains(e.effect))
                .collect();
            (!gained.is_empty()).then_some((n, gained))
        })
        .collect();
    let new_code_effects: Vec<(SymbolFact, Vec<EffectSource>)> = added
        .iter()
        .filter_map(|f| {
            let fx = new_graph.effects(f);
            (!fx.is_empty()).then(|| (f.clone(), fx))
        })
        .collect();

    // Does the new code follow the patterns the old code established?
    let conformance = match (old_graph.store(), new_graph.store()) {
        (Some(old), Some(new)) => conformance::check(old, new, &added).unwrap_or_default(),
        _ => Vec::new(),
    };

    // A file already represented by an added/moved symbol doesn't need a
    // separate "new file" mention — that would repeat the same fact.
    let covered_new: HashSet<&str> = added
        .iter()
        .map(|f| f.file.as_str())
        .chain(moved.iter().map(|(f, _)| f.file.as_str()))
        .collect();
    let covered_removed: HashSet<&str> = removed
        .iter()
        .map(|f| f.file.as_str())
        .chain(moved.iter().map(|(_, old_file)| old_file.as_str()))
        .collect();
    // The full set, whether or not a file contributed a symbol above —
    // `new_files`/`removed_files` (below) only cover the "no symbols
    // detected" case so they don't repeat what `added` already says, but
    // the text renderer needs the *complete* set to label a group of
    // `added` entries as belonging to a brand-new file.
    let mut entirely_new_files: Vec<String> = only_in(&new.files, &old.files);
    entirely_new_files.sort();
    // A test file's symbols were filtered out above, so it would otherwise
    // land in "no symbols detected", which is false: they're hidden.
    let hidden_test = |f: &String| !include_tests && is_test_code(f, "");
    let (new_test_files, new_files): (Vec<String>, Vec<String>) = entirely_new_files
        .iter()
        .filter(|f| !covered_new.contains(f.as_str()))
        .cloned()
        .partition(hidden_test);
    let (removed_test_files, removed_files): (Vec<String>, Vec<String>) =
        only_in(&old.files, &new.files)
            .into_iter()
            .filter(|f| !covered_removed.contains(f.as_str()))
            .partition(hidden_test);

    let new_endpoints = added
        .iter()
        .filter(|f| f.attrs.iter().any(|a| a.is_route()))
        .cloned()
        .collect();

    Ok(ChangeReport {
        since: since.to_string(),
        new_endpoints,
        wiring,
        other_changed_files,
        signature_changes,
        conformance,
        added,
        removed,
        moved,
        gained_effects,
        new_code_effects,
        new_test_files,
        removed_test_files,
        new_external_deps: only_in(&new.externals, &old.externals),
        removed_external_deps: only_in(&old.externals, &new.externals),
        new_top_level_dirs: only_in(&new.top_level_dirs, &old.top_level_dirs),
        removed_top_level_dirs: only_in(&old.top_level_dirs, &new.top_level_dirs),
        new_files,
        removed_files,
        entirely_new_files,
        edited_files,
    })
}

/// Formatting-insensitive, so wrapping a parameter list over several lines
/// (or adding a trailing comma) isn't reported as a signature change.
fn normalized(sig: &Option<String>) -> Option<String> {
    sig.as_ref().map(|s| {
        let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        compact.replace(",)", ")")
    })
}

/// One-line display form: multi-line parameter lists collapsed.
fn one_line(sig: &Option<String>) -> Option<String> {
    sig.as_ref().map(|s| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace("( ", "(")
            .replace(", )", ")")
            .replace(" )", ")")
    })
}

/// The before and after signature of a symbol whose parameters changed.
fn signature_change(old: &SymbolFact, new: &SymbolFact) -> SignatureChange {
    SignatureChange {
        symbol: new.clone(),
        before: one_line(&old.signature),
        after: one_line(&new.signature),
        callers: Vec::new(),
    }
}

/// A parameter added or removed changes a symbol's identity key, so it
/// surfaces as one "removed" plus one "added" with the same name. Where
/// that loose identity (language, container, name, kind) is unique on both
/// sides, the pair is one signature change instead, and its effects are
/// compared against the old version, not an empty baseline. Ambiguous
/// names (overloads) are left alone rather than guessed at.
fn pair_signature_changes(
    removed: &mut Vec<SymbolFact>,
    added: &mut Vec<SymbolFact>,
) -> Vec<(SymbolFact, SymbolFact)> {
    let count =
        |facts: &[SymbolFact], key: &str| facts.iter().filter(|f| f.loose_key == key).count();
    let pairs: Vec<(usize, usize)> = removed
        .iter()
        .enumerate()
        .filter(|(_, o)| count(removed, &o.loose_key) == 1 && count(added, &o.loose_key) == 1)
        .filter_map(|(i, o)| {
            added
                .iter()
                .position(|n| n.loose_key == o.loose_key)
                .map(|j| (i, j))
        })
        .collect();

    let mut drop_removed = HashSet::new();
    let mut drop_added = HashSet::new();
    let mut out = Vec::with_capacity(pairs.len());
    for (i, j) in pairs {
        out.push((removed[i].clone(), added[j].clone()));
        drop_removed.insert(i);
        drop_added.insert(j);
    }
    let without = |facts: &mut Vec<SymbolFact>, drop: &HashSet<usize>| {
        *facts = std::mem::take(facts)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !drop.contains(i))
            .map(|(_, f)| f)
            .collect();
    };
    without(removed, &drop_removed);
    without(added, &drop_added);
    out
}

/// Equal text, treating CRLF and LF line endings as the same.
fn same_ignoring_line_endings(a: &str, b: &str) -> bool {
    a == b || a.lines().eq(b.lines())
}

/// Items in `a` that aren't in `b`.
fn only_in(a: &HashSet<String>, b: &HashSet<String>) -> Vec<String> {
    a.difference(b).cloned().collect()
}
