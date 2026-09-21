//! The SQLite schema — every table Idari persists, in one place, so the
//! data model can be read top to bottom without hunting through queries.

use anyhow::Result;
use rusqlite::params;

use super::Store;

pub const SCHEMA_VERSION: i64 = 1;

impl Store {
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

            -- "Learning" without statistics (see ROADMAP.md's Year 1 Q1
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

            CREATE INDEX IF NOT EXISTS idx_spans_file      ON spans(file_id);
            CREATE INDEX IF NOT EXISTS idx_edges_src       ON edges(src);
            CREATE INDEX IF NOT EXISTS idx_edges_dst       ON edges(dst);
            CREATE INDEX IF NOT EXISTS idx_symbols_name    ON symbols(name);
            CREATE INDEX IF NOT EXISTS idx_symbols_module  ON symbols(module_path);
            CREATE INDEX IF NOT EXISTS idx_imports_file    ON imports_raw(file_id);
            "#,
        )?;

        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES ('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }
}
