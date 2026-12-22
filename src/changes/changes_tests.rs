//! Tests for `changes/` (the diff and its file comparison).

use super::files::same_ignoring_line_endings;

/// With `* text=auto`, git stores LF and a Windows checkout has CRLF:
/// not an edit (a real run once reported 843 "edited" files for 10).
#[test]
fn line_endings_alone_are_not_an_edit() {
    assert!(same_ignoring_line_endings("a\r\nb\r\n", "a\nb\n"));
    assert!(!same_ignoring_line_endings("a\r\nb\r\n", "a\nc\n"));
}
