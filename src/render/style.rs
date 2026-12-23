//! Shared color/formatting helpers for the CLI's `dev`-tier renderers.
//!
//! Colors are embedded as raw ANSI escapes in the strings these renderers
//! return; `main.rs` prints through `anstream`'s `println!`/`print!` (not
//! `std`'s) — a drop-in replacement that auto-detects a non-TTY
//! destination or `NO_COLOR` and strips the escapes, so piping to a file,
//! `grep`, or a CI log always gets plain text, never raw escape-code
//! garbage. Every color here decorates a textual signal that's already
//! present (`[likely]`, `[guess]`, the word "removed") — never the *only*
//! carrier of information, since color is exactly what disappears first
//! (stripped output, colorblindness, a terminal with a clashing theme).

use anstyle::{AnsiColor, Style};

/// Added code (see the palette table below for every colour's meaning).
pub const ADDED: Style = AnsiColor::Green.on_default();
/// Removed code.
pub const REMOVED: Style = AnsiColor::Red.on_default();
/// Moved code.
pub const MOVED: Style = AnsiColor::Yellow.on_default();
/// Side effects (database, network, …).
pub const EFFECT: Style = AnsiColor::Magenta.on_default();
/// What a symbol is (method, class).
pub const KIND: Style = AnsiColor::Cyan.on_default();
/// Notes and explanations.
pub const DIM: Style = Style::new().dimmed();
/// The `[guess]` tag.
pub const GUESS: Style = AnsiColor::Red.on_default();
/// The `[likely]` tag.
pub const LIKELY: Style = AnsiColor::Yellow.on_default();
/// Section headings: where the eye lands first.
pub const HEADING: Style = Style::new().bold().underline();
/// Something to act on before merging (new endpoint, rewired startup).
pub const ATTENTION: Style = AnsiColor::BrightYellow.on_default().bold();
/// Symbol names: the thing a line is about.
pub const NAME: Style = AnsiColor::BrightCyan.on_default().bold();
/// File paths and locations: secondary, but easy to spot.
pub const PATH: Style = AnsiColor::Blue.on_default();
/// Counts (`28 uses`, `1051 lines`): the number that ranks a row.
pub const COUNT: Style = Style::new().bold();
/// A design pattern's name (`factory:`, `singleton:`).
pub const PATTERN: Style = AnsiColor::BrightMagenta.on_default().bold();
/// Advice to act on (`to add one: …`, `to use it: …`).
pub const RECIPE: Style = AnsiColor::Green.on_default();
/// The `[http]` tag: a link across the network, matched by URL only.
pub const HTTP: Style = AnsiColor::BrightBlue.on_default().bold();

// The palette, one meaning per colour, same in every command:
//   HEADING   bold underline   section titles
//   NAME      bright cyan      symbol names (and any `name` in backticks)
//   KIND      cyan             what a symbol is (method, class)
//   PATH      blue             files and file:line locations
//   COUNT     bold             numbers that rank a row
//   PATTERN   bright magenta   design-pattern names
//   RECIPE    green            what to do ("to add one: …")
//   ATTENTION bright yellow    review first (new endpoints, rewiring)
//   ADDED / REMOVED / MOVED    green / red / yellow
//   LIKELY / GUESS             yellow / red confidence tags
//   EFFECT    magenta          side effects
//   HTTP      bright blue      `[http]` frontend-to-backend links
//   DIM                        notes and explanations

/// `text` wrapped in `style`'s colour codes (stripped later when output isn't a terminal).
pub fn styled(style: Style, text: &str) -> String {
    format!("{}{text}{}", style.render(), style.render_reset())
}

/// Every `` `name` `` span in `text` in the NAME colour. Renderers write
/// names in backticks; this makes them stand out everywhere at once.
pub fn names(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut parts = text.split('`');
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    let rest: Vec<&str> = parts.collect();
    // An odd count of backticks leaves the last span unclosed: kept as is.
    for (i, part) in rest.iter().enumerate() {
        let closed = i % 2 == 0 && i + 1 < rest.len();
        if closed {
            out.push_str(&styled(NAME, &format!("`{part}`")));
        } else if i % 2 == 0 {
            out.push('`');
            out.push_str(part);
        } else {
            out.push_str(part);
        }
    }
    out
}

/// Keeps only the last `keep` dot-separated segments of a qualified name,
/// prefixed with `…` when something was cut. For dense list views (`map`,
/// `changes`) where a full C#/Java qualified name (namespace + class +
/// member easily runs 80+ characters) would make every line wrap and the
/// whole list unreadable — `explain`'s single-symbol view always shows the
/// full name unshortened, since there only one symbol is on screen and the
/// full path is exactly what's being asked for.
pub fn short_qualified(qualified: &str, keep: usize) -> String {
    let parts: Vec<&str> = qualified.split('.').collect();
    if parts.len() <= keep {
        return qualified.to_string();
    }
    format!("…{}", parts[parts.len() - keep..].join("."))
}

/// Splits a list into what to show and how many were hidden. The caller
/// must print the hidden count somewhere — never a silent cut, same "never
/// hide what you're unsure about" instinct as `Confidence`, applied here to
/// "never hide that there's more data than what's on screen."
pub fn truncate<T>(items: &[T], limit: usize) -> (&[T], usize) {
    if items.len() <= limit {
        (items, 0)
    } else {
        (&items[..limit], items.len() - limit)
    }
}

/// `text` as a link that opens `abs_path` when clicked, in terminals that
/// support it. Others show plain `text`; piped output drops the link codes.
pub fn file_link(abs_path: &std::path::Path, text: &str) -> String {
    let mut url = String::from("file://");
    for b in abs_path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    format!("\x1b]8;;{url}\x1b\\{text}\x1b]8;;\x1b\\")
}

#[cfg(test)]
#[path = "style_tests.rs"]
mod tests;
