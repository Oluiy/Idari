//! `GraphStore` exercised against an in-memory store: no file on disk and
//! no other layer involved, which is the point of putting a trait there.

use crate::graph::{
    Confidence, Edge, EdgeKind, EffectSet, GraphStore, Span, Symbol, SymbolKind, Visibility,
};

use super::{FileRecord, PinnedResolution, Store};

fn symbol(id: &str, name: &str) -> Symbol {
    Symbol {
        id: id.to_string(),
        name: name.to_string(),
        qualified: format!("m.{name}"),
        module_path: "m".to_string(),
        kind: SymbolKind::Function,
        arity: None,
        param_hash: None,
        container: None,
        spans: vec![],
        visibility: Visibility::Public,
        signature: None,
        doc: None,
        attrs: vec![],
        effects: EffectSet::default(),
    }
}

fn file(path: &str) -> FileRecord {
    FileRecord {
        path: path.into(),
        hash: format!("h-{path}"),
        lang: Some("python".into()),
        size: 0,
        mtime: 0,
    }
}

fn span_in(file: &str) -> Span {
    Span {
        file: file.into(),
        start_line: 1,
        start_col: 0,
        end_line: 1,
        end_col: 3,
    }
}

/// `spans` left empty on purpose: `upsert_symbol` must not require a
/// `files` row for a span-less symbol — the FK is only touched per span.
#[test]
fn callers_and_callees_round_trip() {
    let store = Store::open_in_memory().unwrap();
    store.upsert_symbol(&symbol("caller", "run")).unwrap();
    store.upsert_symbol(&symbol("callee", "helper")).unwrap();
    store
        .upsert_edge(&Edge {
            src: "caller".into(),
            dst: "callee".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Exact,
            via: None,
        })
        .unwrap();

    let callees = store.callees(&"caller".to_string()).unwrap();
    assert_eq!(callees.len(), 1);
    assert_eq!(callees[0].1.name, "helper");

    let callers = store.callers(&"callee".to_string()).unwrap();
    assert_eq!(callers.len(), 1);
    assert_eq!(callers[0].1.name, "run");
    assert_eq!(callers[0].0.src, "caller");
    assert_eq!(callers[0].0.dst, "callee");

    assert_eq!(store.find_by_name("run").unwrap().len(), 1);
    assert!(store.find_by_name("nonexistent").unwrap().is_empty());
}

#[test]
fn clear_file_removes_only_that_files_symbols() {
    let store = Store::open_in_memory().unwrap();
    store.upsert_file(&file("a.py"), 0).unwrap();
    store.upsert_file(&file("b.py"), 0).unwrap();

    let mut in_a = symbol("a-sym", "foo");
    in_a.spans = vec![span_in("a.py")];
    let mut in_b = symbol("b-sym", "bar");
    in_b.spans = vec![span_in("b.py")];
    store.upsert_symbol(&in_a).unwrap();
    store.upsert_symbol(&in_b).unwrap();

    store.clear_file("a.py").unwrap();

    assert!(store.get(&"a-sym".to_string()).unwrap().is_none());
    assert!(store.get(&"b-sym".to_string()).unwrap().is_some());
}

#[test]
fn pin_to_a_deleted_target_is_ignored() {
    let store = Store::open_in_memory().unwrap();
    store.upsert_symbol(&symbol("caller", "run")).unwrap();
    store
        .upsert_pin(
            &PinnedResolution {
                caller_symbol_id: "caller".into(),
                ref_name: "helper".into(),
                target_symbol_id: "missing".into(),
                reason: None,
            },
            0,
        )
        .unwrap();
    assert!(store.find_pin("caller", "helper").unwrap().is_none());
    assert_eq!(
        store.list_pins().unwrap().len(),
        1,
        "still listed, so it stays inspectable"
    );
}

#[test]
fn an_index_from_another_idari_version_needs_a_rebuild() {
    let store = Store::open_in_memory().unwrap();
    assert!(
        !store.built_by_other_version().unwrap(),
        "an empty index is just new"
    );
    store.upsert_file(&file("a.py"), 0).unwrap();
    assert!(
        store.built_by_other_version().unwrap(),
        "unrecorded: from before versions were kept"
    );
    store.set_indexed_by_this_version().unwrap();
    assert!(!store.built_by_other_version().unwrap());
}
