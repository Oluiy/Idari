//! The `http_routes` and `http_calls` tables: URLs a file serves and URLs
//! it requests (see the schema comment). Matched to each other at query
//! time (`query::http`), never stored as edges.

use anyhow::Result;
use rusqlite::params;
use serde::Serialize;

use super::Store;

/// One stored route or HTTP call. `symbol` is the handler (route) or the
/// caller (call); the file's module symbol when it isn't inside one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HttpRow {
    pub symbol: String,
    /// The symbol's qualified name; empty when it's the file itself.
    pub name: String,
    pub file: String,
    pub method: Option<String>,
    pub path: String,
    pub line: u32,
    /// A route's handler, by name, when it's defined in another file
    /// (`h.Logout`): `query::http` resolves it to the function.
    #[serde(skip)]
    pub handler: Option<String>,
}

/// One row to write: see `HttpRow` for the fields.
pub struct NewHttpRow {
    pub symbol: String,
    pub method: Option<String>,
    pub path: String,
    pub line: u32,
    pub handler: Option<String>,
}

/// Which of the two tables.
#[derive(Clone, Copy)]
pub enum HttpSide {
    Route,
    Call,
}

impl HttpSide {
    /// The table this side's rows live in.
    fn table(self) -> &'static str {
        match self {
            HttpSide::Route => "http_routes",
            HttpSide::Call => "http_calls",
        }
    }

    /// Only routes have a `handler` column.
    fn handler_column(self) -> &'static str {
        match self {
            HttpSide::Route => "h.handler",
            HttpSide::Call => "NULL",
        }
    }
}

impl Store {
    /// Replaces this file's rows in one table.
    pub fn set_http(&self, file: &str, side: HttpSide, rows: &[NewHttpRow]) -> Result<()> {
        let Some(file_id) = self.file_id(file)? else {
            return Ok(());
        };
        let table = side.table();
        self.conn.execute(
            &format!("DELETE FROM {table} WHERE file_id = ?1"),
            params![file_id],
        )?;
        let mut stmt = self.conn.prepare(match side {
            HttpSide::Route => {
                "INSERT INTO http_routes(file_id, symbol, method, path, line, handler)
                                VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
            }
            HttpSide::Call => {
                "INSERT INTO http_calls(file_id, symbol, method, path, line)
                               VALUES (?1, ?2, ?3, ?4, ?5)"
            }
        })?;
        for r in rows {
            match side {
                HttpSide::Route => stmt.execute(params![
                    file_id, r.symbol, r.method, r.path, r.line, r.handler
                ])?,
                HttpSide::Call => {
                    stmt.execute(params![file_id, r.symbol, r.method, r.path, r.line])?
                }
            };
        }
        Ok(())
    }

    /// Every row of one table, in file and line order.
    pub fn http_rows(&self, side: HttpSide) -> Result<Vec<HttpRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT h.symbol, CASE s.kind WHEN 'module' THEN '' ELSE s.qualified END,
                    f.path, h.method, h.path, h.line, {}
             FROM {} h JOIN files f ON f.id = h.file_id
             LEFT JOIN symbols s ON s.id = h.symbol
             ORDER BY f.path, h.line",
            side.handler_column(),
            side.table()
        ))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(HttpRow {
                    symbol: r.get(0)?,
                    name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    file: r.get(2)?,
                    method: r.get(3)?,
                    path: r.get(4)?,
                    line: r.get(5)?,
                    handler: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}
