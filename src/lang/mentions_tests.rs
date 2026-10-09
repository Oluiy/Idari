//! Tests for `lang/mentions.rs`.

use super::type_mentions;
use crate::lang::{extractor_for, Lang};

fn mentions(lang: Lang, file: &str, src: &str) -> Vec<String> {
    let tree = extractor_for(lang).unwrap().parse(src, file).unwrap();
    let mut out: Vec<String> = type_mentions(&tree, src).into_iter().collect();
    out.sort();
    out
}

#[test]
fn go_declarations_fields_params_and_results() {
    let src = "package p\n\
                   type Config struct { Routes RouteConfig }\n\
                   func Build(req openAIChatRequest) (*Response, error) {\n\
                   \tvar oai openAIChatRequest\n\t_ = oai\n\treturn nil, nil\n}\n";
    let found = mentions(Lang::Go, "p/p.go", src);
    for name in ["RouteConfig", "openAIChatRequest", "Response"] {
        assert!(found.contains(&name.to_string()), "{name} in {found:?}");
    }
    // Its own declaration isn't a use of itself.
    assert!(!found.contains(&"Config".to_string()), "{found:?}");
}

#[test]
fn typescript_annotations() {
    let src =
        "function run(r: RuleDefinition): Report { const x: Finding[] = []; return {} as Report; }";
    let found = mentions(Lang::TypeScript, "a.ts", src);
    for name in ["RuleDefinition", "Report", "Finding"] {
        assert!(found.contains(&name.to_string()), "{name} in {found:?}");
    }
}
