//! The `files` table: what's indexed, its content hash (the basis of
//! incremental indexing), and its language.

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};

use super::Store;

/// One indexed file: path, content hash, language, size, modified time.
#[derive(Debug, Clone)]
pub struct FileRecord {
    pub path: String,
    pub hash: String,
    pub lang: Option<String>,
    pub size: i64,
    pub mtime: i64,
}

impl Store {
    /// The content hash stored for a file, if it's indexed.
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

    /// A file's row id, if it's indexed.
    pub fn file_id(&self, path: &str) -> Result<Option<i64>> {
        self.conn
            .query_row("SELECT id FROM files WHERE path = ?1", params![path], |r| {
                r.get(0)
            })
            .optional()
            .context("querying file id")
    }

    /// Adds a file, or updates it if already indexed.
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

    /// Every indexed file's path.
    pub fn all_file_paths(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT path FROM files")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("listing indexed file paths")
    }

    /// Every indexed file of a language with the module path it was
    /// indexed under (its per-file `Module` symbol), `None` if it has none.
    pub fn file_modules(&self, lang: &str) -> Result<Vec<(String, Option<String>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT f.path,
                    (SELECT s.module_path FROM spans sp JOIN symbols s ON s.id = sp.symbol_id
                     WHERE sp.file_id = f.id AND s.kind = 'module' LIMIT 1)
             FROM files f WHERE f.lang = ?1",
        )?;
        let rows = stmt.query_map(params![lang], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("listing file modules")
    }

    /// Other files with a link (call, import, use) into a symbol defined in
    /// `path`. Clearing `path` deletes those links too, so these files must
    /// be re-resolved or their calls into it would silently vanish.
    pub fn files_linking_into(&self, path: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT DISTINCT src_file.path
             FROM files target
             JOIN spans sp ON sp.file_id = target.id
             JOIN edges e ON e.dst = sp.symbol_id
             JOIN files src_file ON src_file.id = e.via_file
             WHERE target.path = ?1 AND src_file.id != target.id",
        )?;
        let rows = stmt.query_map(params![path], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("listing files linking into a file")
    }

    /// Removes the links made *from* `path` (every edge records the file its
    /// call site is in), keeping its symbols: ready to be re-resolved.
    pub fn clear_links_from(&self, path: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM edges WHERE via_file = (SELECT id FROM files WHERE path = ?1)",
            params![path],
        )?;
        Ok(())
    }

    /// Removes a file (its symbols and links go with it).
    pub fn delete_file(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM files WHERE path = ?1", params![path])?;
        Ok(())
    }

    /// How many files are indexed.
    pub fn file_count(&self) -> Result<i64> {
        self.conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .context("counting files")
    }
}
