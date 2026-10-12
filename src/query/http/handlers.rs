//! A route whose handler is passed by name but defined in another file
//! (`app.Post("/logout", h.Logout)` with `Logout` in `handlers.go`): found
//! by name in the rest of the repo, narrowed to the route's own folder (a
//! Go or Python package) and to a type the receiver names (`handler.X` or
//! `h.X` -> `Handler.X`). Left on the registering file when it's still
//! ambiguous: a wrong handler is worse than none.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::graph::{GraphStore, Symbol, SymbolKind};
use crate::store::{HttpRow, Store};

/// Points each route registered by name at its handler function, when it can be found.
pub(super) fn resolve(store: &Store, routes: &mut [HttpRow]) -> Result<()> {
    for route in routes.iter_mut() {
        let Some(reference) = route.handler.clone() else {
            continue;
        };
        let (receiver, name) = reference.rsplit_once('.').unwrap_or(("", &reference));
        let candidates: Vec<Symbol> = store
            .find_by_name(name)?
            .into_iter()
            .filter(|s| matches!(s.kind, SymbolKind::Method | SymbolKind::Function))
            .collect();
        if let Some(found) = pick(&route.file, receiver, &candidates) {
            route.symbol = found.id.clone();
            route.name = found.qualified.clone();
        }
    }
    Ok(())
}

/// The only candidate left after narrowing, trying in order: all of them,
/// those on a type the receiver names, those in the route's folder, and
/// those in the folder on that type.
fn pick<'a>(route_file: &str, receiver: &str, candidates: &'a [Symbol]) -> Option<&'a Symbol> {
    let here = folder(route_file);
    let near = |s: &&Symbol| s.spans.first().is_some_and(|sp| folder(&sp.file) == here);
    let typed = |s: &&Symbol| receiver_names(receiver, s);
    let all: Vec<&Symbol> = candidates.iter().collect();
    let steps: [Vec<&Symbol>; 4] = [
        all.clone(),
        all.iter().copied().filter(typed).collect(),
        all.iter().copied().filter(near).collect(),
        all.iter().copied().filter(near).filter(typed).collect(),
    ];
    steps.into_iter().find_map(|set| match set.as_slice() {
        [one] => Some(*one),
        _ => None,
    })
}

/// A file's directory.
fn folder(file: &str) -> Option<PathBuf> {
    Path::new(file).parent().map(Path::to_path_buf)
}

/// `handler` or `h` names a method on `Handler`; `views` a function in
/// `views`: the receiver matches the start of the owner's name.
fn receiver_names(receiver: &str, s: &Symbol) -> bool {
    let owner = s
        .qualified
        .rsplit(['.', '/', ':'])
        .nth(1)
        .unwrap_or("")
        .to_ascii_lowercase();
    let receiver = receiver.to_ascii_lowercase();
    !receiver.is_empty() && owner.starts_with(&receiver)
}

#[cfg(test)]
#[path = "handlers_tests.rs"]
mod tests;
