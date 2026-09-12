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

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

#[derive(Clone)]
struct AppState {
    idari_dir: PathBuf,
}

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

async fn serve(idari_dir: PathBuf, port: u16) -> Result<()> {
    let state = AppState { idari_dir };
    let app = Router::new()
        .route("/", get(index))
        .route("/assets/{*path}", get(asset))
        .route("/api/map", get(api_map))
        .route("/api/graph", get(api_graph))
        .route("/api/explain/{name}", get(api_explain))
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

async fn index() -> Response {
    asset(AxumPath("index.html".to_string())).await
}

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

/// Wraps a fallible handler so a query failure becomes a JSON 500 rather
/// than an unhandled panic taking the whole server down.
fn api_error(e: anyhow::Error) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": e.to_string() })),
    )
        .into_response()
}

async fn api_map(State(state): State<AppState>) -> Response {
    match Store::open(&state.idari_dir).and_then(|s| query::map::build_map(&s)) {
        Ok(result) => Json(result).into_response(),
        Err(e) => api_error(e),
    }
}

async fn api_explain(State(state): State<AppState>, AxumPath(name): AxumPath<String>) -> Response {
    match Store::open(&state.idari_dir).and_then(|s| query::explain(&s, &name)) {
        Ok(result) => Json(result).into_response(),
        Err(e) => api_error(e),
    }
}

/// The whole graph, for the dependency-graph view. `graph.js` decides how
/// much of it to actually draw (src/web's own doc note on that).
async fn api_graph(State(state): State<AppState>) -> Response {
    let build = || -> Result<_> {
        let store = Store::open(&state.idari_dir)?;
        let symbols = store.all_symbols()?;
        let edges = store.all_edges()?;
        Ok(serde_json::json!({ "symbols": symbols, "edges": edges }))
    };
    match build() {
        Ok(v) => Json(v).into_response(),
        Err(e) => api_error(e),
    }
}
