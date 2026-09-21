//! `ImportResolver` for Rust. `use` paths are rooted four different ways —
//! `crate::`, `self::`, `super::`, and a bare external crate name — and
//! only the first three can ever point inside this repo.

use crate::graph::Confidence;
use crate::lang::{ImportResolver, ProjectContext, RawImport, Resolved};

pub struct RustResolver;

impl ImportResolver for RustResolver {
    fn resolve_module(
        &self,
        raw: &RawImport,
        from_module: &str,
        ctx: &ProjectContext,
    ) -> (Resolved, Confidence) {
        let parts: Vec<&str> = raw.module.split("::").filter(|s| !s.is_empty()).collect();
        let Some(&first) = parts.first() else {
            return (Resolved::Unresolved, Confidence::Guess);
        };

        let resolved: Vec<String> = match first {
            // `crate::a::b` — absolute from this crate's root, which is
            // exactly how `module_path_for` names things.
            "crate" => std::iter::once("crate".to_string())
                .chain(parts[1..].iter().map(|s| s.to_string()))
                .collect(),
            // `self::a` — relative to the current module.
            "self" => from_module
                .split("::")
                .map(|s| s.to_string())
                .chain(parts[1..].iter().map(|s| s.to_string()))
                .collect(),
            // `super::a` — one module up, per leading `super`.
            "super" => {
                let ups = parts.iter().take_while(|p| **p == "super").count();
                let mut base: Vec<String> =
                    from_module.split("::").map(|s| s.to_string()).collect();
                if base.len() < ups {
                    return (Resolved::Unresolved, Confidence::Guess);
                }
                base.truncate(base.len() - ups);
                base.extend(parts[ups..].iter().map(|s| s.to_string()));
                base
            }
            // A bare path is an external crate (`serde::Deserialize`) —
            // or, in a 2015-edition crate, a local module, which isn't
            // distinguishable without reading the edition. Treated as
            // external; a wrong-but-visible classification rather than a
            // fabricated internal edge.
            _ => return (Resolved::External(raw.module.clone()), Confidence::Exact),
        };

        let target = resolved.join("::");
        if ctx.modules.contains_key(&target) {
            return (Resolved::Module(target), Confidence::Exact);
        }
        // `use crate::store::Store` where `Store` is a *type inside*
        // `crate::store`, not a module — the last segment was already
        // split off as the member by imports.rs, but a nested path can
        // still overshoot (e.g. `crate::a::B::C`). Fall back to the
        // longest indexed prefix, one confidence tier down, the same way
        // Python's resolver handles a partially-indexed dotted path.
        let mut probe = resolved;
        while probe.len() > 1 {
            probe.pop();
            let prefix = probe.join("::");
            if ctx.modules.contains_key(&prefix) {
                return (Resolved::Module(prefix), Confidence::Likely);
            }
        }
        (Resolved::Unresolved, Confidence::Guess)
    }
}
