//! `idari serve`: a local web UI over the already-persisted index.
//!
//! Edge cases:
//! - Binds to `127.0.0.1` only, never `0.0.0.0` — the index holds facts
//!   about someone's private source (file paths, effects, signatures);
//!   nothing here should be reachable from the LAN by default.
//! - Static assets (`web/*`) are embedded into the binary at compile time
//!   via `rust-embed`, not read from disk at runtime — this is what keeps
//!   `idari` a single self-contained binary (ARCHITECTURE.md's stated
//!   goal) and, as a side effect, makes path traversal on the asset route
//!   structurally impossible: `Assets::get` only ever matches the fixed
//!   set of paths compiled in, so a request for `/assets/../../etc/passwd`
//!   simply doesn't match anything and 404s like any other unknown path.
//! - Each request opens its own `Store` (a fresh SQLite connection, WAL
//!   mode already on) rather than sharing one across async tasks —
//!   `rusqlite::Connection` isn't `Sync`, and a local single-user tool has
//!   no need for a connection pool to sidestep that; the open is cheap.
//! - The index must already exist and be non-empty — checked once at
//!   startup (same rule `idari map` applies), not per-request, so a typo'd
//!   path fails fast with one clear message instead of a page full of
//!   empty panels.
//! - Port already in use surfaces as a clear error, not a raw OS error or
//!   a silent hang.
//! - JSON error responses on API failure (500), never a panic that would
//!   take the whole server down for one bad request.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};
use axum::extract::{Path as AxumPath, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use rust_embed::RustEmbed;

use crate::query;
use crate::store::Store;

// `debug-embed` (Cargo.toml) makes debug builds read `web/` straight off
// disk at request time instead of baking a snapshot in at compile time —
// without it, `cargo build` doesn't know `web/*` changed (they're not
// tracked as Rust source deps), so editing a `.js` file and rebuilding can
// silently keep serving stale assets until something forces a real
// recompile. Release builds still embed everything for the single-binary
// goal; this only affects local iteration.
#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

/// What every request needs: where the index lives.
#[derive(Clone)]
struct AppState {
    idari_dir: PathBuf,
}

/// `idari serve`: checks the index once, then serves until Ctrl+C.
pub fn run(idari_dir: PathBuf, port: u16) -> Result<()> {
    {
        // Fail fast, once, before touching the network: an empty or
        // missing index would otherwise render a UI full of empty panels
        // with no indication why. `create_dir_all` matches `main.rs`'s
        // `open_store` — `Store::open` itself has no directory to put the
        // database file in otherwise, and would fail with a raw SQLite
        // error instead of the friendlier check right below.
        std::fs::create_dir_all(&idari_dir)
            .with_context(|| format!("creating {}", idari_dir.display()))?;
        let store = Store::open(&idari_dir)?;
        if store.file_count()? == 0 {
            anyhow::bail!("index is empty — run `idari index` first");
        }
    }

    let runtime = tokio::runtime::Runtime::new().context("starting async runtime")?;
    runtime.block_on(serve(idari_dir, port))
}

/// Every URL the UI uses. To add an API: a route here, a handler below,
/// and a `fetch…` function in `web/js/api.js`.
async fn serve(idari_dir: PathBuf, port: u16) -> Result<()> {
    let state = AppState { idari_dir };
    let app = Router::new()
        .route("/", get(index))
        .route("/assets/{*path}", get(asset))
        .route("/api/map", get(api_map))
        .route("/api/graph", get(api_graph))
        .route("/api/explain/{name}", get(api_explain))
        .route("/api/tour", get(api_tour))
        .route("/api/routes", get(api_routes))
        .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await.with_context(|| {
        format!("binding to {addr} — is another idari serve already running on this port?")
    })?;

    println!("Serving at http://{addr}  (Ctrl+C to stop)");
    axum::serve(listener, app)
        .await
        .context("web server error")?;
    Ok(())
}

/// The single page; everything else is loaded by `web/js/app.js`.
async fn index() -> Response {
    asset(AxumPath("index.html".to_string())).await
}

/// A file from `web/` (JS, CSS), with its content type; 404 if unknown.
async fn asset(AxumPath(path): AxumPath<String>) -> Response {
    match Assets::get(&path) {
        Some(file) => {
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            (
                [(header::CONTENT_TYPE, mime.as_ref())],
                file.data.into_owned(),
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

/// Runs one query against a fresh `Store` and answers with its JSON, or a
/// JSON 500 (`{"error": …}`) if it fails: never a panic that would take the
/// whole server down. Every `/api/*` handler below is one call to this.
fn json_from<T: serde::Serialize>(
    state: &AppState,
    query: impl FnOnce(&Store) -> Result<T>,
) -> Response {
    match Store::open(&state.idari_dir).and_then(|s| query(&s)) {
        Ok(result) => Json(result).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// Hotspots, possibly-unused code, cycles, patterns — `idari map`.
async fn api_map(State(state): State<AppState>) -> Response {
    // `.idari/` lives at the repo root, so its parent is the root.
    let root = state
        .idari_dir
        .parent()
        .unwrap_or(&state.idari_dir)
        .to_path_buf();
    json_from(&state, |s| query::map::build_map(s, &root, false))
}

/// One name's symbols, callers and callees — `idari explain`.
async fn api_explain(State(state): State<AppState>, AxumPath(name): AxumPath<String>) -> Response {
    json_from(&state, |s| query::explain(s, &name))
}

/// Entry points per service and what each reaches — `idari tour`.
async fn api_tour(State(state): State<AppState>) -> Response {
    json_from(&state, |s| query::tour::build(s, false))
}

/// HTTP routes, the calls reaching each, and calls reaching none — `idari routes`.
async fn api_routes(State(state): State<AppState>) -> Response {
    json_from(&state, query::http::report)
}

/// Every symbol and edge: feeds the Architecture diagram, Browse code, and search.
async fn api_graph(State(state): State<AppState>) -> Response {
    json_from(&state, |s| {
        Ok(serde_json::json!({ "symbols": s.all_symbols()?, "edges": s.all_edges()? }))
    })
}
