//! Tests for `lang/bodies.rs`.

use super::annotate_bodies;
use crate::lang::{extractor_for, Lang};

fn tags(lang: Lang, file: &str, src: &str) -> Vec<String> {
    let ex = extractor_for(lang).unwrap();
    let tree = ex.parse(src, file).unwrap();
    let mut defs = ex.definitions(&tree, src, file);
    annotate_bodies(&tree, src, &mut defs);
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
fn lazy_initialisation_in_go_python_and_rust() {
    let go = "package p\nvar inst *DB\nvar once sync.Once\n\
                  func Get() *DB { once.Do(func() { inst = &DB{} }); return inst }\n\
                  func Other() *DB { if inst == nil { inst = &DB{} }; return inst }\n\
                  func Plain() *DB { return &DB{} }\n\
                  func Named(name string) *DB { if name == \"\" { name = \"x\" }; return &DB{} }\n\
                  func (c *Client) conn() *DB { if c.db == nil { c.db = &DB{} }; return c.db }\n";
    assert_eq!(
        tags(Lang::Go, "p/db.go", go),
        ["Get:lazy-init", "Other:lazy-init"]
    );

    let py = "class Db:\n    _instance = None\n    @classmethod\n    def get(cls):\n        if cls._instance is None:\n            cls._instance = Db()\n        return cls._instance\n";
    assert!(tags(Lang::Python, "db.py", py).contains(&"get:lazy-init".to_string()));

    let rs = "fn config() -> &'static Config { static C: OnceLock<Config> = OnceLock::new(); C.get_or_init(Config::load) }\n";
    assert!(tags(Lang::Rust, "src/c.rs", rs).contains(&"config:lazy-init".to_string()));
}

#[test]
fn untyped_python_and_js_observers() {
    let py = "class Bus:\n    def __init__(self):\n        self.listeners = []\n\
                  \n    def subscribe(self, fn):\n        self.listeners.append(fn)\n\
                  \n    def publish(self, event):\n        for fn in self.listeners:\n            fn(event)\n";
    let found = tags(Lang::Python, "bus.py", py);
    assert!(
        found.contains(&"subscribe:subscribes:listeners".to_string()),
        "{found:?}"
    );
    assert!(
        found.contains(&"publish:notifies:listeners".to_string()),
        "{found:?}"
    );

    let js = "class Bus {\n  on(fn) { this.subs.push(fn); }\n  emit(e) { this.subs.forEach((fn) => fn(e)); }\n}\n";
    let found = tags(Lang::JavaScript, "bus.js", js);
    assert!(
        found.contains(&"on:subscribes:subs".to_string()),
        "{found:?}"
    );
    assert!(
        found.contains(&"emit:notifies:subs".to_string()),
        "{found:?}"
    );

    // A loop that only reads its elements is a lookup, not notifying.
    let lookup = "class Aliases:\n    def add(self, a):\n        self.items.append(a)\n\
                      \n    def find(self, name):\n        for a in self.items:\n            if a.matches(name):\n                return a\n";
    let found = tags(Lang::Python, "aliases.py", lookup);
    assert!(!found.iter().any(|t| t.contains("notifies")), "{found:?}");
}
