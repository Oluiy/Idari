//! Side effects a symbol has: file, network, database, and so on.

use serde::Serialize;

/// Syntactic side-effect flags (ARCHITECTURE.md §4.1). Detected by a
/// per-language, best-effort call-name heuristic — not proof, but useful
/// signal for `explain`. Stored as a sorted comma-joined string; small and
/// stable enough that a real bitflag type isn't worth it yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EffectSet {
    pub io: bool,
    pub net: bool,
    pub db: bool,
    pub env: bool,
    pub process: bool,
    pub global_mut: bool,
}

impl EffectSet {
    /// Human labels of the effects present, in a fixed order. The one
    /// vocabulary `explain`, `changes` and effect tracing all share.
    pub fn labels(&self) -> Vec<&'static str> {
        [
            (self.io, "file I/O"),
            (self.net, "network"),
            (self.db, "database"),
            (self.env, "environment"),
            (self.process, "subprocess"),
            (self.global_mut, "mutates globals"),
        ]
        .into_iter()
        .filter_map(|(on, label)| on.then_some(label))
        .collect()
    }

    /// The effects as a comma-separated list (`io,db`), how they're stored.
    pub fn to_db_string(&self) -> String {
        let mut parts = Vec::new();
        if self.io {
            parts.push("io");
        }
        if self.net {
            parts.push("net");
        }
        if self.db {
            parts.push("db");
        }
        if self.env {
            parts.push("env");
        }
        if self.process {
            parts.push("process");
        }
        if self.global_mut {
            parts.push("global_mut");
        }
        parts.join(",")
    }

    pub fn from_db_string(s: &str) -> Self {
        let mut e = EffectSet::default();
        for part in s.split(',') {
            match part {
                "io" => e.io = true,
                "net" => e.net = true,
                "db" => e.db = true,
                "env" => e.env = true,
                "process" => e.process = true,
                "global_mut" => e.global_mut = true,
                _ => {}
            }
        }
        e
    }
}
