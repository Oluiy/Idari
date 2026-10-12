//! `idari tour` rendering: one page per service, entry points grouped by
//! the type declaring them, each on one line with what it reaches.

use anyhow::Result;

use crate::query::tour::{Entry, Tour};

use super::style::{styled, ATTENTION, DIM, EFFECT, HEADING, HTTP, KIND, NAME, PATH, RECIPE};

/// The tour as JSON.
pub fn tour_json(tour: &Tour) -> Result<String> {
    Ok(serde_json::to_string_pretty(tour)?)
}

/// The tour as text: services, then each entry point on one line.
pub fn tour_dev(tour: &Tour) -> String {
    if tour.services.is_empty() {
        return "No entry points found: no HTTP route attributes, message handlers, or \
                `main`. (Routes registered by string at runtime aren't visible to Idari.)\n"
            .to_string();
    }
    let mut out = format!(
        "{}\n{}\n\n",
        styled(HEADING, "Tour: where requests enter, and what each one reaches"),
        styled(DIM, "entry → the code it calls (interfaces followed to implementations) · effects · creates · called from frontend [http]")
    );
    for s in &tour.services {
        let count: usize = s.groups.iter().map(|g| g.entries.len()).sum();
        out.push_str(&format!(
            "{} ({count} entry point{})\n",
            styled(ATTENTION, &s.name),
            if count == 1 { "" } else { "s" }
        ));
        for g in &s.groups {
            out.push_str(&format!(
                "  {} {}\n",
                styled(NAME, &g.owner),
                styled(PATH, &g.file)
            ));
            for e in &g.entries {
                out.push_str(&entry_line(e));
            }
        }
        out.push('\n');
    }
    out
}

/// One entry point: trigger, name, what it reaches, effects, frontend callers.
fn entry_line(e: &Entry) -> String {
    let mut line = format!(
        "    {} {}",
        styled(KIND, &format!("[{}]", e.trigger)),
        styled(NAME, &e.name)
    );
    if !e.reaches.is_empty() {
        let more = if e.more_reached > 0 {
            format!(", +{}", e.more_reached)
        } else {
            String::new()
        };
        line.push_str(&format!(
            " {} {}{more}",
            styled(DIM, "→"),
            styled(RECIPE, &e.reaches.join(", "))
        ));
    }
    if !e.effects.is_empty() {
        line.push_str(&format!(
            " · {} {}",
            styled(EFFECT, &e.effects.join(", ")),
            styled(DIM, "[likely]")
        ));
    }
    if !e.creates.is_empty() {
        line.push_str(&format!(" · creates {}", e.creates.join(", ")));
    }
    if !e.called_from.is_empty() {
        line.push_str(&format!(
            " · called from frontend: {} {}",
            styled(NAME, &e.called_from.join(", ")),
            styled(HTTP, "[http]")
        ));
    }
    line.push('\n');
    line
}
