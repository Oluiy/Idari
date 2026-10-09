//! Tests for `lang/go/mod.rs`.

use super::{module_path_for, GoExtractor};
use crate::graph::{EdgeKind, SymbolKind};
use crate::lang::SyntaxExtractor;

const SRC: &str = "
        package proxy
        type Provider interface {
            Chat(model string) error
            Stream(model string) error
        }
        func NewAnthropic() *Anthropic { return &Anthropic{key: \"k\"} }
        func build() { _ = cache.Entry{}; _ = []int{1}; _ = map[string]int{} }
    ";

#[test]
fn interface_methods_are_recorded_as_abstract_methods() {
    let ex = GoExtractor;
    let tree = ex.parse(SRC, "proxy/provider.go").expect("parses");
    let methods: Vec<_> = ex
        .definitions(&tree, SRC, "proxy/provider.go")
        .into_iter()
        .filter(|d| d.kind == SymbolKind::Method)
        .collect();
    let names: Vec<&str> = methods.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Chat", "Stream"]);
    assert!(methods
        .iter()
        .all(|d| d.container == "Provider" && d.attrs[0].name == "abstract"));
}

#[test]
fn struct_literals_of_named_types_are_constructions() {
    let ex = GoExtractor;
    let tree = ex.parse(SRC, "proxy/provider.go").expect("parses");
    let built: Vec<String> = ex
        .references(&tree, SRC, "proxy/provider.go")
        .into_iter()
        .filter(|r| r.kind == EdgeKind::Instantiates)
        .map(|r| r.chain.join("."))
        .collect();
    // Slice and map literals aren't project types.
    assert_eq!(built, ["Anthropic", "cache.Entry"]);
}

#[test]
fn package_is_the_directory() {
    assert_eq!(module_path_for("internal/store/db.go"), "internal/store");
    assert_eq!(module_path_for("main.go"), "");
}
