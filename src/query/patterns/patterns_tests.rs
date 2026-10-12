//! Tests for `query/patterns/`: each detector against small hand-built
//! symbol graphs (no parsing, no database).

use super::*;
use crate::graph::{EffectSet, Span, Visibility};

fn sym(id: &str, kind: SymbolKind, file: &str, container: Option<&str>) -> Symbol {
    Symbol {
        id: id.into(),
        name: id.into(),
        qualified: format!("m.{id}"),
        module_path: "m".into(),
        kind,
        arity: None,
        param_hash: None,
        container: container.map(Into::into),
        spans: vec![Span {
            file: file.into(),
            start_line: 1,
            start_col: 0,
            end_line: 2,
            end_col: 0,
        }],
        visibility: Visibility::Unknown,
        signature: None,
        doc: None,
        attrs: Vec::new(),
        effects: EffectSet::default(),
    }
}

fn fams(symbols: &[Symbol], edges: &[Edge], include_tests: bool) -> Vec<Pattern> {
    detect(symbols, edges, include_tests).families
}

fn with_module(mut s: Symbol, module: &str) -> Symbol {
    s.module_path = module.into();
    s
}

fn edge(src: &str, dst: &str, kind: EdgeKind, confidence: Confidence) -> Edge {
    Edge {
        src: src.into(),
        dst: dst.into(),
        kind,
        confidence,
        via: None,
    }
}

/// db-guard's real shape: a trait, five impls one-per-file in one dir, and
/// a factory calling each impl's `new`.
fn verifier_family(impls: &[&str]) -> (Vec<Symbol>, Vec<Edge>) {
    let mut symbols = vec![
        sym(
            "Verifier",
            SymbolKind::Interface,
            "src/verifier/mod.rs",
            None,
        ),
        sym(
            "verifier_for",
            SymbolKind::Function,
            "src/cli/verify.rs",
            None,
        ),
    ];
    let mut edges = Vec::new();
    for name in impls {
        let new = format!("{name}_new");
        symbols.push(sym(
            name,
            SymbolKind::Class,
            &format!("src/verifier/{name}.rs"),
            None,
        ));
        symbols.push(sym(
            &new,
            SymbolKind::Method,
            &format!("src/verifier/{name}.rs"),
            Some(name),
        ));
        edges.push(edge(
            name,
            "Verifier",
            EdgeKind::Implements,
            Confidence::Exact,
        ));
        edges.push(edge(
            "verifier_for",
            &new,
            EdgeKind::Calls,
            Confidence::Likely,
        ));
    }
    (symbols, edges)
}

#[test]
fn finds_strategy_family_with_its_factory_and_convention() {
    let (symbols, edges) = verifier_family(&["pg", "mysql", "mongo", "redis", "sqlite"]);
    let patterns = fams(&symbols, &edges, false);

    assert_eq!(patterns.len(), 1);
    let p = &patterns[0];
    assert_eq!(p.kind, PatternKind::Strategy);
    assert_eq!(p.base.name, "Verifier");
    assert_eq!(p.members.len(), 5);
    assert_eq!(
        p.convention,
        Some(Convention::FilePerMember("src/verifier".into()))
    );
    let factory = p.factory.as_ref().expect("factory");
    assert_eq!(factory.at.name, "verifier_for");
    assert_eq!(factory.arms, 5);
    assert!(factory.missing.is_empty());
    // Built on [likely] calls, so it must never be reported as exact.
    assert_eq!(factory.confidence, Confidence::Likely);
}

#[test]
fn names_a_member_the_factory_forgot() {
    let (mut symbols, mut edges) = verifier_family(&["pg", "mysql", "mongo", "redis"]);
    // A fifth impl that nothing constructs yet: the "forgot the arm" case.
    symbols.push(sym(
        "sqlite",
        SymbolKind::Class,
        "src/verifier/sqlite.rs",
        None,
    ));
    edges.push(edge(
        "sqlite",
        "Verifier",
        EdgeKind::Implements,
        Confidence::Exact,
    ));

    let factory = fams(&symbols, &edges, false)[0]
        .factory
        .clone()
        .expect("factory");
    assert_eq!(factory.arms, 4);
    assert_eq!(factory.missing, vec!["sqlite".to_string()]);
}

#[test]
fn recognises_one_module_folder_per_member() {
    // Idari's own shape: src/lang/<lang>/mod.rs, one extractor each.
    let mut symbols = vec![sym(
        "SyntaxExtractor",
        SymbolKind::Interface,
        "src/lang/mod.rs",
        None,
    )];
    let mut edges = Vec::new();
    for lang in ["go", "rust", "java"] {
        symbols.push(sym(
            lang,
            SymbolKind::Class,
            &format!("src/lang/{lang}/mod.rs"),
            None,
        ));
        edges.push(edge(
            lang,
            "SyntaxExtractor",
            EdgeKind::Implements,
            Confidence::Exact,
        ));
    }
    assert_eq!(
        fams(&symbols, &edges, false)[0].convention,
        Some(Convention::ModulePerMember("src/lang".into()))
    );
}

/// ai-cost-guard's shape: a Go interface nothing declares implementing,
/// three providers with matching methods, and `New` calling one
/// `NewXProvider` constructor per provider.
fn go_providers(extra_method_on_iface: bool) -> (Vec<Symbol>, Vec<Edge>) {
    let mut symbols = vec![
        sym("Provider", SymbolKind::Interface, "proxy/provider.go", None),
        sym(
            "Chat",
            SymbolKind::Method,
            "proxy/provider.go",
            Some("Provider"),
        ),
        sym(
            "Stream",
            SymbolKind::Method,
            "proxy/provider.go",
            Some("Provider"),
        ),
        sym("New", SymbolKind::Function, "proxy/handler.go", None),
    ];
    if extra_method_on_iface {
        symbols.push(sym(
            "Embed",
            SymbolKind::Method,
            "proxy/provider.go",
            Some("Provider"),
        ));
    }
    let mut edges = Vec::new();
    for p in ["anthropic", "gemini", "openai"] {
        let file = format!("proxy/{p}.go");
        let ctor = format!("New_{p}");
        symbols.push(sym(p, SymbolKind::Class, &file, None));
        // Go matching compares method *names*, so ids differ but names match.
        for method in ["Chat", "Stream"] {
            let mut m = sym(&format!("{p}_{method}"), SymbolKind::Method, &file, Some(p));
            m.name = method.into();
            symbols.push(m);
        }
        symbols.push(sym(&ctor, SymbolKind::Function, &file, None));
        edges.push(edge(&ctor, p, EdgeKind::Instantiates, Confidence::Exact));
        edges.push(edge("New", &ctor, EdgeKind::Calls, Confidence::Exact));
    }
    (symbols, edges)
}

#[test]
fn go_family_is_matched_by_method_set_and_marked_likely() {
    let (symbols, edges) = go_providers(false);
    let p = &fams(&symbols, &edges, false)[0];
    assert_eq!(p.base.name, "Provider");
    assert_eq!(p.members.len(), 3);
    assert_eq!(p.membership, Confidence::Likely);
    // Found through one hop: New -> New_<p> -> <p>.
    let factory = p.factory.as_ref().expect("factory via constructors");
    assert_eq!(factory.at.name, "New");
    assert_eq!(factory.arms, 3);
}

#[test]
fn a_type_missing_one_interface_method_is_not_a_member() {
    // The interface also requires Embed(), which no provider has.
    let (symbols, edges) = go_providers(true);
    assert!(fams(&symbols, &edges, false).is_empty());
}

#[test]
fn two_implementations_are_not_yet_a_family() {
    // Nothing ties them together: no chooser, no registry list.
    let (symbols, mut edges) = verifier_family(&["pg", "mysql"]);
    edges.retain(|e| e.kind == EdgeKind::Implements);
    assert!(fams(&symbols, &edges, false).is_empty());
}

#[test]
fn two_implementations_with_a_chooser_are_a_family() {
    // `verifier_for` builds both: a plugin point someone deliberately made.
    let (symbols, edges) = verifier_family(&["pg", "mysql"]);
    let found = fams(&symbols, &edges, false);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].factory.as_ref().map(|f| f.arms), Some(2));
}

#[test]
fn a_member_constructing_its_siblings_is_not_the_factory() {
    let (mut symbols, mut edges) = verifier_family(&["pg", "mysql", "mongo"]);
    // Drop the real factory; let one impl's method build the others.
    edges.retain(|e| e.src != "verifier_for");
    symbols.push(sym(
        "pg_helper",
        SymbolKind::Method,
        "src/verifier/pg.rs",
        Some("pg"),
    ));
    for other in ["mysql_new", "mongo_new", "pg_new"] {
        edges.push(edge("pg_helper", other, EdgeKind::Calls, Confidence::Exact));
    }
    let patterns = fams(&symbols, &edges, false);
    assert!(patterns[0].factory.is_none());
}

#[test]
fn test_fixtures_are_excluded_unless_asked_for() {
    let mut symbols = vec![sym("Base", SymbolKind::Class, "src/base.py", None)];
    let mut edges = Vec::new();
    for name in ["a", "b", "c"] {
        symbols.push(sym(
            name,
            SymbolKind::Class,
            &format!("tests/test_{name}.py"),
            None,
        ));
        edges.push(edge(name, "Base", EdgeKind::Extends, Confidence::Exact));
    }
    assert!(fams(&symbols, &edges, false).is_empty());
    let with_tests = fams(&symbols, &edges, true);
    assert_eq!(with_tests[0].kind, PatternKind::Hierarchy);
}

#[test]
fn a_list_of_the_base_is_reported_as_fan_out() {
    let (mut symbols, mut edges) = verifier_family(&["pg", "mysql", "mongo"]);
    symbols.push(sym(
        "run_all",
        SymbolKind::Function,
        "src/cli/verify.rs",
        None,
    ));
    edges.push(edge(
        "run_all",
        "Verifier",
        EdgeKind::Collects,
        Confidence::Exact,
    ));
    let p = &fams(&symbols, &edges, false)[0];
    assert_eq!(p.collected_by.len(), 1);
    assert_eq!(p.collected_by[0].name, "run_all");
}

/// Idari's own `main`: one `run` per module under `crate::commands`.
fn commands(names: &[&str], parent: &str) -> (Vec<Symbol>, Vec<Edge>) {
    let mut symbols = vec![sym("main", SymbolKind::Function, "src/main.rs", None)];
    let mut edges = Vec::new();
    for n in names {
        let id = format!("{n}_run");
        let mut run = with_module(
            sym(
                &id,
                SymbolKind::Function,
                &format!("src/commands/{n}.rs"),
                None,
            ),
            &format!("{parent}::{n}"),
        );
        run.name = "run".into();
        symbols.push(run);
        edges.push(edge("main", &id, EdgeKind::Calls, Confidence::Likely));
    }
    (symbols, edges)
}

#[test]
fn same_named_handlers_in_sibling_modules_are_dispatch() {
    let (symbols, edges) = commands(&["index", "map", "explain"], "crate::commands");
    let d = &detect(&symbols, &edges, false).dispatch;
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].at.name, "main");
    assert_eq!(d[0].via, DispatchVia::Calls);
    assert_eq!(d[0].handler.as_deref(), Some("run"));
    assert_eq!(d[0].parent.as_deref(), Some("crate::commands"));
    assert_eq!(d[0].confidence, Confidence::Likely);
}

#[test]
fn same_named_calls_without_a_shared_parent_are_not_dispatch() {
    let (mut symbols, edges) = commands(&["index", "map", "explain"], "crate::commands");
    // Move one handler somewhere unrelated: no single parent any more.
    symbols[3].module_path = "crate::other::explain".into();
    assert!(detect(&symbols, &edges, false).dispatch.is_empty());
}

#[test]
fn cleanup_hooks_mark_scoped_resources() {
    let mut drop = sym(
        "Guard_drop",
        SymbolKind::Method,
        "src/guard.rs",
        Some("Guard"),
    );
    drop.name = "drop".into();
    drop.attrs.push(crate::graph::Attr {
        name: "impl Drop".into(),
        type_only: false,
    });
    let mut plain_drop = sym(
        "Other_drop",
        SymbolKind::Method,
        "src/other.rs",
        Some("Other"),
    );
    plain_drop.name = "drop".into(); // an inherent fn named drop: not RAII
    let mut enter = sym("Tx_enter", SymbolKind::Method, "db/tx.py", Some("Tx"));
    enter.name = "__enter__".into();
    let mut exit = sym("Tx_exit", SymbolKind::Method, "db/tx.py", Some("Tx"));
    exit.name = "__exit__".into();
    let symbols = vec![
        sym("Guard", SymbolKind::Class, "src/guard.rs", None),
        sym("Other", SymbolKind::Class, "src/other.rs", None),
        sym("Tx", SymbolKind::Class, "db/tx.py", None),
        drop,
        plain_drop,
        enter,
        exit,
    ];
    let found: Vec<(String, &str)> = detect(&symbols, &[], false)
        .resources
        .into_iter()
        .map(|r| (r.at.name, r.hook))
        .collect();
    assert_eq!(
        found,
        [
            ("Guard".to_string(), "impl Drop"),
            ("Tx".to_string(), "__enter__/__exit__")
        ]
    );
}

#[test]
fn a_table_of_functions_is_dispatch_by_key() {
    // COMMANDS = {"index": index.run, "map": map.run, "serve": serve.run}
    let (mut symbols, calls) = commands(&["index", "map", "serve"], "cli.commands");
    symbols.push(sym("COMMANDS", SymbolKind::Const, "cli/main.py", None));
    let edges: Vec<Edge> = calls
        .iter()
        .map(|e| edge("COMMANDS", &e.dst, EdgeKind::Registers, Confidence::Exact))
        .collect();
    let d = &detect(&symbols, &edges, false).dispatch;
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].via, DispatchVia::Table);
    assert_eq!(d[0].at.name, "COMMANDS");
    assert_eq!(d[0].handler.as_deref(), Some("run"));
    assert_eq!(d[0].parent.as_deref(), Some("cli.commands"));
}

#[test]
fn a_table_of_data_is_not_dispatch() {
    // `{ host, port, user }`: entries resolve to consts, not functions.
    let mut symbols = vec![sym("CONFIG", SymbolKind::Const, "app.ts", None)];
    let mut edges = Vec::new();
    for field in ["host", "port", "user"] {
        symbols.push(sym(field, SymbolKind::Const, "app.ts", None));
        edges.push(edge(
            "CONFIG",
            field,
            EdgeKind::Registers,
            Confidence::Exact,
        ));
    }
    assert!(detect(&symbols, &edges, false).dispatch.is_empty());
}
