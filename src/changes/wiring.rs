//! Startup wiring: the lines that register services, add middleware and map
//! routes (`builder.Services.AddScoped<IFoo, Foo>()`, `app.UseCors(...)`,
//! `app.MapControllers()`). They sit inside one big method (`Program.cs`),
//! so a symbol diff sees nothing, yet they change what the app does: a new
//! DI registration, CORS moved after rate limiting. Each edited file's
//! wiring lines are compared before and after, including their order.
//!
//! A wiring line is a call `.Add…(`, `.TryAdd…(`, `.Use…(` or `.Map…(`
//! (generic arguments allowed). To recognise another framework's spelling,
//! add its prefix to `WIRING_CALLS`.

use serde::Serialize;

/// Method-name prefixes of registration/middleware/route calls.
const WIRING_CALLS: &[&str] = &[".Add", ".TryAdd", ".Use", ".Map"];

/// Startup wiring (DI registrations, middleware) added or removed in one file.
#[derive(Serialize, Clone)]
pub struct WiringChange {
    pub file: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Middleware (`.Use…`) that is still there but runs in a different
    /// order: (before, after). Order decides e.g. whether CORS headers are
    /// set before a rate limiter rejects a request.
    pub reordered: Option<(Vec<String>, Vec<String>)>,
}

/// Wiring differences between two versions of one file, if any.
pub fn compare(file: &str, old: &str, new: &str) -> Option<WiringChange> {
    let (before, after) = (wiring_lines(old), wiring_lines(new));
    let added: Vec<String> = after
        .iter()
        .filter(|l| !before.contains(l))
        .cloned()
        .collect();
    let removed: Vec<String> = before
        .iter()
        .filter(|l| !after.contains(l))
        .cloned()
        .collect();

    let (old_mw, new_mw) = (middleware(&before), middleware(&after));
    let kept_old: Vec<String> = old_mw
        .iter()
        .filter(|m| new_mw.contains(m))
        .cloned()
        .collect();
    let kept_new: Vec<String> = new_mw
        .iter()
        .filter(|m| old_mw.contains(m))
        .cloned()
        .collect();
    let reordered = (kept_old != kept_new).then(|| moved_window(&kept_old, &kept_new));

    (!added.is_empty() || !removed.is_empty() || reordered.is_some()).then(|| WiringChange {
        file: file.to_string(),
        added,
        removed,
        reordered,
    })
}

/// Wiring calls, one per line, whitespace-trimmed, comments skipped.
fn wiring_lines(src: &str) -> Vec<String> {
    src.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//") && !l.starts_with('*') && !l.starts_with('#'))
        .filter(|l| WIRING_CALLS.iter().any(|c| call_at(l, c).is_some()))
        .map(str::to_string)
        .collect()
}

/// The called name after `prefix` in `line` (`UseCors` for `.Use`), when
/// it's a real call: an uppercase letter follows, then `(` or `<`.
fn call_at(line: &str, prefix: &str) -> Option<String> {
    line.match_indices(prefix).find_map(|(i, _)| {
        let rest = &line[i + 1..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let upper = name[prefix.len() - 1..].starts_with(|c: char| c.is_uppercase());
        let called = rest[name.len()..].starts_with(['(', '<']);
        (upper && called).then_some(name)
    })
}

/// Just the stretch that changed: the common start and end are cut, so
/// `A → B → C → D` becoming `A → C → B → D` reads `B → C` / `C → B`.
fn moved_window(old: &[String], new: &[String]) -> (Vec<String>, Vec<String>) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (
        old[start..old.len() - end].to_vec(),
        new[start..new.len() - end].to_vec(),
    )
}

/// The `.Use…` middleware names, in order.
fn middleware(lines: &[String]) -> Vec<String> {
    lines.iter().filter_map(|l| call_at(l, ".Use")).collect()
}

#[cfg(test)]
#[path = "wiring_tests.rs"]
mod tests;
