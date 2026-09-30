//! Shared "is this test code" heuristic, used to keep test fixtures out of
//! `map`'s hotspots/dead-code and `changes`' diff by default (both take
//! `--include-tests` to opt back in). Path- and qualified-name-based, not
//! an attribute the extractors tag themselves: it needs to work for every
//! supported language today without a per-language `#[test]`/`@Test`/`it()`
//! detector, and the conventions below already catch the common case —
//! test files/dirs, language-specific naming, and Rust's `mod tests`
//! (which shows up as a `tests` segment in the qualified name, not the
//! file path). Heuristic like everything else here: a file that merely
//! contains the word "test" in an unconventional spot can slip through.

/// Whether a file or symbol is test code, by path (`tests/`, `_test.go`, `.spec.ts`, …) or name.
pub fn is_test_code(file: &str, qualified: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    if lower.split('/').any(|seg| {
        matches!(
            seg,
            "test" | "tests" | "__tests__" | "spec" | "testdata" | "fixtures" | "__fixtures__"
        )
    }) {
        return true;
    }
    let file_name = file.rsplit('/').next().unwrap_or(file);
    let stem = file_name.rsplit_once('.').map_or(file_name, |(s, _)| s);
    let stem_lower = stem.to_ascii_lowercase();
    if stem_lower.starts_with("test_")
        || stem_lower.ends_with("_test")
        || stem_lower == "tests"
        || stem_lower.ends_with("_tests") // Rust `#[path]` test modules
        || stem_lower.ends_with(".test")
        || stem_lower.ends_with(".spec")
    {
        return true; // Go, Python, JS/TS conventions
    }
    // Java/C#: PascalCase suffix, checked case-sensitively so a name that
    // merely contains "test" in lowercase doesn't false-positive.
    if stem.ends_with("Test") || stem.ends_with("Tests") {
        return true;
    }
    // Rust's `mod tests { ... }` carries no filename signal at all — only
    // the qualified name does, e.g. `crate::cli::drill::tests::sample`.
    qualified
        .split([':', '.'])
        .any(|seg| seg == "test" || seg == "tests")
}

#[cfg(test)]
#[path = "testcode_tests.rs"]
mod tests;
