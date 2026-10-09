//! `ImportResolver` for Python: relative-import level handling (aware of
//! whether the importing file is a package's `__init__.py`) and prefix
//! fallback for partially-indexed dotted imports.

use crate::graph::Confidence;
use crate::lang::{ImportResolver, ProjectContext, RawImport, Resolved};

/// Resolves Python imports (absolute and relative) to modules in the project.
pub struct PythonResolver;

/// Whether a path is a package's `__init__.py`.
fn is_init_file(path: &str) -> bool {
    path.ends_with("/__init__.py")
        || path == "__init__.py"
        || path.ends_with("/__init__.pyi")
        || path == "__init__.pyi"
}

impl ImportResolver for PythonResolver {
    /// Resolves only the *module* `raw` points at. `from_module` is the
    /// importing file's own dotted module path (its `ProjectContext` key);
    /// whether that file is a package's `__init__.py` (and so relative
    /// level 1 means "this package" rather than "my parent package") is
    /// determined here from `ctx`, keeping the caller (indexer) generic.
    fn resolve_module(
        &self,
        raw: &RawImport,
        from_module: &str,
        ctx: &ProjectContext,
    ) -> (Resolved, Confidence) {
        let target = if raw.relative_level > 0 {
            let is_init = ctx
                .modules
                .get(from_module)
                .map(|f| is_init_file(f))
                .unwrap_or(false);
            let package_path: Vec<&str> = if is_init {
                from_module.split('.').filter(|s| !s.is_empty()).collect()
            } else {
                match from_module.rsplit_once('.') {
                    Some((pkg, _)) => pkg.split('.').filter(|s| !s.is_empty()).collect(),
                    None => vec![],
                }
            };
            // level 1 = "this package" (0 pops from package_path); each
            // further dot goes up one more parent.
            let pops = (raw.relative_level as usize).saturating_sub(1);
            if package_path.len() < pops {
                return (Resolved::Unresolved, Confidence::Guess);
            }
            let base = package_path[..package_path.len() - pops].join(".");
            if raw.module.is_empty() {
                base
            } else if base.is_empty() {
                raw.module.clone()
            } else {
                format!("{base}.{}", raw.module)
            }
        } else {
            raw.module.clone()
        };

        if target.is_empty() {
            return (Resolved::Unresolved, Confidence::Guess);
        }
        if ctx.modules.contains_key(&target) {
            return (Resolved::Module(target), Confidence::Exact);
        }
        // `import a.b.c` where only package `a` is indexed (or `a.b.c`
        // genuinely isn't a separate module): fall back to the longest
        // indexed prefix, one confidence tier down.
        let mut parts: Vec<&str> = target.split('.').collect();
        while parts.len() > 1 {
            parts.pop();
            let prefix = parts.join(".");
            if ctx.modules.contains_key(&prefix) {
                return (Resolved::Module(prefix), Confidence::Likely);
            }
        }
        // Not indexed at all: assume third-party (requests, os, ...).
        (Resolved::External(target), Confidence::Exact)
    }
}
