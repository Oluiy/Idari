//! Colours for `--help`: clap's own parts (`STYLES`) and the hand-written
//! example blocks (`colored`), so commands, placeholders and comments stand out.
use anstyle::{AnsiColor, Style};
use clap::builder::styling::Styles;

/// Example-block headings (`EXAMPLES:`).
const TITLE: Style = Style::new().bold().underline();
/// The `idari …` commands in examples.
const COMMAND: Style = AnsiColor::BrightCyan.on_default().bold();
/// Placeholders like `<symbol>`.
const PLACEHOLDER: Style = AnsiColor::Cyan.on_default();
/// The `# …` explanations after each example.
const COMMENT: Style = Style::new().dimmed();

/// clap's own parts: `Usage:`, `Commands:`, `--flag`, `<PATH>`, errors.
pub const STYLES: Styles = Styles::styled()
    .header(TITLE)
    .usage(TITLE)
    .literal(COMMAND)
    .placeholder(PLACEHOLDER)
    .valid(AnsiColor::Green.on_default())
    .invalid(AnsiColor::Yellow.on_default().bold())
    .error(AnsiColor::Red.on_default().bold());

/// An example block (`after_help`), coloured by its layout: a line ending
/// in `:` with no indent is a title; an `idari …` line is a command, with
/// its `# comment` dimmed.
pub fn colored(text: &str) -> String {
    text.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            let indent = &line[..line.len() - trimmed.len()];
            if indent.is_empty() && trimmed.ends_with(':') {
                return paint(TITLE, trimmed);
            }
            if !trimmed.starts_with("idari") {
                return line.to_string();
            }
            match trimmed.split_once('#') {
                Some((cmd, comment)) => format!(
                    "{indent}{}{}",
                    paint(COMMAND, cmd),
                    paint(COMMENT, &format!("#{comment}"))
                ),
                None => format!("{indent}{}", paint(COMMAND, trimmed)),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` wrapped in `style`'s colour codes.
fn paint(style: Style, text: &str) -> String {
    format!("{}{text}{}", style.render(), style.render_reset())
}
