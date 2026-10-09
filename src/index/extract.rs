//! Pass 1: parse and persist one file's own symbols and import bindings —
//! nothing that depends on *other* files. Produces a `FileWork` that pass 2
//! (`resolve.rs`) turns into edges.
//!
//! Split in two so the slow part runs on every CPU core: `analyze` is pure
//! (parse, definitions, references; no database, no other file) and runs in
//! parallel (`analyze_all`); `persist` writes each result in order.

use std::collections::{HashMap, HashSet};

use anyhow::Result;

use crate::graph::{symbol_id, GraphStore, ImportBinding, Symbol, SymbolId, SymbolKind};
use crate::lang::{
    self, Definition, ImportResolver, Lang, ProjectContext, RawImport, RawRef, Resolved,
    SyntaxExtractor,
};
use crate::store::{HttpSide, MentionKind, NewHttpRow, Store};

/// What pass 2 needs to know about one file after pass 1 is done with it.
pub(super) struct FileWork {
    pub(super) file: String,
    /// A definition's own container-chain → its id: how a reference's
    /// enclosing scope (a string at extraction time) becomes an edge's `src`.
    pub(super) chain_to_id: HashMap<String, SymbolId>,
    /// Bare name → every id with that name in this file ("file scope").
    pub(super) by_name: HashMap<String, Vec<SymbolId>>,
    pub(super) refs: Vec<RawRef>,
    /// Names called inside macro arguments (Rust), seen but never parsed as
    /// calls: added to the file's call mentions in pass 2.
    pub(super) macro_calls: HashSet<String>,
    /// Types handed to a framework (`AddScoped<IFoo, Foo>()`): stored in
    /// pass 2 with the types extending an outside (library) base.
    pub(super) registered: HashSet<String>,
}

/// What persisting and resolving need about the language being indexed.
/// (Parsing needs only the extractor, handed to `analyze_all` directly so it
/// can run on many threads.)
pub(super) struct LangContext<'a> {
    pub(super) lang: Lang,
    pub(super) resolver: &'a dyn ImportResolver,
    pub(super) project: &'a ProjectContext,
}

/// Everything learned from one file on its own, before anything is written.
pub(super) struct Analysis {
    file: String,
    module_path: String,
    prepared: Prepared,
    imports: Vec<RawImport>,
    refs: Vec<RawRef>,
    type_mentions: HashSet<String>,
    macro_calls: HashSet<String>,
    registered: HashSet<String>,
    http: lang::http::HttpFacts,
}

/// `analyze` for every `(file, source)`, across all CPU cores, in input
/// order. Files that fail to parse are skipped (and reported).
pub(super) fn analyze_all(
    lang: Lang,
    extractor: &dyn SyntaxExtractor,
    files: &[(&str, &str)],
) -> Vec<Analysis> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let chunk = files.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .filter_map(|(file, src)| analyze(lang, extractor, file, src))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("analysis thread panicked"))
            .collect()
    })
}

/// Parses one file and extracts all it says on its own. Pure: no database,
/// no other file. `None` (after reporting why) for a file that couldn't be
/// parsed — one bad file never aborts the run. Takes the source text
/// rather than reading it, so a snapshot from git (`changes`) goes through
/// exactly the same pipeline as the working tree.
fn analyze(lang: Lang, extractor: &dyn SyntaxExtractor, file: &str, src: &str) -> Option<Analysis> {
    let Some(tree) = extractor.parse(src, file) else {
        eprintln!("skipping {file}: failed to parse");
        return None;
    };

    let mut defs = extractor.definitions(&tree, src, file);
    lang::collections::annotate_table_sizes(lang, &tree, &mut defs);
    lang::shapes::annotate_method_shapes(&tree, src, &mut defs);
    lang::bodies::annotate_bodies(&tree, src, &mut defs);
    let imports = extractor.imports(&tree, src, file);
    let mut refs = extractor.references(&tree, src, file);
    refs.extend(lang::collections::collection_refs(
        lang, &tree, src, file, &defs,
    ));
    let tables = lang::tables::table_refs(lang, &tree, src, file, &defs);
    // A table entry is already a `Registers` use; don't count it twice.
    let in_tables = tables
        .iter()
        .map(|r| (r.span.start_line, r.span.start_col))
        .collect();
    refs.extend(lang::values::value_refs(
        lang, &tree, src, file, &defs, &in_tables,
    ));
    refs.extend(tables);
    let module_path = lang::module_path_of(lang, file, src);
    let http = lang::http::extract(lang, &tree, src, &defs);

    // Plus the head of every qualified path: `Cli::parse()` and
    // `Assets::get()` use the type even when the method is derived and so
    // invisible to Idari.
    let type_mentions = lang::mentions::type_mentions(&tree, src)
        .into_iter()
        .chain(
            refs.iter()
                .filter(|r| r.chain.len() > 1)
                .map(|r| r.chain[0].clone()),
        )
        .collect();

    Some(Analysis {
        file: file.to_string(),
        prepared: prepare_symbols(lang, &module_path, &defs),
        module_path,
        imports,
        refs,
        type_mentions,
        macro_calls: lang::mentions::macro_call_mentions(&tree, src)
            .into_iter()
            .chain(lang::mentions::attribute_string_mentions(&tree, src))
            .collect(),
        registered: lang::mentions::registered_types(&tree, src),
        http,
    })
}

/// Writes one file's analysis (symbols, type mentions, import bindings) and
/// returns what pass 2 needs.
pub(super) fn persist(store: &Store, lc: &LangContext, a: Analysis) -> Result<FileWork> {
    persist_symbols(store, &a.prepared)?;
    store.set_mentions(&a.file, MentionKind::Type, &a.type_mentions)?;
    store.clear_imports_of_file(&a.file)?;
    persist_import_bindings(store, lc, &a.file, &a.module_path, &a.imports)?;
    persist_http(store, &a.file, &a.prepared, &a.http)?;
    Ok(FileWork {
        file: a.file,
        chain_to_id: a.prepared.chain_to_id,
        by_name: a.prepared.by_name,
        refs: a.refs,
        macro_calls: a.macro_calls,
        registered: a.registered,
    })
}

/// Stores the file's routes and HTTP calls against the symbols they sit in.
fn persist_http(
    store: &Store,
    file: &str,
    p: &Prepared,
    http: &lang::http::HttpFacts,
) -> Result<()> {
    // A chain (`Class.method`), else a name registered by reference
    // (`listSales`, `h.Logout`) that is unique in the file.
    let in_file = |chain: &str| -> Option<SymbolId> {
        let name = chain.rsplit('.').next().unwrap_or(chain);
        p.chain_to_id
            .get(chain)
            .or_else(|| match p.by_name.get(name).map(Vec::as_slice) {
                Some([only]) => Some(only),
                _ => None,
            })
            .cloned()
    };
    let module = p.chain_to_id.get("").cloned();
    // Not in this file: the file's module stands in, and a handler name is
    // kept for `query::http` to find in the rest of the repo (`h.Logout`).
    let row = |chain: &str, method: &Option<String>, path: &str, line: u32, is_route: bool| {
        let found = in_file(chain);
        let handler = (is_route && found.is_none() && !chain.is_empty()).then(|| chain.to_string());
        Some(NewHttpRow {
            symbol: found.or_else(|| module.clone())?,
            method: method.clone(),
            path: path.to_string(),
            line,
            handler,
        })
    };
    let routes: Vec<_> = http
        .routes
        .iter()
        .filter_map(|r| row(&r.handler, &r.method, &r.path, r.line, true))
        .collect();
    let calls: Vec<_> = http
        .calls
        .iter()
        .filter_map(|c| row(&c.caller, &c.method, &c.path, c.line, false))
        .collect();
    store.set_http(file, HttpSide::Route, &routes)?;
    store.set_http(file, HttpSide::Call, &calls)
}

/// A file's definitions turned into symbols with ids, plus the lookups pass 2 needs.
struct Prepared {
    symbols: Vec<Symbol>,
    module_idx: Option<usize>,
    chain_to_id: HashMap<String, SymbolId>,
    by_name: HashMap<String, Vec<SymbolId>>,
}

/// Turns definitions into `Symbol`s with ids, qualified names, and
/// container links — computing everything before writing anything, because
/// write order matters (see `persist_symbols`).
fn prepare_symbols(lang: Lang, module_path: &str, defs: &[Definition]) -> Prepared {
    let module_idx = defs.iter().position(|d| d.kind == SymbolKind::Module);
    let module_symbol_id = module_idx.map(|i| {
        symbol_id(
            lang.as_str(),
            module_path,
            "",
            &defs[i].name,
            defs[i].kind,
            None,
            None,
        )
    });

    let mut chain_to_id = HashMap::new();
    let mut by_name: HashMap<String, Vec<SymbolId>> = HashMap::new();
    let mut symbols = Vec::with_capacity(defs.len());

    for def in defs {
        let id = symbol_id(
            lang.as_str(),
            module_path,
            &def.container,
            &def.name,
            def.kind,
            def.arity,
            def.param_hash.as_deref(),
        );
        let is_module = def.kind == SymbolKind::Module;
        let own_chain = match (is_module, def.container.is_empty()) {
            (true, _) => String::new(),
            (false, true) => def.name.clone(),
            (false, false) => format!("{}.{}", def.container, def.name),
        };
        chain_to_id.insert(own_chain, id.clone());
        // A module is never a call target: `mod effects;` must not capture
        // `tracer.effects()` in the same file.
        if !is_module {
            by_name
                .entry(def.name.clone())
                .or_default()
                .push(id.clone());
        }

        let container = match (is_module, def.container.is_empty()) {
            (true, _) => None,
            (false, true) => module_symbol_id.clone(),
            (false, false) => chain_to_id.get(&def.container).cloned(),
        };
        let qualified = match (is_module, def.container.is_empty()) {
            (true, _) => module_path.to_string(),
            (false, true) => format!("{module_path}.{}", def.name),
            (false, false) => format!("{module_path}.{}.{}", def.container, def.name),
        };

        symbols.push(Symbol {
            id,
            name: def.name.clone(),
            qualified,
            module_path: module_path.to_string(),
            kind: def.kind,
            arity: def.arity,
            param_hash: def.param_hash.clone(),
            container,
            spans: vec![def.span.clone()],
            visibility: def.visibility,
            signature: def.signature.clone(),
            doc: def.doc.clone(),
            attrs: def.attrs.clone(),
            effects: def.effects.clone(),
        });
    }

    Prepared {
        symbols,
        module_idx,
        chain_to_id,
        by_name,
    }
}

/// Parents before children: every top-level symbol's `container` foreign
/// key points at the Module symbol, which extractors emit *last* — so the
/// Module row goes first, then the rest in extraction order (already
/// parent-before-child for nested bodies).
fn persist_symbols(store: &Store, prepared: &Prepared) -> Result<()> {
    if let Some(i) = prepared.module_idx {
        store.upsert_symbol(&prepared.symbols[i])?;
    }
    for (i, sym) in prepared.symbols.iter().enumerate() {
        if Some(i) != prepared.module_idx {
            store.upsert_symbol(sym)?;
        }
    }
    Ok(())
}

/// Resolves each import to a module and stores what name it binds in this file.
fn persist_import_bindings(
    store: &Store,
    lc: &LangContext,
    file: &str,
    module_path: &str,
    imports: &[RawImport],
) -> Result<()> {
    for raw in imports {
        let (resolved, confidence) = lc.resolver.resolve_module(raw, module_path, lc.project);
        let target = match resolved {
            Resolved::Module(m) | Resolved::External(m) => m,
            Resolved::Unresolved => continue, // e.g. malformed relative import past the repo root
        };
        for name in &raw.names {
            let (local_name, member) = if name.wildcard {
                (None, None)
            } else {
                let bound = name.alias.clone().unwrap_or_else(|| name.name.clone());
                (Some(bound), raw.from_import.then(|| name.name.clone()))
            };
            store.upsert_import_binding(&ImportBinding {
                file: file.to_string(),
                local_name,
                module: target.clone(),
                member,
                wildcard: name.wildcard,
                confidence,
            })?;
        }
    }
    Ok(())
}
