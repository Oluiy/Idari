//! Which files were edited, added or removed between the two sides.

use std::collections::{HashMap, HashSet};

use crate::testcode::is_test_code;

use super::facts::Snapshot;
use super::sources::SourceFile;
use super::symbols::SymbolDiff;

/// Source files on both sides whose content differs, sorted. Line endings
/// are ignored: with `* text=auto`, git stores LF while a Windows checkout
/// has CRLF, and that isn't an edit (it once reported 843 edited files
/// when git saw 10).
pub(super) fn edited(old: &[SourceFile], new: &[SourceFile]) -> Vec<String> {
    let old_content = contents(old);
    let mut edited: Vec<String> = new
        .iter()
        .filter(|f| {
            old_content
                .get(f.path.as_str())
                .is_some_and(|old| !same_ignoring_line_endings(old, &f.content))
        })
        .map(|f| f.path.clone())
        .collect();
    edited.sort();
    edited
}

/// Each file's content, by path.
pub(super) fn contents(files: &[SourceFile]) -> HashMap<&str, &str> {
    files
        .iter()
        .map(|f| (f.path.as_str(), f.content.as_str()))
        .collect()
}

/// Files that appeared or disappeared.
pub(super) struct FileLists {
    /// Every new file, including ones that also added symbols.
    pub(super) entirely_new: Vec<String>,
    /// New files that added no symbols, so `added` doesn't mention them.
    pub(super) new: Vec<String>,
    pub(super) removed: Vec<String>,
    /// New and removed test files, whose symbols are hidden by default.
    pub(super) new_tests: Vec<String>,
    pub(super) removed_tests: Vec<String>,
}

/// Splits the files that appeared or disappeared into the lists the report
/// shows. A file already shown through an added, removed or moved symbol
/// isn't listed again.
pub(super) fn appeared_or_gone(
    old: &Snapshot,
    new: &Snapshot,
    symbols: &SymbolDiff,
    include_tests: bool,
) -> FileLists {
    let covered_new: HashSet<&str> = symbols
        .added
        .iter()
        .map(|f| f.file.as_str())
        .chain(symbols.moved.iter().map(|(f, _)| f.file.as_str()))
        .collect();
    let covered_removed: HashSet<&str> = symbols
        .removed
        .iter()
        .map(|f| f.file.as_str())
        .chain(symbols.moved.iter().map(|(_, old_file)| old_file.as_str()))
        .collect();
    let mut entirely_new = only_in(&new.files, &old.files);
    entirely_new.sort();
    // A test file's symbols were filtered out, so it would otherwise land
    // in "no symbols detected", which is false: they're hidden.
    let hidden_test = |f: &String| !include_tests && is_test_code(f, "");
    let (new_tests, new_files): (Vec<String>, Vec<String>) = entirely_new
        .iter()
        .filter(|f| !covered_new.contains(f.as_str()))
        .cloned()
        .partition(hidden_test);
    let (removed_tests, removed): (Vec<String>, Vec<String>) = only_in(&old.files, &new.files)
        .into_iter()
        .filter(|f| !covered_removed.contains(f.as_str()))
        .partition(hidden_test);
    FileLists {
        entirely_new,
        new: new_files,
        removed,
        new_tests,
        removed_tests,
    }
}

/// Equal text, treating CRLF and LF line endings as the same.
pub(super) fn same_ignoring_line_endings(a: &str, b: &str) -> bool {
    a == b || a.lines().eq(b.lines())
}

/// Items in `a` that aren't in `b`.
pub(super) fn only_in(a: &HashSet<String>, b: &HashSet<String>) -> Vec<String> {
    a.difference(b).cloned().collect()
}
