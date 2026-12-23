//! The command line: every `idari` command, its flags and its `--help` text.
//! Parsing only; `main.rs` hands each command to `src/commands/`.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::render::Level;

mod help;

use help::colored;

// The parsed command line: which command was run, with its flags.
// (`//`, not `///`: clap would show a doc comment in `--help`.)
#[derive(Parser)]
#[command(
    name = "idari",
    version,
    styles = help::STYLES,
    about = "Explains a codebase to the person who owns it.",
    after_help = colored("START HERE — the 90-second loop, after an AI session or before a PR:\n  \
        idari index .                           # 1. build the local index (fast, incremental)\n  \
        idari changes                           # 2. what structurally changed, incl. moved code\n  \
        idari explain <symbol>                  # 3. anything above you don't recognise\n\n\
        ALSO:\n  \
        idari changes --since HEAD~5            # drift since any commit, branch, or tag\n  \
        idari tour                              # new here? entry points per service, and what they reach\n  \
        idari routes                            # which frontend calls reach which backend route [http]\n  \
        idari map                               # hotspots, patterns, possibly-dead code, import cycles\n  \
        idari serve                             # local web UI over the same index\n\n\
        Run `idari <command> --help` for a command's own flags and examples.")
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

// One variant per `idari` command; the `///` comment on each is its `--help` text.
#[derive(Subcommand)]
pub enum Command {
    /// Scan the repo and (re)build the local index. Run this first, and
    /// again any time files change — it's incremental, so a re-run with
    /// nothing changed is a fast no-op.
    Index {
        /// Repo root to index.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Re-resolve every file, not just ones whose content changed.
        /// Needed after `idari pin`, so the pin takes effect on unchanged
        /// files. (After upgrading Idari, the next `idari index` does a
        /// full run by itself.)
        #[arg(long)]
        full: bool,
    },
    /// Show structural changes since a git ref (the last commit by
    /// default): symbols added, removed, or moved (not reported as
    /// delete+add), new side effects on existing code, and new/removed
    /// dependencies — the drift detector, and the place to start after an
    /// AI session. Works directly off git + the working tree; does not
    /// need `idari index` to have been run.
    #[command(after_help = colored("EXAMPLES:\n  \
        idari changes                           # uncommitted work vs. the last commit\n  \
        idari changes --since HEAD~5\n  \
        idari changes --since main --path ../other-repo\n  \
        idari changes --since v1.2.0 --json"))]
    Changes {
        /// Any git commit-ish: a ref, tag, branch, or commit SHA. Defaults
        /// to HEAD, i.e. what the working tree has that the last commit
        /// doesn't — the "what did this session just do to my code" case,
        /// which needs nothing committed first.
        #[arg(short, long, default_value = "HEAD")]
        since: String,
        /// Repo root — must be a git repository (or inside one).
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
        /// Print the full result as JSON instead of formatted text.
        #[arg(short, long)]
        json: bool,
        /// Don't exclude test files/functions from the diff. Off by
        /// default — new/moved test fixtures otherwise crowd out the
        /// production-code changes this exists to surface.
        #[arg(long)]
        include_tests: bool,
    },
    /// Explain what a symbol is and what it touches: where it's defined,
    /// its signature/doc, what it calls, and what calls it.
    #[command(after_help = colored("EXAMPLES:\n  \
        idari explain PaymentProcessor\n  \
        idari explain run --path ../other-repo\n  \
        idari explain used --level novice       # plain-language summary\n  \
        idari explain Foo --level architect     # adds what else a change would reach\n\n\
        Requires `idari index` to have been run on this path first."))]
    Explain {
        /// Bare name of a function/class/method/etc. to look up — e.g.
        /// `PaymentProcessor` or `charge`. Ambiguous names (matching more
        /// than one symbol) show every match rather than guessing.
        symbol: String,
        /// Repo root the index lives under.
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
        /// Print the full result as JSON instead of formatted text.
        #[arg(short, long)]
        json: bool,
        /// Audience: novice (plain language), dev (signatures/locations,
        /// default), or architect (adds what else a change would reach).
        #[arg(short, long, value_enum, default_value_t = Level::Dev)]
        level: Level,
    },
    /// Show the architecture overview: hotspots (the code the most other
    /// code depends on), possibly-dead code (no detected callers), and
    /// modules that import each other in a loop. Requires `idari index` first.
    #[command(after_help = colored("EXAMPLES:\n  \
        idari map\n  \
        idari map --level novice     # one-paragraph plain-language summary\n  \
        idari map --include-tests    # don't exclude test fixtures\n  \
        idari map --json"))]
    Map {
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
        /// Print the full result as JSON instead of formatted text.
        #[arg(short, long)]
        json: bool,
        #[arg(short, long, value_enum, default_value_t = Level::Dev)]
        level: Level,
        /// Don't exclude test files/functions from hotspots and dead-code.
        /// Off by default: a helper called from 20 test cases isn't an
        /// architectural hotspot, and a test function has no caller by
        /// definition, so both lists are mostly test noise without this.
        #[arg(long)]
        include_tests: bool,
    },
    /// A guided tour for someone new: per service, where requests enter
    /// (HTTP endpoints, message handlers, `main`), the code each one calls
    /// (through interfaces to the implementation), and what it touches.
    /// Requires `idari index` first.
    #[command(after_help = colored("EXAMPLES:\n  \
        idari tour\n  \
        idari tour --json"))]
    Tour {
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
        /// Print the full result as JSON instead of formatted text.
        #[arg(short, long)]
        json: bool,
        /// Include test code's entry points too.
        #[arg(long)]
        include_tests: bool,
    },
    /// Frontend-to-backend links: which HTTP calls reach which routes.
    ///
    /// Every HTTP route the code serves
    /// (`[HttpGet]`, `@router.get`, `app.get(...)`), the calls that reach it
    /// (`fetch`, `axios`, `HttpClient`, wrappers like `apiFetch`), and calls
    /// that reach no route here. Matched by URL, so every link is tagged
    /// `[http]`. Requires `idari index` first.
    #[command(after_help = colored("EXAMPLES:\n  \
        idari routes\n  \
        idari routes --json"))]
    Routes {
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
        /// Print the full result as JSON instead of formatted text.
        #[arg(short, long)]
        json: bool,
        /// List the test calls that hit each route. Off by default: a test
        /// exercising an endpoint isn't the frontend, and one endpoint can
        /// have a dozen, so they're summarised as a count instead.
        #[arg(long)]
        include_tests: bool,
    },
    /// Start the local web UI over the current index: an overview, a
    /// dependency graph, and a search box. Binds to 127.0.0.1 only — never
    /// exposed to the LAN. Requires `idari index` first.
    Serve {
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
        /// Port to listen on.
        #[arg(long, default_value_t = 4173)]
        port: u16,
    },
    /// Teach Idari a confirmed resolution so it never has to guess this
    /// exact call site again — a permanent, auditable memory, not a
    /// trained model (see docs/ROADMAP.md). Requires `idari index` first, and
    /// again afterward for the pin to take effect on the graph.
    #[command(after_help = colored("EXAMPLES:\n  \
        idari pin AdminToken Add PostType.Add\n  \
        idari pin TokenService.charge log Logger.log --reason \"self.log, not the builtin\"\n\n\
        <caller>/<target> may be a bare name or a dotted qualified suffix (to disambiguate\n\
        when the bare name matches more than one symbol). <ref-name> is the exact bare name\n\
        as it appears at the ambiguous call site, e.g. the `Add` in `list.Add(x)`."))]
    Pin {
        /// The function/method making the ambiguous call.
        caller: String,
        /// The bare name as written at the call site (e.g. `Add`, not `list.Add`).
        ref_name: String,
        /// The symbol this call should resolve to.
        target: String,
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
        /// Why — shown back in `idari pins`, purely for your own future reference.
        #[arg(long)]
        reason: Option<String>,
    },
    /// List every pin — nothing pinned is ever invisible.
    Pins {
        #[arg(short, long, default_value = ".")]
        path: PathBuf,
    },
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
