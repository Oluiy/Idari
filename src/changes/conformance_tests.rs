//! End-to-end: commit a small Go project that follows four patterns, make
//! one change that breaks each, and check `changes` warns about all four.

use std::fs;
use std::path::Path;

use crate::changes::{diff, Severity};

fn write(root: &Path, path: &str, src: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, src).unwrap();
}

fn commit_all(root: &Path) {
    let repo = git2::Repository::init(root).unwrap();
    let mut index = repo.index().unwrap();
    index
        .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("t", "t@t").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
}

const CACHE: &str = "package cache\n\
type Cache interface {\n Get(k string) string\n Set(k, v string)\n}\n\
type memCache struct{ m map[string]string }\n\
func (c *memCache) Get(k string) string { return c.m[k] }\n\
func (c *memCache) Set(k, v string)     { c.m[k] = v }\n\
type redisCache struct{ url string }\n\
func (c *redisCache) Get(k string) string { return \"\" }\n\
func (c *redisCache) Set(k, v string)     {}\n\
func New(redis bool) Cache {\n if redis {\n  return &redisCache{url: \"x\"}\n }\n return &memCache{}\n}\n";

#[test]
fn changes_warns_when_new_code_breaks_an_established_pattern() {
    let root = std::env::temp_dir().join(format!("idari-conformance-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/patterns-go");
    for entry in walk(&fixture) {
        let rel = entry
            .strip_prefix(&fixture)
            .unwrap()
            .to_string_lossy()
            .to_string();
        write(&root, &rel, &fs::read_to_string(&entry).unwrap());
    }
    write(&root, "cache/cache.go", CACHE);
    commit_all(&root);

    // 1. factory bypass, 2. a new member the factory never builds
    let extra = "\nfunc Warm() Cache { return &memCache{} }\n\
                 type diskCache struct{}\n\
                 func (c *diskCache) Get(k string) string { return \"\" }\n\
                 func (c *diskCache) Set(k, v string)     {}\n";
    write(&root, "cache/cache.go", &format!("{CACHE}{extra}"));
    // 3. singleton bypass
    let cli = fs::read_to_string(root.join("cli/cli.go"))
        .unwrap()
        .replace(
            "_ = config.Default.Addr()",
            "_ = config.Default.Addr()\n\tlocal := &config.Config{Port: 81}\n\t_ = local",
        );
    write(&root, "cli/cli.go", &cli);
    // 4. facade bypass: a former client calls a subsystem directly
    write(
        &root,
        "api/api.go",
        "package api\n\nimport (\n\t\"example.com/shop/billing\"\n\t\"example.com/shop/orders\"\n)\n\n\
         func HandleCheckout(svc *orders.Service) bool {\n\t_ = billing.Charge(5)\n\treturn svc.PlaceOrder(\"sku-1\")\n}\n",
    );

    let report = diff(&root, "HEAD", false).unwrap();
    let _ = fs::remove_dir_all(&root);
    let warned: Vec<&str> = report
        .conformance
        .iter()
        .filter(|f| f.severity == Severity::Warning)
        .map(|f| f.pattern)
        .collect();
    for pattern in ["factory", "singleton", "facade", "strategy"] {
        assert!(warned.contains(&pattern), "{pattern} in {warned:?}");
    }
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}
