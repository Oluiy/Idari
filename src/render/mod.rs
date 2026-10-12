//! Audience-tiered rendering (ARCHITECTURE.md §8). All prose here is
//! deterministic string formatting over facts already computed by
//! `src/query/`; nothing here inspects source code or makes a judgment call
//! the query layer didn't already make.
//!
//! Layout — one file per command, plus shared helpers:
//! - `explain.rs` — `idari explain` (novice / dev / architect)
//! - `changes.rs` — `idari changes`
//! - `map.rs`     — `idari map`
//! - `tour.rs`    — `idari tour`
//! - `routes.rs`  — `idari routes`, and the `[http]` link lines `explain` shows
//! - `patterns/`  — inferred design patterns, worded once for all of them
//! - `style.rs`   — the colour palette (one meaning per colour) and helpers

mod changes;
mod explain;
mod map;
mod patterns;
mod routes;
mod style;
mod tour;

use clap::ValueEnum;

use style::{styled, ADDED, COUNT, MOVED, REMOVED};

/// `idari index`'s one-line summary: added / updated / unchanged / removed.
pub fn index_summary(
    added: usize,
    updated: usize,
    unchanged: usize,
    removed: usize,
    total: i64,
) -> String {
    format!(
        "indexed {} files: {} added, {} updated, {unchanged} unchanged, {} removed",
        styled(COUNT, &total.to_string()),
        styled(ADDED, &added.to_string()),
        styled(MOVED, &updated.to_string()),
        styled(REMOVED, &removed.to_string()),
    )
}

pub use changes::{changes_dev, changes_json};
pub use explain::{explain_architect, explain_dev, explain_json, explain_novice};
pub use map::{map_dev, map_json, map_novice};
pub use patterns::{role_line, role_of};
pub use routes::{routes_dev, routes_json};
pub use tour::{tour_dev, tour_json};

/// The three audiences — `dev` is the default. Three, not five: seniority
/// isn't a five-point scale in terms of *which facts are needed*, it's
/// three questions ("what's this for" / "where is it, what calls it" /
/// "what breaks if I change it").
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum Level {
    Novice,
    #[default]
    Dev,
    Architect,
}
