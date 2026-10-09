//! `idari pin` / `idari pins`: the deterministic "learning" mechanism from
//! docs/ROADMAP.md's Year 1 Q1 — a permanent, auditable memory of confirmed
//! resolutions, not a trained model. See `store::pinned_resolutions`'
//! schema comment and `index.rs::resolve_file_refs`'s tier-0 check for how
//! a pin is actually applied.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Result};

use crate::graph::{GraphStore, Symbol};
use crate::store::{PinnedResolution, Store};

/// Resolves a user-typed name to exactly one symbol, or explains the
/// ambiguity and stops — never silently picks one, the same rule
/// `explain`'s ambiguous-name handling already follows. Accepts either a
/// bare name or a dotted qualified suffix (e.g. `TokenService.AdminToken`)
/// to disambiguate without requiring the full qualified path.
fn resolve_one(store: &Store, label: &str, typed: &str) -> Result<Symbol> {
    let bare = typed.rsplit('.').next().unwrap_or(typed);
    let mut matches = store.find_by_name(bare)?;
    if matches.len() > 1 && typed.contains('.') {
        matches.retain(|s| s.qualified == typed || s.qualified.ends_with(&format!(".{typed}")));
    }
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => bail!("no symbol matching `{typed}` found for {label} — run `idari index` first, or check the name"),
        _ => {
            let list = matches
                .iter()
                .map(|s| format!("  {} `{}`", s.kind.as_str(), s.qualified))
                .collect::<Vec<_>>()
                .join("\n");
            bail!("`{typed}` is ambiguous for {label} — use a more specific dotted name, e.g.:\n{list}")
        }
    }
}

/// Seconds since 1970: when a pin was set.
fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Runs `idari pin`: records that `caller`'s use of `ref_name` means `target`, for good.
pub fn pin(
    store: &Store,
    caller: &str,
    ref_name: &str,
    target: &str,
    reason: Option<String>,
) -> Result<()> {
    let caller_sym = resolve_one(store, "the caller", caller)?;
    let target_sym = resolve_one(store, "the target", target)?;

    store.upsert_pin(
        &PinnedResolution {
            caller_symbol_id: caller_sym.id.clone(),
            ref_name: ref_name.to_string(),
            target_symbol_id: target_sym.id.clone(),
            reason,
        },
        unix_now(),
    )?;

    println!(
        "Pinned: inside `{}`, `{ref_name}` now resolves to `{}`.",
        caller_sym.qualified, target_sym.qualified
    );
    // Plain `idari index` only re-resolves files whose *content* changed —
    // a pin changes how existing content resolves without touching the
    // file, so it needs the file force-re-resolved regardless of its hash.
    println!("Run `idari index --full` for this to take effect on the graph.");
    Ok(())
}

/// Runs `idari pins`: every pin, with its reason.
pub fn list(store: &Store) -> Result<()> {
    let pins = store.list_pins()?;
    if pins.is_empty() {
        println!("No pins yet. `idari pin <caller> <ref-name> <target>` adds one.");
        return Ok(());
    }
    for p in pins {
        // A pin whose caller/target no longer exists still shows up here —
        // inspectable even when stale, rather than silently vanishing from
        // view the moment it stops applying (see find_pin's own doc).
        let caller_label = store
            .get(&p.caller_symbol_id)?
            .map(|s| s.qualified)
            .unwrap_or_else(|| format!("<gone: {}>", p.caller_symbol_id));
        let target_label = store
            .get(&p.target_symbol_id)?
            .map(|s| s.qualified)
            .unwrap_or_else(|| format!("<gone: {}>", p.target_symbol_id));
        let reason = p.reason.map(|r| format!(" — {r}")).unwrap_or_default();
        println!("{caller_label} :: {} -> {target_label}{reason}", p.ref_name);
    }
    Ok(())
}
