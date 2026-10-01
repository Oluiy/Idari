//! The `imports_raw` table: one row per locally-bound import name, which
//! is what cross-file resolution and the re-export chase in `src/index.rs`
//! walk.

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};

use crate::graph::{Confidence, ImportBinding};

use super::Store;

impl Store {
    /// Stores one import binding for its file.
    pub(super) fn insert_import_binding(&self, binding: &ImportBinding) -> Result<()> {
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

    /// Removes all of a file's import bindings.
    pub(super) fn delete_imports_of_file(&self, file: &str) -> Result<()> {
        if let Some(file_id) = self.file_id(file)? {
            self.conn.execute(
                "DELETE FROM imports_raw WHERE file_id = ?1",
                params![file_id],
            )?;
        }
        Ok(())
    }

    /// The binding a file gives a local name, if any.
    pub(super) fn import_binding_for(
        &self,
        file: &str,
        local_name: &str,
    ) -> Result<Option<ImportBinding>> {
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

    /// A file's wildcard (`*`) import bindings.
    pub(super) fn wildcard_bindings_of(&self, file: &str) -> Result<Vec<ImportBinding>> {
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
