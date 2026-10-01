//! The SQLite schema — every table Idari persists, in one place, so the
//! data model can be read top to bottom without hunting through queries.

use anyhow::Result;
use rusqlite::params;

use super::Store;

/// The table layout's version, recorded in `meta`.
pub const SCHEMA_VERSION: i64 = 5;

impl Store {
    /// Creates any missing table or index, and adds columns newer versions need.
    pub(super) fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS files (
                id         INTEGER PRIMARY KEY,
                path       TEXT NOT NULL UNIQUE,
                hash       TEXT NOT NULL,
                lang       TEXT,
                size       INTEGER NOT NULL,
                mtime      INTEGER NOT NULL,
                indexed_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS symbols (
                id          TEXT PRIMARY KEY,
                name        TEXT NOT NULL,
                qualified   TEXT NOT NULL,
                module_path TEXT NOT NULL,
                kind        TEXT NOT NULL,
                arity       INTEGER,
                param_hash  TEXT,
                container   TEXT REFERENCES symbols(id) ON DELETE SET NULL,
                visibility  TEXT NOT NULL DEFAULT 'unknown',
                signature   TEXT,
                doc         TEXT,
                attrs       TEXT NOT NULL DEFAULT '[]',
                effects     TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS spans (
                symbol_id  TEXT NOT NULL REFERENCES symbols(id) ON DELETE CASCADE,
                file_id    INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                start_line INTEGER NOT NULL,
                start_col  INTEGER NOT NULL,
                end_line   INTEGER NOT NULL,
                end_col    INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS edges (
                src         TEXT NOT NULL REFERENCES symbols(id) ON DELETE CASCADE,
                dst         TEXT NOT NULL REFERENCES symbols(id) ON DELETE CASCADE,
                kind        TEXT NOT NULL,
                confidence  TEXT NOT NULL,
                via_file    INTEGER REFERENCES files(id) ON DELETE SET NULL,
                via_line    INTEGER
            );

            -- One row per locally-bound import name (ARCHITECTURE.md §6),
            -- not one per statement: `from x import a, b as c` is two rows.
            CREATE TABLE IF NOT EXISTS imports_raw (
                file_id    INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                local_name TEXT,             -- NULL only for wildcard rows
                module     TEXT NOT NULL,    -- resolved target, or raw text if external/unresolved
                member     TEXT,             -- from-import's original member name; NULL for plain import
                is_wildcard INTEGER NOT NULL DEFAULT 0,
                confidence TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS snapshots (
                git_ref   TEXT NOT NULL,
                taken_at  INTEGER NOT NULL,
                head_sha  TEXT NOT NULL
            );

            -- "Learning" without statistics (see docs/ROADMAP.md's Year 1 Q1
            -- entry): a deterministic, auditable memory of confirmed
            -- resolutions, not a trained model. Keyed by the exact call
            -- site pattern (which symbol is making the call, and what bare
            -- name it's calling) — not by name alone, so pinning "Add" in
            -- one function can never bleed into an unrelated "Add"
            -- elsewhere. No foreign keys to symbols: a pin must survive
            -- its caller/target being briefly absent across a partial
            -- reindex, and a pin whose caller no longer exists simply
            -- never matches again rather than erroring.
            CREATE TABLE IF NOT EXISTS pinned_resolutions (
                caller_symbol_id TEXT NOT NULL,
                ref_name         TEXT NOT NULL,
                target_symbol_id TEXT NOT NULL,
                reason           TEXT,
                set_at           INTEGER NOT NULL,
                PRIMARY KEY (caller_symbol_id, ref_name)
            );

            -- Names used somewhere without a resolvable target: a method
            -- called through a receiver of unknown type (`h.Store.Get()`,
            -- `New().With()`, an interface), or a type named in a
            -- declaration (`var x Foo`, a field, a parameter). Never edges:
            -- only evidence that a same-named symbol *may* be used, so
            -- `map` doesn't call it dead.
            CREATE TABLE IF NOT EXISTS mentions (
                file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                name    TEXT NOT NULL,
                kind    TEXT NOT NULL,     -- 'call' | 'type'
                PRIMARY KEY (file_id, name, kind)
            );

            -- Who called a method *name* through a receiver of unknown type,
            -- and where. Not edges (the target isn't known), but `explain`
            -- shows them as callers when the name can only mean one thing:
            -- a single project method, or one interface family.
            CREATE TABLE IF NOT EXISTS dynamic_calls (
                file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                src     TEXT NOT NULL,     -- calling symbol id
                name    TEXT NOT NULL,     -- method name called
                line    INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_dynamic_calls_name ON dynamic_calls(name);

            -- URLs a file serves (`[HttpGet("x")]`, `app.get("/x", h)`) and
            -- URLs it requests (`fetch("/api/x")`). Never edges: `query::http`
            -- matches one to the other by path when asked, tagged `[http]`.
            -- `symbol` is the handler / caller id (the module when neither).
            CREATE TABLE IF NOT EXISTS http_routes (
                file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                symbol  TEXT NOT NULL,
                -- A handler passed by name but defined in another file
                -- (`app.Post("/x", h.Logout)`): resolved when read.
                handler TEXT,
                method  TEXT,              -- NULL: any method
                path    TEXT NOT NULL,     -- route template, prefixes applied
                line    INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS http_calls (
                file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                symbol  TEXT NOT NULL,
                method  TEXT,              -- NULL: not stated (a wrapper)
                path    TEXT NOT NULL,     -- `{}` where computed
                line    INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_http_routes_file ON http_routes(file_id);
            CREATE INDEX IF NOT EXISTS idx_http_calls_file  ON http_calls(file_id);

            CREATE INDEX IF NOT EXISTS idx_spans_file      ON spans(file_id);
            -- Every Symbol read looks up its spans by symbol: without this,
            -- each lookup scans the whole table (explain took 40s+ on 10k symbols).
            CREATE INDEX IF NOT EXISTS idx_spans_symbol    ON spans(symbol_id);
            -- Foreign-key lookups when a symbol or file is deleted: without
            -- these, each delete scans the referencing table.
            CREATE INDEX IF NOT EXISTS idx_symbols_container ON symbols(container);
            CREATE INDEX IF NOT EXISTS idx_edges_via_file  ON edges(via_file);
            CREATE INDEX IF NOT EXISTS idx_mentions_file   ON mentions(file_id);
            CREATE INDEX IF NOT EXISTS idx_dynamic_calls_file ON dynamic_calls(file_id);
            CREATE INDEX IF NOT EXISTS idx_edges_src       ON edges(src);
            CREATE INDEX IF NOT EXISTS idx_edges_dst       ON edges(dst);
            CREATE INDEX IF NOT EXISTS idx_symbols_name    ON symbols(name);
            CREATE INDEX IF NOT EXISTS idx_symbols_module  ON symbols(module_path);
            -- Import resolution asks "name X in module M" thousands of times.
            CREATE INDEX IF NOT EXISTS idx_symbols_module_name ON symbols(module_path, name);
            CREATE INDEX IF NOT EXISTS idx_imports_file    ON imports_raw(file_id);
            "#,
        )?;

        self.add_column_if_missing("http_routes", "handler", "TEXT")?;

        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES ('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }

    /// A column added after its table first shipped: `CREATE TABLE IF NOT
    /// EXISTS` leaves an older index's table as it was.
    fn add_column_if_missing(&self, table: &str, column: &str, ty: &str) -> Result<()> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let has = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|c| c == column);
        if !has {
            self.conn
                .execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {ty}"))?;
        }
        Ok(())
    }
}
