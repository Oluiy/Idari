use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::render::Level;

#[derive(Parser)]
#[command(
    name = "idari",
    version,
    about = "Explains a codebase to the person who owns it."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Scan the repo and (re)build the local index.
    Index {
        /// Repo root to index. Defaults to the current directory.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Explain what a symbol is and what it touches.
    Explain {
        symbol: String,
        /// Repo root the index lives under. Defaults to the current directory.
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long, value_enum, default_value_t = Level::Dev)]
        level: Level,
    },
    /// Show structural changes since a git ref (added/removed/moved
    /// symbols, new side effects, new dependencies, directory-shape
    /// changes) — the drift detector.
    Changes {
        #[arg(long)]
        since: String,
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Show the architecture overview: hotspots, possibly-dead code, and
    /// module-level import cycles, from the current index.
    Map {
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long, value_enum, default_value_t = Level::Dev)]
        level: Level,
    },
    /// Start the local web UI over the current index (binds to
    /// 127.0.0.1 only — never exposed to the LAN).
    Serve {
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value_t = 4173)]
        port: u16,
    },
}
