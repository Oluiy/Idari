//! Entry point: parse the command line (`cli/`) and hand off to the
//! matching command (`commands/`). No logic lives here.
//!
//! Layers, top to bottom (ARCHITECTURE.md §2):
//! - `cli`, `commands` — arguments and one runner per subcommand
//! - `render`, `web`   — output: terminal text/JSON, and the local web UI
//! - `query`, `changes`— read-side analysis over the graph / git history
//! - `index`, `scan`   — building the graph from source
//! - `lang`            — one module per supported language
//! - `graph`, `store`  — the data model and its SQLite persistence

mod changes;
mod cli;
mod commands;
mod graph;
mod index;
mod lang;
mod query;
mod render;
mod scan;
mod store;
mod testcode;
mod web;

use anyhow::Result;
use clap::Parser;

use cli::{Cli, Command};

/// Parses the command line and runs the chosen command.
fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Index { path, full } => commands::index::run(&path, full),
        Command::Explain {
            symbol,
            path,
            json,
            level,
        } => commands::explain::run(&path, &symbol, json, level),
        Command::Changes {
            since,
            path,
            json,
            include_tests,
        } => commands::changes::run(&path, &since, json, include_tests),
        Command::Map {
            path,
            json,
            level,
            include_tests,
        } => commands::map::run(&path, json, level, include_tests),
        Command::Serve { path, port } => commands::serve::run(&path, port),
        Command::Tour {
            path,
            json,
            include_tests,
        } => commands::tour::run(&path, json, include_tests),
        Command::Routes {
            path,
            json,
            include_tests,
        } => commands::routes::run(&path, json, include_tests),
        Command::Pin {
            caller,
            ref_name,
            target,
            path,
            reason,
        } => commands::pin::pin(
            &commands::open_store(&path)?,
            &caller,
            &ref_name,
            &target,
            reason,
        ),
        Command::Pins { path } => commands::pin::list(&commands::open_store(&path)?),
    }
}
