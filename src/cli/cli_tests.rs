//! Tests for `cli/`.

use clap::{CommandFactory, Parser};

use super::{Cli, Command};

/// Every command, flag and help text is well-formed (duplicate short
/// flags, bad defaults, …): clap's own consistency check.
#[test]
fn the_command_line_is_well_formed() {
    Cli::command().debug_assert();
}

#[test]
fn routes_parses_its_flags() {
    let cli = Cli::parse_from(["idari", "routes", "--json", "-p", "repo"]);
    assert!(matches!(cli.command, Command::Routes { json: true, .. }));
}
