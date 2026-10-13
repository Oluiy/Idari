# Changelog

What changed in each Idari release, newest first. After upgrading, the
next `idari index` rebuilds the index by itself.

## 0.1.0 — first public release

Everything below was built and tested against real repos before this
release: a 922-file multi-service C# codebase, a FastAPI + plain-JS app, a
Go service, a TypeScript CLI, and two Rust CLIs (Idari included).

**Commands**
- `idari index` — build the local index; incremental, so a re-run with nothing changed is a fast no-op.
- `idari changes` — what *structurally* changed since any git ref: symbols added, removed and **moved**, changed signatures with the callers to re-check, new side effects, new endpoints, changed startup wiring.
- `idari explain <symbol>` — where it's defined, what it calls, what calls it, and what it touches.
- `idari tour` — every entry point per service and the code each one runs, for someone new to the codebase.
- `idari routes` — which frontend call reaches which backend route, and which calls reach no route at all.
- `idari map` — hotspots, design patterns, possibly-unused code, import cycles.
- `idari serve` — all of it in a local web UI, with a guided walkthrough.
- `idari pin` / `idari pins` — confirm a link by hand, once, for good.

**Languages**: Python, JavaScript/TypeScript, Java, C#, Go, Rust — parsed with [tree-sitter](https://tree-sitter.github.io/), not matched by text.

**Frontend-to-backend links**: `fetch("/api/sales")` is linked to the `[HttpGet("sales")]` action that serves it, across languages, always tagged `[http]`.
- Routes: ASP.NET attributes and minimal APIs, Spring, FastAPI/Flask (router prefixes included), NestJS, Express, gin/echo/fiber/`net/http`, axum.
- Requests: `fetch`, `axios`, `$.ajax`, `HttpClient`, `requests`, and your own wrappers (`apiFetch`).

**Honesty**: every inferred link carries a confidence tag — untagged (followed a real import), `[likely]` (matched by type or interface), `[guess]` (matched by name alone). Nothing is ever silently upgraded.

**Privacy**: a single binary. No AI, no network calls, no telemetry.
