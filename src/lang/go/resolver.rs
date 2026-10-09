//! `ImportResolver` for Go. Go import paths are absolute and
//! module-prefixed (`github.com/org/repo/internal/store`), while Idari
//! keys modules by repo-relative directory (`internal/store`) — so the
//! whole job here is reading the module prefix out of `go.mod` once, then
//! stripping it.

use std::path::Path;

use crate::graph::Confidence;
use crate::lang::{ImportResolver, ProjectContext, RawImport, Resolved};

/// Resolves Go import paths to package directories, using go.mod's module path.
#[derive(Default)]
pub struct GoResolver {
    /// The `module` line from go.mod, e.g. `github.com/org/repo`. Empty
    /// when there's no go.mod (a GOPATH-era layout, or `root` pointing
    /// inside a module rather than at it) — in which case nothing resolves
    /// as internal and every import is reported as external, which is a
    /// visible degradation rather than a wrong answer.
    module_prefix: String,
}

impl ImportResolver for GoResolver {
    fn load_project(&mut self, root: &Path, _ctx: &ProjectContext) -> anyhow::Result<()> {
        let Ok(text) = std::fs::read_to_string(root.join("go.mod")) else {
            return Ok(());
        };
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("module ") {
                self.module_prefix = rest.trim().trim_matches('"').to_string();
                break;
            }
        }
        Ok(())
    }

    fn resolve_module(
        &self,
        raw: &RawImport,
        _from_module: &str,
        ctx: &ProjectContext,
    ) -> (Resolved, Confidence) {
        if !self.module_prefix.is_empty() {
            if let Some(rest) = raw.module.strip_prefix(&self.module_prefix) {
                let dir = rest.trim_start_matches('/').to_string();
                if ctx.modules.contains_key(&dir) {
                    return (Resolved::Module(dir), Confidence::Exact);
                }
                // Inside this module by path, but nothing indexed there —
                // an unbuilt/empty package, or one whose files were all
                // skipped. Not external, but nothing to point at either.
                return (Resolved::Unresolved, Confidence::Guess);
            }
        }
        // Standard library (`net/http`, `fmt`) or a third-party module.
        (Resolved::External(raw.module.clone()), Confidence::Exact)
    }
}
