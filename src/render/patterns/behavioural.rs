//! Behavioural: how objects share work. Strategy families, Observer,
//! Command dispatch.

use crate::graph::Confidence;
use crate::query::patterns::{
    Convention, Dispatch, DispatchVia, Observer, Pattern, PatternKind, Patterns,
};

use super::super::style::{styled, DIM};
use super::{confidence_tag, location, preview};

/// The behavioural section: families, observers and dispatch.
pub(super) fn render(p: &Patterns) -> String {
    let mut out = String::new();
    // Shared interfaces aren't swapped at runtime: listed under Idioms.
    for f in p
        .families
        .iter()
        .filter(|f| f.kind != PatternKind::SharedInterface)
    {
        out.push_str(&family_block(f));
    }
    for o in &p.observers {
        out.push_str(&observer_block(o));
    }
    for d in &p.dispatch {
        out.push_str(&dispatch_block(d));
    }
    out
}

/// What a family's members are called ("implementations", "subclasses").
pub(super) fn member_noun(kind: PatternKind) -> &'static str {
    match kind {
        PatternKind::Strategy | PatternKind::SharedInterface => "implementations",
        PatternKind::Hierarchy => "subclasses",
    }
}

/// Explains a `Likely` family in place: Go membership comes from matching
/// method sets, not a declaration, and the reader should know that.
pub(super) fn membership_note(c: Confidence) -> String {
    if c == Confidence::Exact {
        return String::new();
    }
    format!(
        "{} {}",
        confidence_tag(c),
        styled(DIM, "(matched by method set; Go declares nothing)")
    )
}

/// One family: its base, members, where they're chosen, and how to add one.
pub(super) fn family_block(p: &Pattern) -> String {
    let mut out = format!(
        "  {}: {} {} of `{}` {}{}\n",
        p.kind.as_str(),
        p.members.len(),
        member_noun(p.kind),
        p.base.name,
        location(&p.base.file, p.base.line),
        membership_note(p.membership)
    );
    let names: Vec<&str> = p.members.iter().map(|m| m.name.as_str()).collect();
    out.push_str(&format!("    {}\n", preview(&names)));
    if let Some(f) = &p.factory {
        out.push_str(&format!(
            "    chosen by `{}` {}{}\n",
            f.at.name,
            location(&f.at.file, f.at.line),
            confidence_tag(f.confidence)
        ));
        if !f.missing.is_empty() {
            out.push_str(&format!(
                "    `{}` never builds: {} — new and not wired in yet, or built elsewhere?\n",
                f.at.name,
                f.missing.join(", ")
            ));
        }
    }
    if !p.collected_by.is_empty() {
        let holders: Vec<String> = p
            .collected_by
            .iter()
            .map(|c| format!("`{}`", c.name))
            .collect();
        // Only "holds or takes a list" is known: whether every member then
        // runs (observer) or one gets picked from it isn't in the graph.
        let verb = if holders.len() == 1 {
            "holds or takes"
        } else {
            "hold or take"
        };
        out.push_str(&format!(
            "    registry: {} {verb} the full list of them\n",
            holders.join(", ")
        ));
    }
    out.push_str(&format!("    to add one: {}\n\n", recipe(p)));
    out
}

/// The "how does this codebase extend here" answer. It says only what the
/// edges show: every step a new member needs, or it never runs.
pub fn recipe(p: &Pattern) -> String {
    let verb = match p.kind {
        PatternKind::Strategy | PatternKind::SharedInterface => "implement",
        PatternKind::Hierarchy => "subclass",
    };
    let place = match &p.convention {
        Some(Convention::FilePerMember(dir)) => {
            format!(" in a new file under {dir}/ (one file each, like the rest)")
        }
        Some(Convention::ModulePerMember(dir)) => {
            format!(" in a new module folder under {dir}/ (one folder each, like the rest)")
        }
        None => String::new(),
    };
    let mut steps = vec![format!("{verb} `{}`{place}", p.base.name)];
    if let Some(f) = &p.factory {
        steps.push(format!(
            "wire it into `{}` ({}:{})",
            f.at.name, f.at.file, f.at.line
        ));
    }
    if let Some(r) = p
        .registered_in
        .as_ref()
        .filter(|r| p.factory.as_ref().map(|f| &f.at.qualified) != Some(&r.qualified))
    {
        steps.push(format!("add it to `{}` ({}:{})", r.name, r.file, r.line));
    }
    steps.join(", then ")
}

/// How to add a listener to this observer.
pub(super) fn observer_recipe(o: &Observer) -> String {
    let what = match &o.listener {
        Some(l) => format!("implement `{}` and register it", l.name),
        None => "register a callback".to_string(),
    };
    format!(
        "{what} with `{}.{}`; don't call it directly",
        o.subject.name, o.subscribe.name
    )
}

/// Who gets notified: "`Listener`s" (typed), or "the callbacks in `subs`".
pub(super) fn observer_audience(o: &Observer) -> String {
    match (&o.listener, &o.list_field) {
        (Some(l), _) => format!("`{}`s", l.name),
        (None, Some(field)) => format!("the callbacks in `{field}`"),
        (None, None) => "its listeners".to_string(),
    }
}

/// One observer: subject, how listeners sign up, known listeners.
fn observer_block(o: &Observer) -> String {
    let known = if o.listeners.is_empty() {
        String::new()
    } else {
        let names: Vec<&str> = o.listeners.iter().map(String::as_str).collect();
        format!("    listeners: {}\n", preview(&names))
    };
    format!(
        "  observer: `{}` notifies {} — subscribe with `{}`, notify with `{}` {}{}\n{known}    \
         to add a listener: {}\n\n",
        o.subject.name,
        observer_audience(o),
        o.subscribe.name,
        o.notify.name,
        location(&o.subject.file, o.subject.line),
        confidence_tag(o.confidence),
        observer_recipe(o)
    )
}

/// One dispatch point: where it happens and the handlers it picks between.
fn dispatch_block(d: &Dispatch) -> String {
    // Laid out one module each: the module names *are* the command names.
    let names: Vec<&str> = d
        .handlers
        .iter()
        .map(|h| match d.parent {
            Some(_) => h
                .qualified
                .rsplit(['.', ':', '/'])
                .nth(1)
                .unwrap_or(&h.name),
            None => h.name.as_str(),
        })
        .collect();
    format!(
        "  command dispatch: {} {}{}\n    {}\n    to add one: {}\n\n",
        describe_dispatch(d),
        location(&d.at.file, d.at.line),
        confidence_tag(d.confidence),
        preview(&names),
        dispatch_recipe(d)
    )
}

/// "`main` routes to 5 `run` handlers, one module each under crate::cli"
/// or "lookup table `COMMANDS` holds 4 handlers, called by key".
pub(super) fn describe_dispatch(d: &Dispatch) -> String {
    let named = d
        .handler
        .as_ref()
        .map(|h| format!("`{h}` "))
        .unwrap_or_default();
    let layout = d
        .parent
        .as_ref()
        .map(|p| format!(", one module each under {p}"))
        .unwrap_or_default();
    match d.via {
        DispatchVia::Calls => format!(
            "`{}` routes to {} {named}handlers{layout}",
            d.at.name,
            d.handlers.len()
        ),
        DispatchVia::Table => format!(
            "lookup table `{}` holds {} {named}handlers{layout}, called by key",
            d.at.name,
            d.handlers.len()
        ),
    }
}

/// How to add a handler to this dispatch.
pub(super) fn dispatch_recipe(d: &Dispatch) -> String {
    let write = match (&d.parent, &d.handler) {
        (Some(p), Some(h)) => format!("a new module under {p} with its own `{h}`"),
        (None, Some(h)) => format!("a new `{h}` function"),
        _ => "the new handler".to_string(),
    };
    let wire = match d.via {
        DispatchVia::Calls => "a branch for it in",
        DispatchVia::Table => "an entry for it in",
    };
    format!(
        "{write}, then {wire} `{}` ({}:{})",
        d.at.name, d.at.file, d.at.line
    )
}
