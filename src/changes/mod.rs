//! `idari changes --since <git-ref>`: a structural diff between a past
//! commit and the current working tree — the drift detector.
//!
//! Layout:
//! - `sources.rs`        — read files at a commit (git blobs) and on disk
//! - `facts.rs`          — turn one side's files into comparable facts
//! - `snapshot_graph.rs` — each side's call graph (effects, callers)
//! - `symbols.rs`        — symbols added, removed, moved, or re-parametered
//! - `files.rs`          — files edited, added or removed
//! - `wiring.rs`         — startup wiring (DI, middleware, routes) changed
//! - `conformance.rs`    — does new code follow the patterns already in use?
//! - `mod.rs`            — runs those steps in order into a `ChangeReport`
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
mod files;
mod snapshot_graph;
mod sources;
mod symbols;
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

use files::only_in;
use snapshot_graph::SnapshotGraph;
use symbols::SymbolDiff;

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
    pub gained_effects: Effects,
    /// Brand-new code that has side effects.
    pub new_code_effects: Effects,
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

    // 1. Read both sides and turn each into comparable facts.
    let old_files = sources::at_commit(&root, since)?;
    let new_files = sources::working_tree(&root)?;
    let old = facts::snapshot(&old_files);
    let new = facts::snapshot(&new_files);

    // 2. Edited files, and the startup wiring changed in them.
    let edited_files = files::edited(&old_files, &new_files);
    let (old_content, new_content) = (files::contents(&old_files), files::contents(&new_files));
    let wiring: Vec<WiringChange> = edited_files
        .iter()
        .filter_map(|f| wiring::compare(f, old_content[f.as_str()], new_content[f.as_str()]))
        .collect();
    // Best effort: a failure here (odd repo state) only drops this list.
    let other_changed_files = sources::other_changed_files(&root, since).unwrap_or_default();

    // 3. Each side's call graph. Independent, so built side by side.
    let (old_graph, new_graph) = std::thread::scope(|s| {
        let old = s.spawn(|| SnapshotGraph::build(&root, &old_files));
        let new = SnapshotGraph::build(&root, &new_files);
        (old.join().expect("old snapshot graph"), new)
    });

    // 4. Symbols added, removed, moved, or with new parameters.
    let keep = |f: &SymbolFact| include_tests || !is_test_code(&f.file, &f.qualified);
    let mut symbols = symbols::compare(&old, &new, keep);
    for change in &mut symbols.signature_changes {
        change.callers = new_graph.callers_of(&change.symbol);
    }

    // 5. Side effects gained, and whether new code follows the old patterns.
    let (gained_effects, new_code_effects) = effect_changes(&symbols, &old_graph, &new_graph);
    let conformance = match (old_graph.store(), new_graph.store()) {
        (Some(o), Some(n)) => conformance::check(o, n, &symbols.added).unwrap_or_default(),
        _ => Vec::new(),
    };

    // 6. Files that appeared or disappeared.
    let file_lists = files::appeared_or_gone(&old, &new, &symbols, include_tests);

    let new_endpoints = symbols
        .added
        .iter()
        .filter(|f| f.attrs.iter().any(|a| a.is_route()))
        .cloned()
        .collect();
    Ok(ChangeReport {
        since: since.to_string(),
        new_endpoints,
        wiring,
        other_changed_files,
        signature_changes: symbols.signature_changes,
        conformance,
        added: symbols.added,
        removed: symbols.removed,
        moved: symbols.moved,
        gained_effects,
        new_code_effects,
        new_test_files: file_lists.new_tests,
        removed_test_files: file_lists.removed_tests,
        new_external_deps: only_in(&new.externals, &old.externals),
        removed_external_deps: only_in(&old.externals, &new.externals),
        new_top_level_dirs: only_in(&new.top_level_dirs, &old.top_level_dirs),
        removed_top_level_dirs: only_in(&old.top_level_dirs, &new.top_level_dirs),
        new_files: file_lists.new,
        removed_files: file_lists.removed,
        entirely_new_files: file_lists.entirely_new,
        edited_files,
    })
}

/// Symbols, each with the side effects it has (and where each comes from).
type Effects = Vec<(SymbolFact, Vec<EffectSource>)>;

/// Effects, traced through helpers, each side against its own graph:
/// (existing code that gained an effect, brand-new code that has one).
fn effect_changes(
    symbols: &SymbolDiff,
    old_graph: &SnapshotGraph,
    new_graph: &SnapshotGraph,
) -> (Effects, Effects) {
    let gained = symbols
        .matched
        .iter()
        .filter_map(|(o, n)| {
            let before: HashSet<&str> = old_graph.effects(o).iter().map(|e| e.effect).collect();
            let gained: Vec<EffectSource> = new_graph
                .effects(n)
                .into_iter()
                .filter(|e| !before.contains(e.effect))
                .collect();
            (!gained.is_empty()).then(|| (n.clone(), gained))
        })
        .collect();
    let new_code = symbols
        .added
        .iter()
        .filter_map(|f| {
            let fx = new_graph.effects(f);
            (!fx.is_empty()).then(|| (f.clone(), fx))
        })
        .collect();
    (gained, new_code)
}
