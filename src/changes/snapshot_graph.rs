//! The full call graph of one side of the diff (the old commit, or the
//! working tree), built with the normal indexing pipeline into a throwaway
//! in-memory store. Nothing is written to disk and `idari index` is never
//! needed.
//!
//! `changes` asks each side three things:
//! - `effects`: a symbol's side effects, traced through helpers (see
//!   `query::effects`), so "gained an effect" is judged against the old
//!   commit's own graph;
//! - `callers_of`: call sites still using a symbol (signature changes);
//! - `store`: the whole graph, for pattern conformance (`conformance.rs`).
//!
//! If a snapshot can't be indexed, every answer falls back to what the bare
//! definitions show (direct effects, no callers, no conformance) rather
//! than failing the command.

use std::collections::HashMap;
use std::path::Path;

use crate::graph::{EdgeKind, GraphStore, Symbol};
use crate::index;
use crate::query::effects::{traced_effects, EffectSource};
use crate::store::Store;

use super::facts::SymbolFact;
use super::sources::SourceFile;

/// A throwaway in-memory index of one version of the code, for comparing callers and patterns.
pub(super) struct SnapshotGraph {
    store: Option<Store>,
    /// Qualified name -> symbol, matching `SymbolFact::qualified`.
    symbols: HashMap<String, Symbol>,
}

impl SnapshotGraph {
    /// Indexes the given files into a fresh in-memory store.
    pub(super) fn build(root: &Path, files: &[SourceFile]) -> Self {
        let sources: Vec<(String, String)> = files
            .iter()
            .map(|f| (f.path.clone(), f.content.clone()))
            .collect();
        let indexed = index::index_in_memory(root, &sources)
            .and_then(|store| Ok((store.all_symbols()?, store)));
        match indexed {
            Ok((symbols, store)) => SnapshotGraph {
                store: Some(store),
                // A root-level file's module path is empty, which the index
                // renders as a leading dot and `SymbolFact` doesn't.
                symbols: symbols
                    .into_iter()
                    .map(|s| (s.qualified.trim_start_matches('.').to_string(), s))
                    .collect(),
            },
            Err(_) => SnapshotGraph {
                store: None,
                symbols: HashMap::new(),
            },
        }
    }

    /// The in-memory index, if building it worked.
    pub(super) fn store(&self) -> Option<&Store> {
        self.store.as_ref()
    }

    /// Direct and traced effects of `fact` on this side of the diff.
    pub(super) fn effects(&self, fact: &SymbolFact) -> Vec<EffectSource> {
        let traced = self
            .store
            .as_ref()
            .zip(self.symbols.get(&fact.qualified))
            .and_then(|(store, sym)| traced_effects(store, sym).ok());
        traced.unwrap_or_else(|| {
            fact.effects
                .labels()
                .into_iter()
                .map(|effect| EffectSource { effect, via: None })
                .collect()
        })
    }

    /// Call sites (`file:line`) calling or referencing `fact`, sorted.
    pub(super) fn callers_of(&self, fact: &SymbolFact) -> Vec<String> {
        let (Some(store), Some(sym)) = (&self.store, self.symbols.get(&fact.qualified)) else {
            return Vec::new();
        };
        let mut sites: Vec<String> = store
            .callers(&sym.id)
            .unwrap_or_default()
            .iter()
            .filter(|(e, _)| matches!(e.kind, EdgeKind::Calls | EdgeKind::References))
            .filter_map(|(e, _)| e.via.as_ref())
            .map(|via| format!("{}:{}", via.file, via.start_line))
            .collect();
        sites.sort();
        sites.dedup();
        sites
    }
}
