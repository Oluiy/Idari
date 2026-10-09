//! The resolution tiers (ARCHITECTURE.md §6), strongest evidence first.
//! A bare `f()`: file scope → import → path → wildcard → project-wide name.
//! A qualified `x.f()` names where it goes, so: import → path → type member
//! (`Type.f()`) → file scope (trusted only on `self`/`this`) → wildcard;
//! never a project-wide name match. Each tier returns candidate ids plus how
//! confident it is. Name-only tiers skip what the file can't see
//! (`Visible`).

use anyhow::Result;

use crate::graph::{Confidence, GraphStore, Symbol, SymbolId, SymbolKind};
use crate::lang::{self, ProjectContext, RawImport, RawRef, Resolved};
use crate::store::Store;

use super::extract::{FileWork, LangContext};

/// What a tier found: the matching symbol ids, and how sure it is.
type Candidates = (Vec<SymbolId>, Confidence);

/// Can the file being resolved use this symbol? (`ImportResolver::can_see`:
/// a C# file only sees its own and referenced projects.) Applied by the
/// tiers that match by name alone, so a type of the same name in another
/// service is never a candidate.
pub(super) type Visible<'a> = &'a dyn Fn(&Symbol) -> bool;

/// "Nothing found", as a tier result.
const NONE: fn() -> Candidates = || (vec![], Confidence::Guess);

/// How far a re-export chain is followed — a cap, not a cycle detector,
/// but sufficient: real chains are one or two hops, and a cyclic one
/// degrades to "not found" instead of hanging.
const REEXPORT_DEPTH: u8 = 3;

/// A qualified call (`x.foo()`) can never be `Exact`: without knowing
/// `x`'s type, which `foo` it reaches is inferred, not read.
fn cap_multi(conf: Confidence, multi: bool) -> Confidence {
    if multi && conf == Confidence::Exact {
        Confidence::Likely
    } else {
        conf
    }
}

/// The shared "zero / one / many matches" rule: one match earns
/// `on_single`, several are all `Guess`.
fn from_symbols(found: Vec<Symbol>, on_single: Confidence) -> Candidates {
    match found.len() {
        0 => NONE(),
        1 => (vec![found[0].id.clone()], on_single),
        _ => (found.into_iter().map(|s| s.id).collect(), Confidence::Guess),
    }
}

/// Receiver names that mean "the enclosing type itself". Go's receiver
/// variable (`s` in `func (s *Store)`) is rewritten to `self` by the Go
/// extractor, so it lands here too.
const SELF_RECEIVERS: &[&str] = &["self", "Self", "this"];

/// Method names so common across libraries that a match on the name alone,
/// with the receiver's type unknown, is noise rather than evidence:
/// `rows.Close()` is a database cursor, not the project's own `Store.Close`.
#[rustfmt::skip]
pub(super) const COMMON_METHOD_NAMES: &[&str] = &[
    "Close", "close", "Get", "get", "Set", "set", "Read", "read", "Write", "write", "String",
    "Error", "Len", "len", "Next", "next", "Scan", "Err", "Open", "open", "Start", "start",
    "Stop", "stop", "Run", "run", "Do", "Add", "add", "Delete", "delete", "Update", "update",
    "Send", "send", "Exec", "Query", "Wait", "Lock", "Unlock", "Reset", "reset", "Flush",
    "Init", "init", "New", "new", "Load", "load", "Save", "save", "Parse", "parse", "Apply",
    "apply", "Handle", "handle", "Call", "call", "Push", "push", "Pop", "pop", "Map", "map",
    "Filter", "filter", "Find", "find", "Has", "has", "Contains", "contains", "Clone", "clone",
    "Equals", "equals", "ToString", "toString", "to_string", "Keys", "Values", "Items",
];

/// Tier 1 — file scope: a flat bare-name lookup across this file's own
/// definitions. Not true lexical scoping (a local shadowing an outer name
/// isn't distinguished) — a documented simplification.
///
/// For a qualified call it only knows the *name*, not the receiver, so it's
/// trusted (`Likely`) only for `self.foo()` / `this.foo()` (the receiver is
/// the enclosing type). `rows.Close()` matching this file's `Store.Close`
/// is a coincidence of names: tagged `Guess`, or dropped for common names.
pub(super) fn tier_file_scope(fw: &FileWork, chain: &[String]) -> Candidates {
    let (Some(head), Some(last)) = (chain.first(), chain.last()) else {
        return NONE();
    };
    let multi = chain.len() > 1;
    let on_self = chain.len() == 2 && SELF_RECEIVERS.contains(&head.as_str());
    if multi && !on_self && COMMON_METHOD_NAMES.contains(&last.as_str()) {
        return NONE();
    }
    match fw.by_name.get(last) {
        Some(ids) if ids.len() == 1 && (!multi || on_self) => {
            (ids.clone(), cap_multi(Confidence::Exact, multi))
        }
        Some(ids) if !ids.is_empty() => (ids.clone(), Confidence::Guess),
        _ => NONE(),
    }
}

/// Tier 2 — the name this file actually imported. `head` is looked up as a
/// local binding; `from x import y` chases re-exports.
pub(super) fn tier_imported(
    store: &Store,
    ctx: &ProjectContext,
    file: &str,
    chain: &[String],
) -> Result<Candidates> {
    let (Some(head), Some(last)) = (chain.first(), chain.last()) else {
        return Ok(NONE());
    };
    let multi = chain.len() > 1;
    let Some(binding) = store.find_import_binding(file, head)? else {
        return Ok(NONE());
    };
    // `commands::index::run()` with `commands` bound to a module: step
    // through `index` too, rather than looking `run` up in `commands`.
    let middle = chain.get(1..chain.len().saturating_sub(1)).unwrap_or(&[]);
    let (module, name) = match &binding.member {
        None if !middle.is_empty() => {
            let nested = middle
                .iter()
                .try_fold(binding.module.clone(), |m, seg| submodule(ctx, &m, seg));
            match nested {
                Some(m) => (m, last.to_string()),
                None => (binding.module.clone(), last.to_string()),
            }
        }
        // `use crate::notifier;` then `notifier::from_config()` (or Python's
        // `from pkg import sub` then `sub.f()`): the imported member is
        // itself a module, so `last` is looked up inside it. Without this
        // the lookup stops at the module symbol and the call never lands.
        Some(member) if multi => match submodule(ctx, &binding.module, member) {
            Some(sub) => (sub, last.to_string()),
            None => (binding.module.clone(), member.clone()),
        },
        Some(member) => (binding.module.clone(), member.clone()), // `from x import y`
        None => (binding.module.clone(), last.to_string()),       // `import x` -> x.<last>
    };
    let mut found = resolve_name_in_module(store, ctx, &module, &name, REEXPORT_DEPTH)?;
    // Java/C# constructors share their class's name: `Money` finds the class
    // and its constructor `Money.Money`. The class is what was named.
    if found.len() > 1 {
        let ids: Vec<String> = found.iter().map(|s| s.id.clone()).collect();
        found.retain(|s| !s.container.as_ref().is_some_and(|c| ids.contains(c)));
    }
    // `Lang::from_extension()` with `Lang` imported: `name` resolved to the
    // *type*, but the call is to its method. Land on the method when the
    // type has one by that name; otherwise (a derived `default()`, a
    // constructor Idari can't see) keep the type, which is still true.
    if chain.len() == 2 && binding.member.is_some() {
        if let [ty] = found.as_slice() {
            if matches!(
                ty.kind,
                SymbolKind::Class | SymbolKind::Enum | SymbolKind::Interface
            ) {
                let methods: Vec<Symbol> = store
                    .find_by_name(last)?
                    .into_iter()
                    .filter(|m| m.container.as_deref() == Some(ty.id.as_str()))
                    .collect();
                if !methods.is_empty() {
                    found = methods;
                }
            }
        }
    }
    Ok(from_symbols(found, cap_multi(binding.confidence, multi)))
}

/// `parent` + `member` as an indexed module path, if there is one. Each
/// language joins module paths differently (`a::b`, `a.b`, Go's `a/b`);
/// module paths are unique strings, so trying all three can't cross wires.
fn submodule(ctx: &ProjectContext, parent: &str, member: &str) -> Option<String> {
    ["::", ".", "/"]
        .iter()
        .map(|sep| format!("{parent}{sep}{member}"))
        .find(|path| ctx.modules.contains_key(path))
}

/// Tier 2b — a call written with its full module path and no import:
/// Rust's `crate::notifier::from_config()` / `super::util::f()`, Java's
/// `com.acme.Util.run()`. The prefix is handed to the language's own
/// `ImportResolver` exactly as if it were an import path, so every rooting
/// rule it knows (`crate::`, `self::`, `super::`, child modules, packages)
/// applies with no new per-language code.
///
/// Unlike `x.foo()`, the prefix here names a module the resolver *found*,
/// not an object of unknown type, so the resolver's own confidence stands
/// rather than being capped the way `cap_multi` caps method calls.
pub(super) fn tier_qualified_path(
    store: &Store,
    lc: &LangContext,
    file: &str,
    r: &RawRef,
) -> Result<Candidates> {
    let Some((last, prefix)) = r.chain.split_last().filter(|(_, p)| !p.is_empty()) else {
        return Ok(NONE());
    };
    let sep = lang::conventions::path_separator(lc.lang);
    let raw = RawImport {
        module: prefix.join(sep),
        relative_level: 0,
        from_import: false,
        names: Vec::new(),
        type_only: false,
        span: r.span.clone(),
        container: r.container.clone(),
    };
    let from_module = lang::module_path_for(lc.lang, file);
    let (Resolved::Module(module), confidence) =
        lc.resolver.resolve_module(&raw, &from_module, lc.project)
    else {
        return Ok(NONE());
    };
    let found = resolve_name_in_module(store, lc.project, &module, last, REEXPORT_DEPTH)?;
    Ok(from_symbols(found, confidence))
}

/// Tier 3 — `from x import *` / C#'s `using X;`: each wildcard source's
/// public surface. Never `Exact`, even for one hit (without each module's
/// exact export set, it's a name match); one hit is `Likely`, several
/// `Guess`.
pub(super) fn tier_wildcard(
    store: &Store,
    ctx: &ProjectContext,
    file: &str,
    last: &str,
    visible: Visible,
) -> Result<Candidates> {
    let mut found = Vec::new();
    for w in store.wildcard_imports_of(file)? {
        let hits = resolve_name_in_module(store, ctx, &w.module, last, REEXPORT_DEPTH)?;
        found.extend(hits.into_iter().filter(|s| visible(s)));
    }
    let candidates: Vec<SymbolId> = without_constructors(found)
        .into_iter()
        .map(|s| s.id)
        .collect();
    // One match across everything imported (`using Svc.Domain;` and a
    // `Svc.Domain.Invoice`) is evidence; several are a guess among them.
    let confidence = if candidates.len() == 1 {
        Confidence::Likely
    } else {
        Confidence::Guess
    };
    Ok((candidates, confidence))
}

/// Tier 2c — `Type.member()`: a static call (`Guard.Check()`), or a call
/// through a receiver whose declared type the extractor substituted in
/// (C#'s `_service.Run()` -> `IService.Run()`, `lang::csharp::receivers`).
/// Finds visible types by that name, then their member of that name. One
/// type: `Likely` (the type is matched by name, not by a compiler); more:
/// `Guess`.
pub(super) fn tier_type_member(
    store: &Store,
    chain: &[String],
    visible: Visible,
) -> Result<Candidates> {
    let [ty, member] = chain else {
        return Ok(NONE());
    };
    let types: Vec<Symbol> = store
        .find_by_name(ty)?
        .into_iter()
        .filter(|s| {
            matches!(
                s.kind,
                SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum
            ) && visible(s)
        })
        .collect();
    if types.is_empty() {
        return Ok(NONE());
    }
    let members: Vec<SymbolId> = store
        .find_by_name(member)?
        .into_iter()
        .filter(|m| {
            types
                .iter()
                .any(|t| m.container.as_deref() == Some(t.id.as_str()))
        })
        .map(|m| m.id)
        .collect();
    let confidence = if types.len() == 1 {
        Confidence::Likely
    } else {
        Confidence::Guess
    };
    Ok((members, confidence))
}

/// Tier 4 (last resort) — a project-wide bare-name search with no import
/// to justify it; a unique hit is only `Likely`.
///
/// Deliberately does *not* fire for a qualified call. By the time `x.foo()`
/// gets here, every earlier tier has failed to say what `x` is — a local, a
/// parameter, a value of some type Idari can't see — so matching anything
/// named `foo` is coincidence, not evidence (a real dogfooding run matched
/// `candidates.is_empty()` on a local `Vec` to an unrelated struct's
/// `is_empty`, five times in one function). An unqualified `foo()` must
/// resolve to something in scope, so a name match there is real evidence.
pub(super) fn tier_project_wide(
    store: &Store,
    last: &str,
    multi: bool,
    visible: Visible,
) -> Result<Candidates> {
    if multi {
        return Ok(NONE());
    }
    let found = store
        .find_by_name(last)?
        .into_iter()
        .filter(|s| visible(s))
        .collect();
    Ok(from_symbols(
        without_constructors(found),
        Confidence::Likely,
    ))
}

/// `new Invoice()` matches both the type `Invoice` and its constructor
/// (a method named `Invoice` inside it): one thing, not two candidates. The
/// constructor is dropped when its type is also a candidate.
fn without_constructors(found: Vec<Symbol>) -> Vec<Symbol> {
    let types: Vec<String> = found
        .iter()
        .filter(|s| s.kind == SymbolKind::Class)
        .map(|s| s.id.clone())
        .collect();
    found
        .into_iter()
        .filter(|s| {
            !(s.kind == SymbolKind::Method
                && s.container.as_ref().is_some_and(|c| types.contains(c)))
        })
        .collect()
}

/// Resolves `name` within `module`, following re-export chains (Python's
/// `__init__.py`, JS barrel files, Rust `pub use`) up to `depth` hops.
fn resolve_name_in_module(
    store: &Store,
    ctx: &ProjectContext,
    module: &str,
    name: &str,
    depth: u8,
) -> Result<Vec<Symbol>> {
    if depth == 0 {
        return Ok(vec![]);
    }
    let key = (module.to_string(), name.to_string());
    if let Some(hit) = ctx.lookups.borrow().get(&key) {
        return Ok(hit.clone());
    }
    let found = lookup_uncached(store, ctx, module, name, depth)?;
    ctx.lookups.borrow_mut().insert(key, found.clone());
    Ok(found)
}

/// `resolve_name_in_module` without the cache: the module's own symbol of
/// that name, else (where imports re-export) the chase through its imports.
fn lookup_uncached(
    store: &Store,
    ctx: &ProjectContext,
    module: &str,
    name: &str,
    depth: u8,
) -> Result<Vec<Symbol>> {
    let direct = store.symbols_named_in_module(module, name)?;
    if !direct.is_empty() || !ctx.imports_reexport {
        return Ok(direct);
    }
    let Some(file) = ctx.modules.get(module) else {
        return Ok(vec![]);
    };

    if let Some(binding) = store.find_import_binding(file, name)? {
        let member = binding.member.unwrap_or_else(|| name.to_string());
        let found = resolve_name_in_module(store, ctx, &binding.module, &member, depth - 1)?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    for w in store.wildcard_imports_of(file)? {
        let found = resolve_name_in_module(store, ctx, &w.module, name, depth - 1)?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(vec![])
}
