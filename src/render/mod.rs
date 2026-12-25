//! Output for each audience (novice, dev, architect). All prose here is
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

use std::path::Path;

use style::{file_link, styled, truncate, ADDED, COUNT, MOVED, REMOVED};

use crate::scan::ScanOutcome;

/// Most files listed per group, so a first index of a big repo stays readable.
const INDEX_LIST_LIMIT: usize = 50;

/// `idari index`'s summary line, then each added (+), updated (~) and
/// removed (-) file. Added and updated ones are clickable; removed ones
/// no longer exist. `full`: every file counts as updated, so that group
/// isn't listed.
pub fn index_summary(root: &Path, outcome: &ScanOutcome, total: i64, full: bool) -> String {
    let mut out = format!(
        "indexed {} files: {} added, {} updated, {} unchanged, {} removed",
        styled(COUNT, &total.to_string()),
        styled(ADDED, &outcome.added.len().to_string()),
        styled(MOVED, &outcome.updated.len().to_string()),
        outcome.unchanged,
        styled(REMOVED, &outcome.removed.len().to_string()),
    );
    let updated: &[String] = if full { &[] } else { &outcome.updated };
    for (mark, style, files, clickable) in [
        ("+", ADDED, &outcome.added[..], true),
        ("~", MOVED, updated, true),
        ("-", REMOVED, &outcome.removed[..], false),
    ] {
        let (shown, more) = truncate(files, INDEX_LIST_LIMIT);
        for file in shown {
            let name = if clickable {
                file_link(&root.join(file), file)
            } else {
                file.clone()
            };
            out.push_str(&format!("\n  {} {name}", styled(style, mark)));
        }
        if more > 0 {
            out.push_str(&format!("\n  {} … and {more} more", styled(style, mark)));
        }
    }
    out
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
