//! Pass 2: turn each file's references into edges. Tries a pinned answer
//! first, then the resolution tiers in `tiers.rs` from strongest evidence
//! to weakest, stopping at the first that finds anything.

use std::collections::HashSet;

use anyhow::Result;

use crate::graph::{Confidence, Edge, EdgeKind, GraphStore, Symbol, SymbolKind};
use crate::lang::{conventions, RawRef};
use crate::store::{MentionKind, Store};

use super::extract::{FileWork, LangContext};
use super::tiers::{
    tier_file_scope, tier_imported, tier_project_wide, tier_qualified_path, tier_type_member,
    tier_wildcard, Visible,
};

/// A name matching too many places to be useful is the same as not found.
/// Without this cap, a common short name (`Add`, `Get`, `Create`) would
/// dump every unrelated match in the repo onto an edge, tagged `[guess]` —
/// honest about confidence, but noise wearing an honesty label. Checked
/// once here rather than per tier: the ambiguity is a property of the
/// *name*, and this is the one place every language funnels through.
const MAX_GUESS_CANDIDATES: usize = 4;

/// Pass 2 for one file: turns each reference into edges by trying the tiers in order.
pub(super) fn resolve_file_refs(store: &Store, lc: &LangContext, fw: &FileWork) -> Result<()> {
    let ctx = lc.project;
    // Never across languages: a JS `fetchStats()` isn't a Python
    // `fetch_stats`, even when the names match.
    let same_language = |file: &str| {
        conventions::lang_of(file).is_none_or(|l| conventions::same_family(l, lc.lang))
    };
    let can_see = |s: &Symbol| {
        s.spans
            .first()
            .is_none_or(|sp| same_language(&sp.file) && lc.resolver.can_see(&fw.file, &sp.file))
    };
    let visible: Visible = &can_see;
    // Method names called through a receiver whose type is unknown
    // (`h.Store.Get()`, `New().With()`, an interface): no edge, but proof
    // that *some* method of that name is used (see `store::mentions`).
    let mut unresolved_calls: HashSet<String> = fw.macro_calls.clone();
    // Types the framework creates and calls: registered ones, plus types
    // extending a base that isn't in the repo (`: IHostedService`,
    // `: ISchemaFilter`), whose public methods the library calls.
    let mut registered: HashSet<String> = fw.registered.clone();
    // Names used as values that nothing resolved (see below): uses, not edges.
    let mut value_names: HashSet<String> = HashSet::new();
    // The same calls with *who* made them and where, for `explain`.
    let mut dynamic_calls: Vec<(String, String, u32)> = Vec::new();
    let mut record_dynamic = |r: &RawRef, name: &str| {
        unresolved_calls.insert(name.to_string());
        if let Some(src) = fw.chain_to_id.get(&r.container) {
            dynamic_calls.push((src.clone(), name.to_string(), r.span.start_line));
        }
    };
    for r in &fw.refs {
        if r.chain.is_empty() {
            continue;
        }
        if !r.resolvable {
            // Dynamic receiver: only the method's name is known.
            if r.kind == EdgeKind::Calls {
                record_dynamic(r, r.chain.last().unwrap());
            }
            continue; // nothing to point to, not a guess among candidates
        }
        let Some(src_id) = fw.chain_to_id.get(&r.container) else {
            continue;
        };
        let last = r.chain.last().unwrap();
        let multi = r.chain.len() > 1;

        let edge_to = |dst, confidence| Edge {
            src: src_id.clone(),
            dst,
            kind: r.kind,
            confidence,
            via: Some(r.span.clone()),
        };

        // Tier 0: a confirmed answer beats guessing every time. A pin is
        // `Exact` — a person confirmed this specific call site, which is
        // stronger evidence than any textual tier produces.
        if let Some(target) = store.find_pin(src_id, last)? {
            store.upsert_edge(&edge_to(target, Confidence::Exact))?;
            continue;
        }

        // A name used as a value is usually a variable, so for those only
        // the evidence-based tiers apply (this file, an import, a written
        // path); matching the name anywhere in the project would turn
        // every local `config` into a use of some unrelated `config()`.
        let value_use = r.kind == EdgeKind::References;

        // A qualified call names where it goes (`web::run()`, `crate::a::f()`),
        // so the import and path tiers must win over a same-named symbol in
        // this file: otherwise `web::run()` inside `commands/serve.rs`
        // resolves to serve's *own* `run`. A bare `f()` checks this file first.
        let (mut candidates, mut confidence) = if multi {
            let mut found = tier_imported(store, ctx, &fw.file, &r.chain)?;
            if found.0.is_empty() {
                found = tier_qualified_path(store, lc, &fw.file, r)?;
            }
            if found.0.is_empty() {
                found = tier_type_member(store, &r.chain, visible)?;
            }
            found
        } else {
            tier_file_scope(fw, &r.chain)
        };
        if candidates.is_empty() {
            (candidates, confidence) = if multi {
                tier_file_scope(fw, &r.chain)
            } else {
                tier_imported(store, ctx, &fw.file, &r.chain)?
            };
        }
        if candidates.is_empty() && !multi {
            (candidates, confidence) = tier_qualified_path(store, lc, &fw.file, r)?;
        }
        if candidates.is_empty() && !value_use {
            (candidates, confidence) = tier_wildcard(store, ctx, &fw.file, last, visible)?;
        }
        if candidates.is_empty() && !value_use {
            (candidates, confidence) = tier_project_wide(store, last, multi, visible)?;
        }
        if value_use && candidates.is_empty() {
            // `setTimeout(checkApiHealth, 500)` in a plain script: no
            // import says where it's from, so no edge (it may be a local),
            // but the name is used: a mention keeps it off `map`'s dead list.
            value_names.insert(last.to_string());
        }
        if value_use {
            // Only a *function* used as a value is a use worth an edge.
            candidates = store
                .symbols_by_ids(candidates)?
                .into_iter()
                .filter(|s| matches!(s.kind, SymbolKind::Function | SymbolKind::Method))
                .map(|s| s.id)
                .collect();
        }

        // `x.Save()` inside `Save` is only recursion when `x` is this
        // object; on anything else it's a same-named method elsewhere.
        let on_self = r.chain.len() == 2 && ["self", "this", "Self"].contains(&r.chain[0].as_str());
        if multi && !on_self {
            candidates.retain(|c| c != src_id);
        }
        let too_ambiguous =
            confidence == Confidence::Guess && candidates.len() > MAX_GUESS_CANDIDATES;
        if candidates.is_empty() && matches!(r.kind, EdgeKind::Extends | EdgeKind::Implements) {
            if let Some(ty) = r.container.rsplit('.').next().filter(|t| !t.is_empty()) {
                registered.insert(ty.to_string());
            }
        }
        if candidates.is_empty() || too_ambiguous {
            // `x.foo()` whose receiver couldn't be typed: a mention of
            // `foo`, not an edge. (A bare unresolved `foo()` is a builtin
            // or third-party call; a project `foo` would have resolved.)
            // Also a method *value*: `app.Post("/x", h.ChatCompletions)`.
            if multi && matches!(r.kind, EdgeKind::Calls | EdgeKind::References) {
                record_dynamic(r, last);
            }
            continue;
        }
        for dst in candidates {
            store.upsert_edge(&edge_to(dst, confidence))?;
        }
    }
    unresolved_calls.extend(value_names);
    store.set_mentions(&fw.file, MentionKind::Call, &unresolved_calls)?;
    store.set_mentions(&fw.file, MentionKind::Registered, &registered)?;
    store.set_dynamic_calls(&fw.file, &dynamic_calls)?;
    Ok(())
}
