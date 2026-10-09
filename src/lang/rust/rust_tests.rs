//! Tests for `lang/rust/mod.rs`.

use super::{module_path_for, RustExtractor};
use crate::graph::EdgeKind;
use crate::lang::SyntaxExtractor;

const FACTORY: &str = "
        mod console;
        fn build(k: u8) -> Box<dyn Notifier> {
            match k {
                0 => Box::new(console::ConsoleNotifier::new(true)),
                1 => Box::new(slack::SlackNotifier::default()),
                2 => Box::new(python::PythonExtractor),
                _ => Box::new(Plain { quiet: true }),
            }
        }
        fn not_constructions(x: u8) { run(x); helper::util(); }
    ";

fn instantiated() -> Vec<String> {
    let ex = RustExtractor;
    let tree = ex.parse(FACTORY, "src/notifier/mod.rs").expect("parses");
    ex.references(&tree, FACTORY, "src/notifier/mod.rs")
        .into_iter()
        .filter(|r| r.kind == EdgeKind::Instantiates)
        .map(|r| r.chain.join("::"))
        .collect()
}

#[test]
fn records_every_way_a_type_gets_constructed() {
    let built = instantiated();
    for expected in [
        "console::ConsoleNotifier", // Type::new(..)
        "slack::SlackNotifier",     // Type::default(), often derived
        "python::PythonExtractor",  // unit struct passed as a value
        "Plain",                    // struct literal
    ] {
        assert!(
            built.iter().any(|b| b == expected),
            "{expected} in {built:?}"
        );
    }
}

#[test]
fn plain_values_and_calls_are_not_constructions() {
    let built = instantiated();
    assert!(
        !built.iter().any(|b| b == "x" || b.starts_with("helper")),
        "{built:?}"
    );
}

#[test]
fn file_level_mod_declaration_binds_the_child_module() {
    let ex = RustExtractor;
    let tree = ex.parse(FACTORY, "src/notifier/mod.rs").expect("parses");
    let imports = ex.imports(&tree, FACTORY, "src/notifier/mod.rs");
    assert!(imports
        .iter()
        .any(|i| i.module == "self::console" && !i.from_import && i.names[0].name == "console"));
}

#[test]
fn crate_root_and_mod_files_collapse() {
    assert_eq!(module_path_for("src/lib.rs"), "crate");
    assert_eq!(module_path_for("src/main.rs"), "crate");
    assert_eq!(module_path_for("src/store/mod.rs"), "crate::store");
    assert_eq!(
        module_path_for("src/lang/python/walker.rs"),
        "crate::lang::python::walker"
    );
}

#[test]
fn a_nested_main_is_not_the_crate_root() {
    // `src/bin/main.rs` is a binary target's entry point, not *the*
    // crate root — only a top-level `main.rs` collapses to `crate`.
    assert_eq!(module_path_for("src/bin/main.rs"), "crate::bin::main");
}
