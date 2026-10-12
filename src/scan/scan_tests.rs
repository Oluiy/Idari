//! Tests for `scan/mod.rs`.

use crate::graph::GraphStore;
use crate::index::index_changed_files;
use crate::store::Store;

use super::scan;

/// Runs `idari index` the way the command does: scan, then re-index the
/// changed files and the ones re-linked because they call into them.
fn index(store: &Store, root: &std::path::Path) {
    let outcome = scan(root, store, false).expect("scan");
    let files: Vec<String> = outcome
        .changed
        .into_iter()
        .chain(outcome.relinked)
        .collect();
    index_changed_files(store, root, &files).expect("index");
}

fn callers_of(store: &Store, name: &str) -> Vec<String> {
    let target = store.find_by_name(name).unwrap().remove(0);
    store
        .callers(&target.id)
        .unwrap()
        .into_iter()
        .map(|(_, s)| s.name)
        .collect()
}

/// Editing a file must not drop the calls *into* it from files that
/// didn't change (it once did: an edit made `explain` show "callers (0)"
/// until the next `--full`).
#[test]
fn editing_a_file_keeps_the_calls_into_it() {
    let root = std::env::temp_dir().join(format!("idari-relink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("lib.py"), "def helper():\n    return 1\n").unwrap();
    std::fs::write(
        root.join("app.py"),
        "from lib import helper\n\ndef run():\n    return helper()\n",
    )
    .unwrap();

    let store = Store::open_in_memory().unwrap();
    index(&store, &root);
    assert_eq!(callers_of(&store, "helper"), ["run"]);

    // Change only lib.py; app.py is untouched.
    std::fs::write(
        root.join("lib.py"),
        "def helper():\n    return 2  # edited\n",
    )
    .unwrap();
    index(&store, &root);
    assert_eq!(
        callers_of(&store, "helper"),
        ["run"],
        "app.py's call survived the edit"
    );

    let _ = std::fs::remove_dir_all(&root);
}
