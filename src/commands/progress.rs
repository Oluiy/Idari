//! The spinner shown during long-running work.
//!
//! Updated at real phase boundaries (scan done, extraction starting) so
//! what it says is true when it says it, not decoration. Hidden entirely
//! when stderr isn't a terminal, so CI logs and piped output never get
//! spinner frames mixed in — the same rule `anstream` applies to color.

use std::io::IsTerminal;
use std::time::Duration;

use indicatif::{ProgressBar, ProgressStyle};

/// A progress spinner on a terminal; a silent one when output is piped.
pub(super) fn spinner() -> ProgressBar {
    let bar = if std::io::stderr().is_terminal() {
        ProgressBar::new_spinner()
    } else {
        ProgressBar::hidden()
    };
    if let Ok(style) = ProgressStyle::with_template("{spinner:.cyan} {msg}") {
        bar.set_style(style);
    }
    bar.enable_steady_tick(Duration::from_millis(100));
    bar
}
