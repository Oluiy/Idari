//! The `mentions` table: names used without a resolvable target (see the
//! schema comment). Evidence for `map`'s dead-code filter only, never
//! turned into edges.

use std::collections::HashSet;

use anyhow::Result;
use rusqlite::params;

use super::Store;

/// What kind of use a mention is.
#[derive(Clone, Copy)]
pub enum MentionKind {
    /// `recv.name(...)` where `recv`'s type is unknown.
    Call,
    /// `name` in a type position: a declaration, field, parameter, return.
    Type,
    /// A type handed to a framework to create and call
    /// (`AddScoped<IFoo, Foo>()`, `UseMiddleware<T>()`): its constructor
    /// and public methods run without a visible call.
    Registered,
}

impl MentionKind {
    /// The name stored in the database.
    fn as_str(self) -> &'static str {
        match self {
            MentionKind::Call => "call",
            MentionKind::Type => "type",
            MentionKind::Registered => "registered",
        }
    }
}

impl Store {
    /// Replaces this file's mentions of `kind` with `names`.
    pub fn set_mentions(
        &self,
        file: &str,
        kind: MentionKind,
        names: &HashSet<String>,
    ) -> Result<()> {
        let Some(file_id) = self.file_id(file)? else {
            return Ok(());
        };
        self.conn.execute(
            "DELETE FROM mentions WHERE file_id = ?1 AND kind = ?2",
            params![file_id, kind.as_str()],
        )?;
        let mut stmt = self
            .conn
            .prepare("INSERT OR IGNORE INTO mentions(file_id, name, kind) VALUES (?1, ?2, ?3)")?;
        for name in names {
            stmt.execute(params![file_id, name, kind.as_str()])?;
        }
        Ok(())
    }

    /// Replaces this file's untyped-receiver calls: `(caller id, method
    /// name, line)`.
    pub fn set_dynamic_calls(&self, file: &str, calls: &[(String, String, u32)]) -> Result<()> {
        let Some(file_id) = self.file_id(file)? else {
            return Ok(());
        };
        self.conn.execute(
            "DELETE FROM dynamic_calls WHERE file_id = ?1",
            params![file_id],
        )?;
        let mut stmt = self.conn.prepare(
            "INSERT INTO dynamic_calls(file_id, src, name, line) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (src, name, line) in calls {
            stmt.execute(params![file_id, src, name, line])?;
        }
        Ok(())
    }

    /// Every untyped-receiver call to a method named `name`:
    /// `(caller id, file, line)`.
    pub fn dynamic_callers(&self, name: &str) -> Result<Vec<(String, String, u32)>> {
        let mut stmt = self.conn.prepare(
            "SELECT d.src, f.path, d.line FROM dynamic_calls d
             JOIN files f ON f.id = d.file_id WHERE d.name = ?1",
        )?;
        let rows = stmt
            .query_map(params![name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Every untyped-receiver call in the project: `(caller id, method
    /// name)`. Pattern detection uses it for calls it can't see as edges
    /// (an observer's notify loop calls `o.Update()` on each element).
    pub fn all_dynamic_calls(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT src, name FROM dynamic_calls")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Every distinct name mentioned as `kind`, anywhere in the project.
    pub fn mentioned(&self, kind: MentionKind) -> Result<HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT name FROM mentions WHERE kind = ?1")?;
        let names = stmt
            .query_map(params![kind.as_str()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        Ok(names)
    }
}
