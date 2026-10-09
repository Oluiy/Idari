//! Tests for `lang/collections.rs`.

use super::collection_element;

fn el(ty: &str) -> Option<String> {
    collection_element(ty).map(|p| p.join("::"))
}

#[test]
fn reads_the_element_type_across_languages() {
    assert_eq!(el("Vec<Box<dyn Notifier>>").as_deref(), Some("Notifier"));
    assert_eq!(
        el("Vec<Arc<dyn crate::a::Hook + Send + Sync>>").as_deref(),
        Some("crate::a::Hook")
    );
    assert_eq!(el("[]*Handler").as_deref(), Some("Handler"));
    assert_eq!(el("Listener[]").as_deref(), Some("Listener"));
    assert_eq!(el("List<Listener>").as_deref(), Some("Listener"));
    assert_eq!(
        el("IEnumerable<IObserver<Event>>").as_deref(),
        Some("IObserver")
    );
    assert_eq!(el("ReadonlyArray<Plugin>").as_deref(), Some("Plugin"));
    assert_eq!(el("list[Notifier]").as_deref(), Some("Notifier"));
    assert_eq!(el("Sequence[hooks.Hook]").as_deref(), Some("hooks::Hook"));
}

#[test]
fn ignores_non_collections_primitives_and_maps() {
    for ty in [
        "Box<dyn Notifier>",
        "Option<Vec<u8>>",
        "Vec<String>",
        "[]string",
        "HashMap<String, Handler>",
        "number[]",
        "list[str]",
        "dict[str, Handler]",
        "Optional[Notifier]",
    ] {
        assert_eq!(el(ty), None, "{ty}");
    }
}
