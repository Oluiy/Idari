//! The `files` table: what's indexed, its content hash (the basis of
//! incremental indexing), and its language.

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};

use super::Store;

#[derive(Debug, Clone)]
pub struct FileRecord {
    pub path: String,
    pub hash: String,
    pub lang: Option<String>,
    pub size: i64,
    pub mtime: i64,
}

impl Store {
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

    /// All indexed files of a given language — the raw material
    /// `ProjectContext.modules` is built from (ARCHITECTURE.md §6).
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
}
