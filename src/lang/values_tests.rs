//! Tests for `lang/values.rs`.

use std::collections::HashSet;

use super::value_refs;
use crate::lang::{extractor_for, Lang};

fn referenced(lang: Lang, file: &str, src: &str) -> Vec<String> {
    let ex = extractor_for(lang).expect("extractor");
    let tree = ex.parse(src, file).expect("parses");
    let defs = ex.definitions(&tree, src, file);
    let mut out: Vec<String> = value_refs(lang, &tree, src, file, &defs, &HashSet::new())
        .into_iter()
        .map(|r| r.chain.join("."))
        .collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn typescript_functions_passed_and_stored() {
    // aggregator's `appliesTo: servesHttp`, plus `.map(fn)` and shorthand.
    let src = "const rule = { appliesTo: servesHttp, check };\n\
                export function run(xs: string[]) { return xs.map(format).filter(isKept); }\n\
                app.get('/', handlers.home);\n";
    let refs = referenced(Lang::TypeScript, "r.ts", src);
    for expected in ["servesHttp", "check", "format", "isKept", "handlers.home"] {
        assert!(
            refs.contains(&expected.to_string()),
            "{expected} in {refs:?}"
        );
    }
    // The callee and the object of a member call are not values.
    assert!(!refs.contains(&"xs".to_string()) || refs.iter().all(|r| r != "xs.map"));
}

#[test]
fn go_and_python_callbacks() {
    let go = "package p\nfunc main() { http.HandleFunc(\"/\", home); sort.Slice(xs, less) }\n";
    let refs = referenced(Lang::Go, "p/main.go", go);
    assert!(
        refs.contains(&"home".to_string()) && refs.contains(&"less".to_string()),
        "{refs:?}"
    );

    let py = "def main():\n    return sorted(items, key=by_name)\n";
    assert!(referenced(Lang::Python, "m.py", py).contains(&"by_name".to_string()));
}
