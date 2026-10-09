//! Tests for `lang/shapes.rs`.

use super::annotate_method_shapes;
use crate::lang::{extractor_for, Lang};

fn shapes(lang: Lang, file: &str, src: &str) -> Vec<String> {
    let ex = extractor_for(lang).unwrap();
    let tree = ex.parse(src, file).unwrap();
    let mut defs = ex.definitions(&tree, src, file);
    annotate_method_shapes(&tree, src, &mut defs);
    let mut out: Vec<String> = defs
        .iter()
        .flat_map(|d| {
            d.attrs
                .iter()
                .map(move |a| format!("{}:{}", d.name, a.name))
        })
        .collect();
    out.sort();
    out
}

#[test]
fn go_builder_methods_are_fluent() {
    let src = "package p\ntype B struct{}\n\
                   func (b *B) WithName(n string) *B { return b }\n\
                   func (b *B) Build() string { return \"\" }\n";
    assert_eq!(shapes(Lang::Go, "p/b.go", src), ["WithName:fluent"]);
}

#[test]
fn rust_self_returning_methods_are_fluent() {
    let src = "struct B;\nimpl B {\n fn port(self, p: u16) -> Self { self }\n fn build(self) -> u8 { 0 }\n}\n";
    assert_eq!(shapes(Lang::Rust, "src/b.rs", src), ["port:fluent"]);
}

#[test]
fn go_method_forwarding_to_one_field_delegates() {
    let src = "package p\ntype A struct{ client *C }\n\
                   func (a *A) Send(m string) error { return a.client.Post(m) }\n\
                   func (a *A) Mixed() { a.client.X(); a.other.Y() }\n\
                   func (a *A) Get() { a.mu.Lock(); defer a.mu.Unlock(); a.client.Fetch() }\n";
    // `Get` locks a mutex around its call: still delegates to `client`.
    assert_eq!(
        shapes(Lang::Go, "p/a.go", src),
        ["Get:delegates:client", "Send:delegates:client"]
    );
}
