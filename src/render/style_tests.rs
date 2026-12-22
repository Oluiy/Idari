//! Tests for `render/style.rs`.

use super::{file_link, names};

#[test]
fn backtick_spans_are_coloured_and_text_is_kept() {
    let plain = |s: &str| {
        let mut out = String::new();
        let mut in_escape = false;
        for c in s.chars() {
            match (in_escape, c) {
                (false, '\x1b') => in_escape = true,
                (true, 'm') => in_escape = false,
                (false, c) => out.push(c),
                _ => {}
            }
        }
        out
    };
    for text in ["call `Foo` then `Bar`", "no names", "odd `one", "`a` b `c"] {
        assert_eq!(plain(&names(text)), text);
    }
    assert!(names("call `Foo`").contains('\x1b'));
}

#[test]
fn file_link_opens_the_file_and_shows_the_text() {
    let link = file_link(std::path::Path::new("/repo/my file.rs"), "my file.rs");
    assert_eq!(
        link,
        "\x1b]8;;file:///repo/my%20file.rs\x1b\\my file.rs\x1b]8;;\x1b\\"
    );
}
