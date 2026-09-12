mod changes;
mod cli;
mod graph;
mod index;
mod lang;
mod query;
mod render;
mod scan;
mod store;
mod web;

use std::path::Path;

use anyhow::{bail, Context, Result};
use clap::Parser;

use cli::{Cli, Command};
use render::Level;
use store::Store;

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Index { path } => run_index(&path),
        Command::Explain {
            symbol,
            path,
            json,
            level,
        } => run_explain(&path, &symbol, json, level),
        Command::Changes { since, path, json } => run_changes(&path, &since, json),
        Command::Map { path, json, level } => run_map(&path, json, level),
        Command::Serve { path, port } => run_serve(&path, port),
    }
}

fn open_store(path: &Path) -> Result<Store> {
    if !path.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    let idari_dir = path.join(".idari");
    std::fs::create_dir_all(&idari_dir)
        .with_context(|| format!("creating {}", idari_dir.display()))?;
    Store::open(&idari_dir)
}

fn run_index(path: &Path) -> Result<()> {
    let store = open_store(path)?;
    let outcome = scan::scan(path, &store)?;
    // scan() canonicalizes its own root internally; index:: needs the same
    // absolute base to join repo-relative paths back into real files.
    let root = path
        .canonicalize()
        .with_context(|| format!("resolving {}", path.display()))?;
    index::index_changed_files(&store, &root, &outcome.changed)?;

    println!(
        "indexed: +{} ~{} ={} -{} (total {})",
        outcome.added,
        outcome.updated,
        outcome.unchanged,
        outcome.removed,
        store.file_count()?
    );
    for (p, reason) in &outcome.skipped {
        eprintln!("skipped {p}: {reason}");
    }
    Ok(())
}

fn run_explain(path: &Path, symbol: &str, json: bool, level: Level) -> Result<()> {
    let store = open_store(path)?;
    let result = query::explain(&store, symbol)?;
    if json {
        println!("{}", render::explain_json(&result)?);
        return Ok(());
    }
    match level {
        Level::Novice => print!("{}", render::explain_novice(&result)),
        Level::Dev => print!("{}", render::explain_dev(&result)),
        Level::Architect => {
            let blast_radii: Vec<_> = result
                .matches
                .iter()
                .map(|m| query::blast_radius(&store, &m.symbol.id, 3))
                .collect::<Result<Vec<_>>>()?;
            print!("{}", render::explain_architect(&result, &blast_radii));
        }
    }
    Ok(())
}

/// Independent of the persisted index by design (see `src/changes.rs`'s
/// module doc) — no `open_store` here, this never touches `.idari/`.
fn run_changes(path: &Path, since: &str, json: bool) -> Result<()> {
    let report = changes::diff(path, since)?;
    if json {
        println!("{}", render::changes_json(&report)?);
    } else {
        print!("{}", render::changes_dev(&report));
    }
    Ok(())
}

fn run_serve(path: &Path, port: u16) -> Result<()> {
    if !path.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    web::run(path.join(".idari"), port)
}

fn run_map(path: &Path, json: bool, level: Level) -> Result<()> {
    let store = open_store(path)?;
    if store.file_count()? == 0 {
        bail!("index is empty — run `idari index` first");
    }
    let result = query::map::build_map(&store)?;
    if json {
        println!("{}", render::map_json(&result)?);
        return Ok(());
    }
    match level {
        Level::Novice => print!("{}", render::map_novice(&result)),
        Level::Dev | Level::Architect => print!("{}", render::map_dev(&result)),
    }
    Ok(())
}
