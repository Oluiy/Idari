//! `ImportResolver` for Java. Deliberately the simplest of the three
//! resolvers: Java package imports are always absolute dotted names (no
//! relative-import level to compute, unlike Python's dots or JS's `./`),
//! and `imports.rs` has already done the hard part (splitting `a.b.C` into
//! package `a.b` and class `C`) — this only has to check whether the
//! package is one Idari indexed.

use crate::graph::Confidence;
use crate::lang::{ImportResolver, ProjectContext, RawImport, Resolved};

/// Resolves Java imports to packages; the package matches the directory.
pub struct JavaResolver;

impl ImportResolver for JavaResolver {
    fn resolve_module(
        &self,
        raw: &RawImport,
        _from_module: &str,
        ctx: &ProjectContext,
    ) -> (Resolved, Confidence) {
        if ctx.modules.contains_key(&raw.module) {
            (Resolved::Module(raw.module.clone()), Confidence::Exact)
        } else {
            // Not indexed: a JDK or third-party package (`java.util`,
            // `com.google.common...`).
            (Resolved::External(raw.module.clone()), Confidence::Exact)
        }
    }
}
