//! `ImportResolver` for C#. `using` always names a whole absolute
//! namespace (no relative-import level to compute), and `imports.rs`
//! already produced exactly the namespace string — this just checks
//! whether it's one Idari indexed. Project boundaries (`.csproj`) decide
//! which files can see each other (`projects.rs`).

use crate::graph::Confidence;
use crate::lang::{ImportResolver, ProjectContext, RawImport, Resolved};

use super::projects::Projects;

/// Resolves C# `using`s to namespaces, within the projects a file can see.
#[derive(Default)]
pub struct CSharpResolver {
    projects: Projects,
}

impl ImportResolver for CSharpResolver {
    fn load_project(
        &mut self,
        root: &std::path::Path,
        _ctx: &ProjectContext,
    ) -> anyhow::Result<()> {
        self.projects = Projects::load(root);
        Ok(())
    }

    fn resolve_module(
        &self,
        raw: &RawImport,
        _from_module: &str,
        ctx: &ProjectContext,
    ) -> (Resolved, Confidence) {
        if ctx.modules.contains_key(&raw.module) {
            (Resolved::Module(raw.module.clone()), Confidence::Exact)
        } else {
            (Resolved::External(raw.module.clone()), Confidence::Exact)
        }
    }

    fn imports_reexport(&self) -> bool {
        false
    }

    fn can_see(&self, from_file: &str, to_file: &str) -> bool {
        self.projects.can_see(from_file, to_file)
    }
}
