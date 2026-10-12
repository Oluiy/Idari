//! Tests for `query/http/handlers.rs`.

use super::pick;
use crate::graph::{EffectSet, Span, Symbol, SymbolKind, Visibility};

/// `qualified` like `internal/proxy.Handler.Embeddings`, defined in `file`.
fn method(qualified: &str, file: &str) -> Symbol {
    Symbol {
        id: qualified.to_string(),
        name: qualified.rsplit('.').next().unwrap().to_string(),
        qualified: qualified.to_string(),
        module_path: String::new(),
        kind: SymbolKind::Method,
        arity: None,
        param_hash: None,
        container: None,
        spans: vec![Span {
            file: file.to_string(),
            start_line: 1,
            start_col: 0,
            end_line: 2,
            end_col: 0,
        }],
        visibility: Visibility::Public,
        signature: None,
        doc: None,
        attrs: vec![],
        effects: EffectSet::default(),
    }
}

fn picked(route_file: &str, receiver: &str, candidates: &[Symbol]) -> Option<String> {
    pick(route_file, receiver, candidates).map(|s| s.id.clone())
}

#[test]
fn the_only_candidate_is_picked() {
    let c = [method("server.Handler.Logout", "server/handlers.go")];
    assert_eq!(
        picked("server/routes.go", "h", &c).as_deref(),
        Some("server.Handler.Logout")
    );
}

#[test]
fn the_receiver_picks_the_type_among_same_named_methods() {
    let c = [
        method("proxy.Handler.Embeddings", "proxy/embeddings.go"),
        method("proxy.GeminiProvider.Embeddings", "proxy/gemini.go"),
        method("proxy.OpenAICompatProvider.Embeddings", "proxy/openai.go"),
    ];
    assert_eq!(
        picked("cli/run.go", "handler", &c).as_deref(),
        Some("proxy.Handler.Embeddings")
    );
}

#[test]
fn the_route_folder_picks_among_same_named_types() {
    let c = [
        method("dashboard.Handler.Index", "dashboard/pages.go"),
        method("admin.Handler.Index", "admin/pages.go"),
    ];
    assert_eq!(
        picked("dashboard/routes.go", "h", &c).as_deref(),
        Some("dashboard.Handler.Index")
    );
}

#[test]
fn still_ambiguous_picks_nothing() {
    let c = [
        method("a.Handler.Index", "a/x.go"),
        method("b.Handler.Index", "b/x.go"),
    ];
    assert_eq!(picked("cli/run.go", "h", &c), None);
}
