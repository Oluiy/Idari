//! Tests for `lang/tables.rs`.

use super::table_refs;
use crate::lang::{extractor_for, Lang};

fn registered(lang: Lang, file: &str, src: &str) -> Vec<String> {
    let ex = extractor_for(lang).expect("extractor");
    let tree = ex.parse(src, file).expect("parses");
    let defs = ex.definitions(&tree, src, file);
    let mut out: Vec<String> = table_refs(lang, &tree, src, file, &defs)
        .into_iter()
        .map(|r| format!("{} <- {}", r.chain.join("."), r.container))
        .collect();
    out.sort();
    out
}

#[test]
fn python_dict_of_handlers() {
    let src = "COMMANDS = {'index': index.run, 'map': map_cmd.run, 'serve': serve}\n";
    assert_eq!(
        registered(Lang::Python, "cli.py", src),
        [
            "index.run <- COMMANDS",
            "map_cmd.run <- COMMANDS",
            "serve <- COMMANDS"
        ]
    );
}

#[test]
fn typescript_object_including_shorthand() {
    let src = "export const handlers = { index: runIndex, map: cmds.map, serve };";
    assert_eq!(
        registered(Lang::TypeScript, "cli.ts", src),
        [
            "cmds.map <- handlers",
            "runIndex <- handlers",
            "serve <- handlers"
        ]
    );
}

#[test]
fn go_map_literal() {
    let src =
        "package cli\nvar handlers = map[string]func(){\"a\": a.Run, \"b\": b.Run, \"c\": runC}\n";
    assert_eq!(
        registered(Lang::Go, "cli/cli.go", src),
        ["a.Run <- handlers", "b.Run <- handlers", "runC <- handlers"]
    );
}

#[test]
fn rust_array_of_pairs() {
    let src =
        "const COMMANDS: &[(&str, fn())] = &[(\"a\", a::run), (\"b\", b::run), (\"c\", run_c)];";
    assert_eq!(
        registered(Lang::Rust, "src/cli.rs", src),
        [
            "a.run <- COMMANDS",
            "b.run <- COMMANDS",
            "run_c <- COMMANDS"
        ]
    );
}

#[test]
fn calls_strings_and_small_tables_are_not_dispatch() {
    // Values are call results, not handlers.
    assert!(registered(
        Lang::Python,
        "a.py",
        "X = {'a': make(), 'b': make(), 'c': make()}\n"
    )
    .is_empty());
    // A single entry is a value, not a table.
    assert!(registered(Lang::Python, "a.py", "X = {'a': f}\n").is_empty());
    // Plain data.
    assert!(registered(Lang::Python, "a.py", "X = {'a': 1, 'b': 'x', 'c': None}\n").is_empty());
}

use crate::graph::EdgeKind;

#[test]
fn a_typed_object_literal_implements_its_interface() {
    let src = "export const rustChecker: Checker = { name: 'rust' };\n\
                export const table: Record<string, Checker> = {};\n\
                export const plain = { name: 'x' };\n";
    let ex = extractor_for(Lang::TypeScript).expect("extractor");
    let tree = ex.parse(src, "c.ts").expect("parses");
    let implements: Vec<String> = ex
        .references(&tree, src, "c.ts")
        .into_iter()
        .filter(|r| r.kind == EdgeKind::Implements)
        .map(|r| format!("{} -> {}", r.container, r.chain.join(".")))
        .collect();
    // `Record<..>` isn't one interface; an untyped object claims nothing.
    assert_eq!(implements, ["rustChecker -> Checker"]);
}
