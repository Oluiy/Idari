//! Regression tests against `testdata/ts-esm`, a small TypeScript project
//! reproducing each construct a real-repo run (aggregator) got wrong. Each
//! test pins the answer checked by hand against that repo's source:
//! - `import "./fsWrite.js"` resolving to `fsWrite.ts` (NodeNext ESM)
//! - functions used as values (`appliesTo: servesHttp`) counting as uses
//! - locals inside object methods and callbacks not becoming symbols
//! - `spawn` via `import { spawn } from "node:child_process"` as an effect
//! - typed object literals forming a family, and a table of rows

use std::path::PathBuf;

use crate::graph::{Confidence, EdgeKind, GraphStore};
use crate::query::{explain, map, patterns};
use crate::scan;
use crate::store::Store;

use super::index_changed_files;

fn indexed() -> (Store, PathBuf) {
    indexed_fixture("ts-esm")
}

fn indexed_fixture(name: &str) -> (Store, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("testdata")
        .join(name)
        .canonicalize()
        .expect("fixture exists");
    let store = Store::open_in_memory().expect("store");
    let outcome = scan::scan(&root, &store, true).expect("scan");
    index_changed_files(&store, &root, &outcome.changed).expect("index");
    (store, root)
}

fn one(store: &Store, name: &str) -> crate::graph::Symbol {
    let mut found = store.find_by_name(name).expect("lookup");
    assert_eq!(found.len(), 1, "exactly one `{name}`");
    found.remove(0)
}

#[test]
fn js_extension_imports_resolve_exactly() {
    let (store, _) = indexed();
    let callers = store.callers(&one(&store, "writeFile").id).unwrap();
    let from_main = callers
        .iter()
        .find(|(e, s)| s.name == "main" && e.kind == EdgeKind::Calls)
        .expect("main calls writeFile through `./util/fsWrite.js`");
    assert_eq!(from_main.0.confidence, Confidence::Exact);
}

#[test]
fn a_function_used_as_a_value_is_not_dead() {
    let (store, root) = indexed();
    let uses = store.callers(&one(&store, "servesHttp").id).unwrap();
    assert!(uses.iter().any(|(e, _)| e.kind == EdgeKind::References));

    let result = map::build_map(&store, &root, false).unwrap();
    let dead: Vec<&str> = result.dead.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(dead, ["ensureDir"], "only the genuinely unused function");
}

#[test]
fn locals_in_methods_and_callbacks_are_not_symbols() {
    let (store, _) = indexed();
    for local in ["i", "lines", "stdout"] {
        assert!(
            store.find_by_name(local).unwrap().is_empty(),
            "`{local}` is a local, not a top-level symbol"
        );
    }
    // And so runCargo's own `stdout` can't be matched to another file's.
    let callees = store.callees(&one(&store, "runCargo").id).unwrap();
    assert!(callees.is_empty(), "{callees:?}");
}

#[test]
fn named_imports_from_node_builtins_are_effects() {
    let (store, _) = indexed();
    assert!(one(&store, "runCargo").effects.process);
    assert!(one(&store, "writeFile").effects.io);
}

#[test]
fn effects_are_traced_through_helpers() {
    use crate::query::effects::{traced_effects, EffectSource};
    let (store, _) = indexed();
    let effects = traced_effects(&store, &one(&store, "saveProgress")).unwrap();
    assert_eq!(
        effects,
        [EffectSource {
            effect: "file I/O",
            via: Some("src/util/fsWrite.writeFile".into()),
        }]
    );
}

#[test]
fn a_family_recipe_names_its_registry() {
    let (store, _) = indexed();
    let found = patterns::detect_in_store(&store, false).unwrap();
    let checker = found
        .families
        .iter()
        .find(|p| p.base.name == "Checker")
        .expect("Checker family");
    assert_eq!(
        checker.registered_in.as_ref().map(|r| r.name.as_str()),
        Some("ALL_CHECKERS")
    );
}

#[test]
fn typed_objects_and_row_tables_are_patterns() {
    let (store, _) = indexed();
    let found = patterns::detect_in_store(&store, false).unwrap();

    let checker = found
        .families
        .iter()
        .find(|p| p.base.name == "Checker")
        .expect("Checker family");
    let mut members: Vec<&str> = checker.members.iter().map(|m| m.name.as_str()).collect();
    members.sort();
    assert_eq!(members, ["nodeChecker", "rustChecker"]);
    assert_eq!(
        checker.factory.as_ref().map(|f| f.at.name.as_str()),
        Some("CHECKERS")
    );

    let rules = found
        .tables
        .iter()
        .find(|t| t.of.name == "RuleDefinition")
        .expect("RuleDefinition table");
    assert_eq!(rules.entries, 3);
    assert!(rules.hooks.iter().any(|h| h.name == "servesHttp"));
}

/// `testdata/go-dead`: the five ways a real Go repo's live code was listed
/// as dead (interface calls, field calls, chained calls, declaration-only
/// types, functions as values). Only the genuinely unused one may remain.
#[test]
fn go_dead_code_lists_only_the_genuinely_unused() {
    let (store, root) = indexed_fixture("go-dead");
    let result = map::build_map(&store, &root, false).unwrap();
    let dead: Vec<&str> = result.dead.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(dead, ["unused"]);
}

/// `rows.Close()` inside `Store.Recent` closes a database cursor. With the
/// receiver untyped, a name match to the project's `Store.Close` is a
/// coincidence and must not become an edge (it once did, as `[likely]`).
#[test]
fn a_common_method_name_on_an_untyped_receiver_is_not_linked() {
    let (store, _) = indexed_fixture("go-dead");
    let callees = store.callees(&one(&store, "Recent").id).unwrap();
    assert!(
        !callees.iter().any(|(_, s)| s.name == "Close"),
        "{callees:?}"
    );
}

/// Calls through a field (`h.Store.TopExpensive()`) and an interface
/// (`h.Cache.Set()`) show up as callers in `explain`, attributed honestly.
#[test]
fn explain_shows_callers_through_untyped_receivers() {
    let (store, _) = indexed_fixture("go-dead");
    let callers_of = |name: &str| -> Vec<(String, String)> {
        let result = crate::query::explain(&store, name).unwrap();
        result
            .matches
            .iter()
            .flat_map(|m| {
                m.callers
                    .iter()
                    .map(|(_, s)| (m.symbol.qualified.clone(), s.name.clone()))
            })
            .collect()
    };
    assert!(callers_of("TopExpensive").iter().any(|(_, c)| c == "Serve"));
    // `Set` is a common name, but every `Set` belongs to the Cache family,
    // so the call is attributed via the interface to each implementation.
    let set = callers_of("Set");
    for owner in ["app.Cache.Set", "app.memCache.Set", "app.redisCache.Set"] {
        assert!(
            set.iter().any(|(q, c)| q == owner && c == "Serve"),
            "{owner}: {set:?}"
        );
    }
}

/// `testdata/patterns-go`: one small, real-shaped example of each
/// newer pattern (see each file's header comment for what it shows).
#[test]
fn creational_structural_and_behavioural_patterns_are_found() {
    let (store, _) = indexed_fixture("patterns-go");
    let p = patterns::detect_in_store(&store, false).unwrap();

    let singleton = p.singletons.iter().find(|s| s.class.name == "Config");
    assert_eq!(singleton.map(|s| s.instance.name.as_str()), Some("Default"));
    let lazy = p.singletons.iter().find(|s| s.class.name == "Pool");
    assert_eq!(
        lazy.map(|s| (s.instance.name.as_str(), s.lazy)),
        Some(("Shared", true))
    );

    let builder = p
        .builders
        .iter()
        .find(|b| b.at.name == "Query")
        .expect("builder");
    assert_eq!(builder.chainable, ["Limit", "Where"]);
    assert_eq!(builder.finishers, ["SQL"]);
    assert_eq!(
        builder.created_by.as_ref().map(|c| c.name.as_str()),
        Some("From")
    );

    let adapter = p
        .adapters
        .iter()
        .find(|a| a.at.name == "SlackAdapter")
        .expect("adapter");
    assert_eq!(
        (adapter.target.name.as_str(), adapter.adaptee_field.as_str()),
        ("Sender", "client")
    );

    let facade = p
        .facades
        .iter()
        .find(|f| f.at.name == "Service")
        .expect("facade");
    assert_eq!(facade.subsystems, ["billing", "inventory", "shipping"]);
    let clients: Vec<&str> = facade.clients.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(clients, ["HandleCheckout", "Run"]);

    let observer = p
        .observers
        .iter()
        .find(|o| o.subject.name == "Bus")
        .expect("observer");
    assert_eq!(
        (
            observer.listener.as_ref().map_or("", |l| l.name.as_str()),
            observer.subscribe.name.as_str(),
            observer.notify.name.as_str()
        ),
        ("Listener", "Subscribe", "Publish")
    );
}

/// `testdata/patterns-py`: patterns in untyped Python, found from what the
/// bodies do rather than from type hints.
#[test]
fn untyped_python_observer_and_lazy_singleton_are_found() {
    let (store, _) = indexed_fixture("patterns-py");
    let p = patterns::detect_in_store(&store, false).unwrap();

    let lazy = p.singletons.iter().find(|s| s.class.name == "Registry");
    assert_eq!(
        lazy.map(|s| (s.instance.name.as_str(), s.lazy)),
        Some(("get_instance", true))
    );

    let observer = p
        .observers
        .iter()
        .find(|o| o.subject.name == "Emitter")
        .expect("observer");
    assert!(observer.listener.is_none());
    assert_eq!(
        (
            observer.list_field.as_deref(),
            observer.subscribe.name.as_str(),
            observer.notify.name.as_str()
        ),
        (Some("handlers"), "on", "emit")
    );
}

/// `testdata/dotnet-multi`: the cases a real multi-service .NET repo got
/// wrong (see its README). Each answer here was checked by hand.
#[test]
fn dotnet_projects_injected_fields_properties_and_generated_code() {
    use crate::graph::SymbolKind;
    let (store, root) = indexed_fixture("dotnet-multi");

    // EF migrations are generated: never indexed.
    assert!(store.find_by_name("Down").unwrap().is_empty());
    // A property is a property, not a constant.
    assert_eq!(one(&store, "Total").kind, SymbolKind::Property);

    // Two services each define `IEntity`: each keeps only its own types, and
    // Billing's (data-only, nothing swaps between them) is a shared
    // interface, not a Strategy.
    let p = patterns::detect_in_store(&store, false).unwrap();
    let families: Vec<(&str, usize, patterns::PatternKind)> = p
        .families
        .iter()
        .map(|f| (f.base.name.as_str(), f.members.len(), f.kind))
        .collect();
    assert_eq!(
        families,
        [("IEntity", 3, patterns::PatternKind::SharedInterface)]
    );

    // `_payments.Balance()` and `Enqueue<IPaymentService>(p => p.Balance())`
    // reach Billing's PaymentService through its interface; Tax's
    // same-named class is a different service and gets nothing.
    let result = crate::query::explain(&store, "Balance").unwrap();
    for m in &result.matches {
        let callers: Vec<&str> = m.callers.iter().map(|(_, s)| s.name.as_str()).collect();
        if m.symbol.qualified.contains("Tax") {
            assert!(callers.is_empty(), "{}: {callers:?}", m.symbol.qualified);
        } else {
            assert!(
                callers.contains(&"Settle"),
                "{}: {callers:?}",
                m.symbol.qualified
            );
        }
    }

    // Framework-called code isn't dead: DI-registered middleware and hosted
    // services, constructors, `Main`.
    let dead: Vec<String> = map::build_map(&store, &root, false)
        .unwrap()
        .dead
        .iter()
        .map(|s| s.name.clone())
        .collect();
    for alive in [
        "Invoke",
        "ExecuteAsync",
        "ErrorMiddleware",
        "Main",
        "InvoiceController",
    ] {
        assert!(!dead.contains(&alive.to_string()), "{alive} in {dead:?}");
    }

    // The tour starts at the endpoint and follows it into the service.
    let tour = crate::query::tour::build(&store, false).unwrap();
    let settle = tour
        .services
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.entries)
        .find(|e| e.name == "Settle")
        .expect("Settle endpoint");
    assert_eq!(settle.trigger, "HttpPost");
    assert_eq!(settle.reaches, ["InvoiceService.Settle"]);
    assert!(settle.effects.contains(&"database"), "{:?}", settle.effects);
}

/// The same code indexed from the repo root and from a subfolder must give
/// the same answers. C# modules were once named after the folder path, so
/// from the root `backend/Svc/...` never matched `using Svc...;` and every
/// `using` silently resolved to nothing; from `backend/` they happened to.
#[test]
fn csharp_resolves_the_same_from_the_root_and_a_subfolder() {
    let resolved = |fixture: &str| -> Vec<(String, String, Confidence)> {
        let (store, _) = indexed_fixture(fixture);
        let preview = store.find_by_name("Preview").unwrap().remove(0);
        let mut out: Vec<(String, String, Confidence)> = store
            .callees(&preview.id)
            .unwrap()
            .into_iter()
            .map(|(e, s)| (preview.qualified.clone(), s.qualified, e.confidence))
            .collect();
        let balance = crate::query::explain(&store, "Balance").unwrap();
        for m in balance
            .matches
            .iter()
            .filter(|m| m.symbol.qualified.starts_with("Billing"))
        {
            out.extend(m.callers.iter().map(|(e, s)| {
                (
                    m.symbol.qualified.clone(),
                    s.qualified.clone(),
                    e.confidence,
                )
            }));
        }
        out.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        out
    };
    let from_root = resolved("dotnet-multi");
    let from_sub = resolved("dotnet-multi/Billing");
    assert_eq!(from_root, from_sub);
    // Names come from the namespace, and `using` found the type.
    assert!(
        from_root.contains(&(
            "Billing.Api.Controllers.InvoiceController.Preview".into(),
            "Billing.Domain.Services.InvoiceService".into(),
            Confidence::Likely
        )),
        "{from_root:?}"
    );
}

/// `testdata/http-link`: a JS frontend calling a C# controller and a
/// FastAPI router, plus one call to a route that doesn't exist.
#[test]
fn frontend_calls_link_to_backend_routes() {
    let (store, _) = indexed_fixture("http-link");
    let report = crate::query::http::report(&store).expect("report");
    let mut pairs: Vec<(String, String, Confidence)> = report
        .links
        .iter()
        .map(|l| (l.call.name.clone(), l.route.name.clone(), l.confidence))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let short = |q: &str| q.rsplit(['.', ':', '/']).next().unwrap_or(q).to_string();
    let got: Vec<_> = pairs
        .iter()
        .map(|(c, r, k)| (short(c), short(r), *k))
        .collect();
    assert_eq!(
        got,
        vec![
            ("loadSales".into(), "List".into(), Confidence::Likely),
            // Registered in routes.go, defined in handlers.go.
            ("logout".into(), "Logout".into(), Confidence::Likely),
            (
                "openReport".into(),
                "read_report".into(),
                Confidence::Likely
            ),
            ("saveSale".into(), "Create".into(), Confidence::Likely),
            ("showSale".into(), "Get".into(), Confidence::Likely),
        ],
        "{pairs:?}"
    );
    let unmatched: Vec<_> = report.unmatched.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(unmatched, vec!["/api/refunds"]);
}

/// Names of the symbols calling `name` (which must be unique), sorted.
fn caller_names(store: &Store, name: &str) -> Vec<String> {
    let mut names: Vec<String> = store
        .callers(&one(store, name).id)
        .unwrap()
        .into_iter()
        .map(|(_, s)| s.name)
        .collect();
    names.sort();
    names
}

/// `testdata/java-shop`: a Spring-style service calling through an
/// injected interface field, a static helper through an import, and one
/// genuinely unused method.
#[test]
fn java_calls_resolve_through_fields_and_static_imports() {
    let (store, root) = indexed_fixture("java-shop");
    // `orders.place()`: `orders` is a field typed `OrderService`.
    assert_eq!(caller_names(&store, "place"), ["create"]);
    // `Money.isPositive()` with `com.shop.util.Money` imported: the method,
    // not the class or its same-named constructor.
    assert_eq!(caller_names(&store, "isPositive"), ["charge"]);
    // `gateway.charge()`: `gateway` is a `PaymentGateway` field.
    let callees: Vec<String> = store
        .callees(&one(&store, "place").id)
        .unwrap()
        .into_iter()
        .map(|(_, s)| s.qualified)
        .collect();
    assert_eq!(callees, ["com.shop.payments.PaymentGateway.charge"]);
    let result = map::build_map(&store, &root, false).unwrap();
    let dead: Vec<&str> = result.dead.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(dead, ["unusedFormat"]);
}

/// `testdata/rust-crate`: calls through `use crate::…` imports and a
/// module path, a trait implemented in a submodule, one unused function.
#[test]
fn rust_calls_resolve_through_crate_paths() {
    let (store, root) = indexed_fixture("rust-crate");
    assert_eq!(caller_names(&store, "shout"), ["main"]); // `util::shout(...)`
    assert_eq!(caller_names(&store, "new"), ["main"]); // `Email::new(...)`
                                                       // Only `Email::new`: `text.trim()` inside `util::trim` is `str::trim`,
                                                       // and a free function is never called through a receiver in Rust.
    let trim_callers = explain(&store, "trim").unwrap().matches.remove(0).callers;
    let names: Vec<&str> = trim_callers.iter().map(|(_, s)| s.name.as_str()).collect();
    assert_eq!(names, ["new"]);
    let result = map::build_map(&store, &root, false).unwrap();
    let dead: Vec<&str> = result.dead.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(dead, ["never_called"]);
}
