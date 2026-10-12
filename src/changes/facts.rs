//! Turning one side's source files into comparable facts: symbols keyed by
//! a file-independent `move_key`, external dependencies, top-level
//! directories, and the file list itself.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::graph::{Attr, EffectSet, SymbolKind};
use crate::lang::{self, Lang};

use super::sources::SourceFile;

/// What `changes` compares about one symbol: name, kind, place, signature and effects.
#[derive(Serialize, Clone)]
pub struct SymbolFact {
    pub qualified: String,
    pub name: String,
    pub kind: SymbolKind,
    pub file: String,
    pub signature: Option<String>,
    pub attrs: Vec<Attr>,
    #[serde(skip)]
    pub(super) effects: EffectSet,
    /// `move_key` minus arity/parameters: the same function before and
    /// after its parameter list changed. Used to pair a "removed" and an
    /// "added" back into one signature change.
    #[serde(skip)]
    pub(super) loose_key: String,
}

/// Everything `changes` needs from the code at one moment: its symbols, modules and folders.
pub(super) struct Snapshot {
    /// move_key → every symbol sharing it (usually one; more means the key
    /// is ambiguous and can't be used to claim a move).
    pub(super) symbols: HashMap<String, Vec<SymbolFact>>,
    pub(super) externals: HashSet<String>,
    pub(super) top_level_dirs: HashSet<String>,
    pub(super) files: HashSet<String>,
}

/// Everything the persisted `SymbolId` covers *except* the file — so a
/// symbol that moved between files keeps the same key.
fn move_key(
    lang: Lang,
    container: &str,
    name: &str,
    kind: SymbolKind,
    arity: Option<u8>,
    param_hash: Option<&str>,
) -> String {
    format!("{lang}\u{1}{container}\u{1}{name}\u{1}{kind:?}\u{1}{arity:?}\u{1}{param_hash:?}")
}

/// Parses the files of one version of the code into a `Snapshot`.
pub(super) fn snapshot(files: &[SourceFile]) -> Snapshot {
    let mut internal_modules = HashSet::new();
    let mut top_level_dirs = HashSet::new();
    let mut file_set = HashSet::new();
    for f in files {
        internal_modules.insert(lang::module_path_of(f.lang, &f.path, &f.content));
        if let Some((dir, _)) = f.path.split_once('/') {
            top_level_dirs.insert(dir.to_string());
        }
        file_set.insert(f.path.clone());
    }

    let mut symbols: HashMap<String, Vec<SymbolFact>> = HashMap::new();
    let mut externals = HashSet::new();

    for f in files {
        let Some(extractor) = lang::extractor_for(f.lang) else {
            continue;
        };
        let Some(tree) = extractor.parse(&f.content, &f.path) else {
            continue;
        };
        let module_path = lang::module_path_of(f.lang, &f.path, &f.content);

        for def in extractor.definitions(&tree, &f.content, &f.path) {
            if def.kind == SymbolKind::Module {
                continue;
            }
            let key = move_key(
                f.lang,
                &def.container,
                &def.name,
                def.kind,
                def.arity,
                def.param_hash.as_deref(),
            );
            // A root-level file (e.g. Go's `main.go`) has an empty module
            // path — skip it rather than render a leading-dot `.Run`.
            let qualified = [module_path.as_str(), &def.container, &def.name]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(".");
            let loose_key = format!(
                "{}\u{1}{}\u{1}{}\u{1}{:?}",
                f.lang, def.container, def.name, def.kind
            );
            symbols.entry(key).or_default().push(SymbolFact {
                qualified,
                name: def.name,
                kind: def.kind,
                file: f.path.clone(),
                signature: def.signature,
                attrs: def.attrs,
                effects: def.effects,
                loose_key,
            });
        }

        for imp in extractor.imports(&tree, &f.content, &f.path) {
            let is_relative = imp.module.starts_with('.') || imp.relative_level > 0;
            if is_relative || imp.module.is_empty() {
                continue;
            }
            // Python binds `import a.b.c` under top segment `a` — check
            // that, not the full dotted path, against indexed modules.
            let top_segment = imp.module.split('.').next().unwrap_or(&imp.module);
            let internal =
                internal_modules.contains(&imp.module) || internal_modules.contains(top_segment);
            if !internal && !lang::stdlib::is_standard_library(f.lang, &imp.module) {
                externals.insert(imp.module.clone());
            }
        }
    }

    Snapshot {
        symbols,
        externals,
        top_level_dirs,
        files: file_set,
    }
}
