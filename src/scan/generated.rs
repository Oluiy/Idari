//! Generated code: files a tool writes, not a person. Indexing them fills
//! `map` with noise (EF migrations are the "largest files", their
//! `Down`/`BuildModel` methods "possibly dead") and nobody edits them by
//! hand, so they're skipped by both `index` and `changes`.
//!
//! To skip another generator's output, add its directory or file suffix.

/// Directories holding only generated or build output, at any depth. Also
/// migration history (EF `Migrations`, Django `migrations`): run by the
/// framework in order, never called by code, and never edited once applied.
const GENERATED_DIRS: &[&str] = &["Migrations", "migrations", "obj", "bin"];

/// Directory sequences that are migration history: Alembic keeps its
/// revisions in `alembic/versions/` (a bare `versions` dir can be anything).
const GENERATED_PATHS: &[&str] = &["alembic/versions/"];

/// File-name endings of generated sources.
const GENERATED_SUFFIXES: &[&str] = &[
    ".Designer.cs",
    ".designer.cs",
    ".g.cs",
    ".g.i.cs",
    ".generated.cs",
    ".AssemblyInfo.cs",
    "ModelSnapshot.cs",
    ".pb.go",
    "_generated.go",
    ".generated.ts",
];

/// Is `path` (repo-relative, forward slashes) generated?
pub fn is_generated(path: &str) -> bool {
    let mut parts = path.split('/');
    let file = parts.next_back().unwrap_or("");
    parts.any(|dir| GENERATED_DIRS.contains(&dir))
        || GENERATED_SUFFIXES.iter().any(|s| file.ends_with(s))
        || GENERATED_PATHS
            .iter()
            .any(|p| path.starts_with(p) || path.contains(&format!("/{p}")))
}

#[cfg(test)]
#[path = "generated_tests.rs"]
mod tests;
