//! Compares the symbols on both sides: which were added, removed, moved to
//! another file, or kept their place but changed their parameters.

use std::collections::HashSet;

use super::facts::{Snapshot, SymbolFact};
use super::SignatureChange;

/// What changed between the two sides' symbols.
pub(super) struct SymbolDiff {
    pub(super) added: Vec<SymbolFact>,
    pub(super) removed: Vec<SymbolFact>,
    /// (new fact, file it moved *from*)
    pub(super) moved: Vec<(SymbolFact, String)>,
    /// Callers are filled in later, from the working tree's graph.
    pub(super) signature_changes: Vec<SignatureChange>,
    /// (old, new) versions of every symbol present on both sides.
    pub(super) matched: Vec<(SymbolFact, SymbolFact)>,
}

/// Pairs up each symbol across `old` and `new`. `keep` drops test code
/// unless it was asked for.
pub(super) fn compare(
    old: &Snapshot,
    new: &Snapshot,
    keep: impl Fn(&SymbolFact) -> bool,
) -> SymbolDiff {
    let mut d = SymbolDiff {
        added: Vec::new(),
        removed: Vec::new(),
        moved: Vec::new(),
        signature_changes: Vec::new(),
        matched: Vec::new(),
    };
    let all_keys: HashSet<&String> = old.symbols.keys().chain(new.symbols.keys()).collect();
    for key in all_keys {
        match (old.symbols.get(key), new.symbols.get(key)) {
            (None, Some(nv)) => d.added.extend(nv.iter().filter(|f| keep(f)).cloned()),
            (Some(ov), None) => d.removed.extend(ov.iter().filter(|f| keep(f)).cloned()),
            (Some(ov), Some(nv)) if ov.len() == 1 && nv.len() == 1 => {
                let (o, n) = (&ov[0], &nv[0]);
                if !keep(n) {
                    continue;
                }
                if o.file != n.file {
                    d.moved.push((n.clone(), o.file.clone()));
                }
                if normalized(&o.signature) != normalized(&n.signature) {
                    d.signature_changes.push(signature_change(o, n));
                }
                d.matched.push((o.clone(), n.clone()));
            }
            // Ambiguous on one or both sides: too uncertain to claim a
            // specific pairing moved or changed — never guess.
            _ => {}
        }
    }
    for (o, n) in pair_signature_changes(&mut d.removed, &mut d.added) {
        d.signature_changes.push(signature_change(&o, &n));
        d.matched.push((o, n));
    }
    d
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
