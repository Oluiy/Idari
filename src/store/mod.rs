//! SQLite-backed persistence at `<repo>/.idari/index.db`, and the
//! `GraphStore` implementation `src/query/` depends on (DIP, ARCHITECTURE.md
//! §7) rather than depending on `rusqlite` directly.
//!
//! Edge cases handled:
//! - WAL mode, so a concurrent `explain` read while `index` is writing
//!   doesn't block or corrupt (ARCHITECTURE.md §5).
//! - `files.path` is repo-relative and forward-slash-normalized, so the
//!   index is portable across a clone and stable across OS path styles.
//! - Foreign keys with `ON DELETE CASCADE` so `clear_file` can never leave
//!   orphaned spans/edges/import bindings behind.
//! - `attrs`/`effects` are stored as small serialized strings (JSON / CSV)
//!   rather than new tables — the sets are always read whole, never queried
//!   by individual member, so normalizing them would only add join cost.

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use crate::graph::{
    Attr, Confidence, Edge, EdgeKind, EffectSet, GraphStore, ImportBinding, Span, Symbol, SymbolId,
    SymbolKind, Visibility,
};

pub const SCHEMA_VERSION: i64 = 1;

pub struct Store {
    conn: Connection,
}

#[derive(Debug, Clone)]
pub struct FileRecord {
    pub path: String,
    pub hash: String,
    pub lang: Option<String>,
    pub size: i64,
    pub mtime: i64,
}

impl Store {
    /// Opens (creating if absent) `<idari_dir>/index.db` and ensures schema.
    pub fn open(idari_dir: &Path) -> Result<Self> {
        let db_path = idari_dir.join("index.db");
        let conn = Connection::open(&db_path)
            .with_context(|| format!("opening index at {}", db_path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let store = Store { conn };
        store.init_schema()?;
        Ok(store)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let store = Store { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<()> {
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

    // -- file rows (Phase 1) --------------------------------------------

    pub fn file_hash(&self, path: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT hash FROM files WHERE path = ?1",
                params![path],
                |r| r.get(0),
            )
            .optional()
            .context("querying file hash")
    }

    pub fn file_id(&self, path: &str) -> Result<Option<i64>> {
        self.conn
            .query_row("SELECT id FROM files WHERE path = ?1", params![path], |r| {
                r.get(0)
            })
            .optional()
            .context("querying file id")
    }

    pub fn upsert_file(&self, rec: &FileRecord, indexed_at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO files(path, hash, lang, size, mtime, indexed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(path) DO UPDATE SET
                hash = excluded.hash, lang = excluded.lang, size = excluded.size,
                mtime = excluded.mtime, indexed_at = excluded.indexed_at",
            params![rec.path, rec.hash, rec.lang, rec.size, rec.mtime, indexed_at],
        )?;
        Ok(())
    }

    pub fn all_file_paths(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT path FROM files")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("listing indexed file paths")
    }

    /// All indexed files of a given language, as (path, lang) — the raw
    /// material `ProjectContext.modules` is built from (ARCHITECTURE.md §6).
    pub fn files_by_lang(&self, lang: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT path FROM files WHERE lang = ?1")?;
        let rows = stmt.query_map(params![lang], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("listing files by lang")
    }

    pub fn delete_file(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM files WHERE path = ?1", params![path])?;
        Ok(())
    }

    pub fn file_count(&self) -> Result<i64> {
        self.conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .context("counting files")
    }

    // -- symbols / spans / edges row <-> struct mapping -------------------

    fn row_to_symbol(&self, id: &str) -> Result<Option<Symbol>> {
        let base = self
            .conn
            .query_row(
                "SELECT name, qualified, module_path, kind, arity, param_hash, container,
                        visibility, signature, doc, attrs, effects
                 FROM symbols WHERE id = ?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, String>(11)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            name,
            qualified,
            module_path,
            kind,
            arity,
            param_hash,
            container,
            visibility,
            signature,
            doc,
            attrs_json,
            effects_str,
        )) = base
        else {
            return Ok(None);
        };

        let mut stmt = self
            .conn
            .prepare("SELECT f.path, s.start_line, s.start_col, s.end_line, s.end_col FROM spans s JOIN files f ON f.id = s.file_id WHERE s.symbol_id = ?1")?;
        let spans = stmt
            .query_map(params![id], |r| {
                Ok(Span {
                    file: r.get(0)?,
                    start_line: r.get(1)?,
                    start_col: r.get(2)?,
                    end_line: r.get(3)?,
                    end_col: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let attrs: Vec<Attr> = serde_json::from_str(&attrs_json).unwrap_or_default();

        Ok(Some(Symbol {
            id: id.to_string(),
            name,
            qualified,
            module_path,
            kind: SymbolKind::from_str(&kind),
            arity: arity.map(|a| a as u8),
            param_hash,
            container,
            spans,
            visibility: Visibility::from_str(&visibility),
            signature,
            doc,
            attrs,
            effects: EffectSet::from_db_string(&effects_str),
        }))
    }
}

impl GraphStore for Store {
    fn upsert_symbol(&self, symbol: &Symbol) -> Result<()> {
        let attrs_json = serde_json::to_string(&symbol.attrs)?;
        self.conn.execute(
            "INSERT INTO symbols(id, name, qualified, module_path, kind, arity, param_hash,
                                  container, visibility, signature, doc, attrs, effects)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(id) DO UPDATE SET
                name=excluded.name, qualified=excluded.qualified, module_path=excluded.module_path,
                kind=excluded.kind, arity=excluded.arity, param_hash=excluded.param_hash,
                container=excluded.container, visibility=excluded.visibility,
                signature=excluded.signature, doc=excluded.doc, attrs=excluded.attrs,
                effects=excluded.effects",
            params![
                symbol.id,
                symbol.name,
                symbol.qualified,
                symbol.module_path,
                symbol.kind.as_str(),
                symbol.arity.map(|a| a as i64),
                symbol.param_hash,
                symbol.container,
                symbol.visibility.as_str(),
                symbol.signature,
                symbol.doc,
                attrs_json,
                symbol.effects.to_db_string(),
            ],
        )?;

        // Deletes only *this file's* prior span for the symbol, not every
        // span it has — a C# `partial class` accumulates one span per file
        // across separate `upsert_symbol` calls (one per file processed),
        // and a wholesale `DELETE ... WHERE symbol_id = ?1` here would wipe
        // out a sibling file's span every time any one partial piece is
        // re-indexed. `clear_file` (which runs before re-extraction) is
        // already scoped this way for the same reason.
        for span in &symbol.spans {
            let file_id = self
                .file_id(&span.file)?
                .with_context(|| format!("span references unindexed file {}", span.file))?;
            self.conn.execute(
                "DELETE FROM spans WHERE symbol_id = ?1 AND file_id = ?2",
                params![symbol.id, file_id],
            )?;
            self.conn.execute(
                "INSERT INTO spans(symbol_id, file_id, start_line, start_col, end_line, end_col)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    symbol.id,
                    file_id,
                    span.start_line,
                    span.start_col,
                    span.end_line,
                    span.end_col
                ],
            )?;
        }
        Ok(())
    }

    fn upsert_edge(&self, edge: &Edge) -> Result<()> {
        let (via_file, via_line) = match &edge.via {
            Some(span) => (self.file_id(&span.file)?, Some(span.start_line)),
            None => (None, None),
        };
        self.conn.execute(
            "INSERT INTO edges(src, dst, kind, confidence, via_file, via_line) VALUES (?1,?2,?3,?4,?5,?6)",
            params![edge.src, edge.dst, edge.kind.as_str(), edge.confidence.as_str(), via_file, via_line],
        )?;
        Ok(())
    }

    fn clear_file(&self, file: &str) -> Result<()> {
        let Some(file_id) = self.file_id(file)? else {
            return Ok(());
        };
        // Symbols whose *only* span is in this file are fully removed
        // (cascades to their spans/edges); a symbol with spans elsewhere
        // too (partial class, Phase 3+) just loses this file's span.
        self.conn.execute(
            "DELETE FROM symbols WHERE id IN (
                SELECT symbol_id FROM spans WHERE file_id = ?1
                EXCEPT
                SELECT symbol_id FROM spans WHERE file_id != ?1
             )",
            params![file_id],
        )?;
        self.conn
            .execute("DELETE FROM spans WHERE file_id = ?1", params![file_id])?;
        self.conn.execute(
            "DELETE FROM edges WHERE via_file = ?1 OR src NOT IN (SELECT id FROM symbols) OR dst NOT IN (SELECT id FROM symbols)",
            params![file_id],
        )?;
        Ok(())
    }

    fn find_by_name(&self, name: &str) -> Result<Vec<Symbol>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM symbols WHERE name = ?1")?;
        let ids = stmt
            .query_map(params![name], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter()
            .filter_map(|id| self.row_to_symbol(&id).transpose())
            .collect()
    }

    fn get(&self, id: &SymbolId) -> Result<Option<Symbol>> {
        self.row_to_symbol(id)
    }

    fn callers(&self, id: &SymbolId) -> Result<Vec<(Edge, Symbol)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT src, kind, confidence FROM edges WHERE dst = ?1")?;
        let rows = stmt
            .query_map(params![id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        for (src, kind, confidence) in rows {
            if let Some(sym) = self.row_to_symbol(&src)? {
                out.push((
                    Edge {
                        src: src.clone(),
                        dst: id.clone(),
                        kind: EdgeKind::from_str(&kind),
                        confidence: Confidence::from_str(&confidence),
                        via: None,
                    },
                    sym,
                ));
            }
        }
        Ok(out)
    }

    fn callees(&self, id: &SymbolId) -> Result<Vec<(Edge, Symbol)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT dst, kind, confidence FROM edges WHERE src = ?1")?;
        let rows = stmt
            .query_map(params![id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        for (dst, kind, confidence) in rows {
            if let Some(sym) = self.row_to_symbol(&dst)? {
                out.push((
                    Edge {
                        src: id.clone(),
                        dst: dst.clone(),
                        kind: EdgeKind::from_str(&kind),
                        confidence: Confidence::from_str(&confidence),
                        via: None,
                    },
                    sym,
                ));
            }
        }
        Ok(out)
    }

    fn symbols_in_module(&self, module_path: &str) -> Result<Vec<Symbol>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM symbols WHERE module_path = ?1")?;
        let ids = stmt
            .query_map(params![module_path], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter()
            .filter_map(|id| self.row_to_symbol(&id).transpose())
            .collect()
    }

    fn upsert_import_binding(&self, binding: &ImportBinding) -> Result<()> {
        let file_id = self.file_id(&binding.file)?.with_context(|| {
            format!("import binding references unindexed file {}", binding.file)
        })?;
        self.conn.execute(
            "INSERT INTO imports_raw(file_id, local_name, module, member, is_wildcard, confidence)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                file_id,
                binding.local_name,
                binding.module,
                binding.member,
                binding.wildcard as i64,
                binding.confidence.as_str()
            ],
        )?;
        Ok(())
    }

    fn clear_imports_of_file(&self, file: &str) -> Result<()> {
        if let Some(file_id) = self.file_id(file)? {
            self.conn.execute(
                "DELETE FROM imports_raw WHERE file_id = ?1",
                params![file_id],
            )?;
        }
        Ok(())
    }

    fn find_import_binding(&self, file: &str, local_name: &str) -> Result<Option<ImportBinding>> {
        let Some(file_id) = self.file_id(file)? else {
            return Ok(None);
        };
        self.conn
            .query_row(
                "SELECT module, member, is_wildcard, confidence FROM imports_raw
                 WHERE file_id = ?1 AND local_name = ?2 LIMIT 1",
                params![file_id, local_name],
                |r| {
                    Ok(ImportBinding {
                        file: file.to_string(),
                        local_name: Some(local_name.to_string()),
                        module: r.get(0)?,
                        member: r.get(1)?,
                        wildcard: r.get::<_, i64>(2)? != 0,
                        confidence: Confidence::from_str(&r.get::<_, String>(3)?),
                    })
                },
            )
            .optional()
            .context("querying import binding")
    }

    fn wildcard_imports_of(&self, file: &str) -> Result<Vec<ImportBinding>> {
        let Some(file_id) = self.file_id(file)? else {
            return Ok(vec![]);
        };
        let mut stmt = self.conn.prepare(
            "SELECT module, confidence FROM imports_raw WHERE file_id = ?1 AND is_wildcard = 1",
        )?;
        let rows = stmt.query_map(params![file_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.map(|res| {
            let (module, confidence) = res?;
            Ok(ImportBinding {
                file: file.to_string(),
                local_name: None,
                module,
                member: None,
                wildcard: true,
                confidence: Confidence::from_str(&confidence),
            })
        })
        .collect::<rusqlite::Result<Vec<_>>>()
        .context("listing wildcard imports")
    }
}

/// `idari map`-specific queries (src/query/map.rs). Kept as concrete `Store`
/// methods rather than added to `GraphStore`: `map` is a leaf feature with
/// one consumer, not a seam other layers need to swap — same pragmatic
/// exception `src/index.rs` already takes for its own orchestration.
impl Store {
    /// Every symbol in the index. Fine as one query for v1-scale repos;
    /// revisit if a real repo's symbol count ever makes this slow.
    pub fn all_symbols(&self) -> Result<Vec<Symbol>> {
        let mut stmt = self.conn.prepare("SELECT id FROM symbols")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter()
            .filter_map(|id| self.row_to_symbol(&id).transpose())
            .collect()
    }

    /// Fan-in per symbol (how many distinct edges point at it) — one
    /// aggregate query rather than N `callers()` calls.
    pub fn fan_in_counts(&self) -> Result<std::collections::HashMap<SymbolId, i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT dst, COUNT(*) FROM edges GROUP BY dst")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()
            .context("counting fan-in")
    }

    /// Distinct (source module, destination module) pairs implied by the
    /// edge table, excluding same-module edges — the graph `map`'s cycle
    /// detector walks.
    pub fn module_edges(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT s.module_path, d.module_path
             FROM edges e
             JOIN symbols s ON s.id = e.src
             JOIN symbols d ON d.id = e.dst
             WHERE s.module_path != d.module_path",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()
            .context("listing module edges")
    }

    /// Every edge, raw — the data the `idari serve` graph view renders
    /// (src/web.rs). Small enough to return whole for v1-scale repos; the
    /// UI itself caps how many it draws (src/web/assets/graph.js).
    pub fn all_edges(&self) -> Result<Vec<Edge>> {
        let mut stmt = self
            .conn
            .prepare("SELECT src, dst, kind, confidence FROM edges")?;
        let rows = stmt.query_map([], |r| {
            Ok(Edge {
                src: r.get(0)?,
                dst: r.get(1)?,
                kind: EdgeKind::from_str(&r.get::<_, String>(2)?),
                confidence: Confidence::from_str(&r.get::<_, String>(3)?),
                via: None,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()
            .context("listing all edges")
    }
}

#[cfg(test)]
mod tests {
    use crate::graph::{
        Confidence, Edge, EdgeKind, EffectSet, GraphStore, Symbol, SymbolKind, Visibility,
    };

    use super::*;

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

    /// The DIP seam ARCHITECTURE.md §7 promises: `GraphStore` is testable
    /// against an in-memory store, no real file on disk, no other layer
    /// involved. `Symbol::spans` is left empty here specifically to prove
    /// `upsert_symbol` doesn't require a `files` row to exist for a symbol
    /// with no spans — the FK to `files` is only touched per-span.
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

        assert_eq!(store.find_by_name("run").unwrap().len(), 1);
        assert!(store.find_by_name("nonexistent").unwrap().is_empty());
    }

    #[test]
    fn clear_file_removes_only_that_files_symbols() {
        let store = Store::open_in_memory().unwrap();
        store
            .upsert_file(
                &FileRecord {
                    path: "a.py".into(),
                    hash: "h1".into(),
                    lang: Some("python".into()),
                    size: 0,
                    mtime: 0,
                },
                0,
            )
            .unwrap();
        store
            .upsert_file(
                &FileRecord {
                    path: "b.py".into(),
                    hash: "h2".into(),
                    lang: Some("python".into()),
                    size: 0,
                    mtime: 0,
                },
                0,
            )
            .unwrap();

        let mut in_a = symbol("a-sym", "foo");
        in_a.spans = vec![crate::graph::Span {
            file: "a.py".into(),
            start_line: 1,
            start_col: 0,
            end_line: 1,
            end_col: 3,
        }];
        let mut in_b = symbol("b-sym", "bar");
        in_b.spans = vec![crate::graph::Span {
            file: "b.py".into(),
            start_line: 1,
            start_col: 0,
            end_line: 1,
            end_col: 3,
        }];
        store.upsert_symbol(&in_a).unwrap();
        store.upsert_symbol(&in_b).unwrap();

        store.clear_file("a.py").unwrap();

        assert!(store.get(&"a-sym".to_string()).unwrap().is_none());
        assert!(store.get(&"b-sym".to_string()).unwrap().is_some());
    }
}
