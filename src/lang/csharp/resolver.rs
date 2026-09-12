//! `ImportResolver` for C#. `using` always names a whole absolute
//! namespace (no relative-import level to compute), and `imports.rs`
//! already produced exactly the namespace string — this just checks
//! whether it's one Idari indexed.

use crate::graph::Confidence;
use crate::lang::{ImportResolver, ProjectContext, RawImport, Resolved};

pub struct CSharpResolver;

impl ImportResolver for CSharpResolver {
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
}
