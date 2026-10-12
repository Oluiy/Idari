//! Creational: how objects get created. Factory, Singleton, Builder.

use crate::query::patterns::{Builder, Pattern, Patterns, Singleton};

use super::{confidence_tag, location, preview};

/// The creational section: factories, singletons and builders.
pub(super) fn render(p: &Patterns) -> String {
    let mut out = String::new();
    for f in &p.families {
        out.push_str(&factory_line(f));
    }
    for s in &p.singletons {
        out.push_str(&singleton_block(s));
    }
    for b in &p.builders {
        out.push_str(&builder_block(b));
    }
    out
}

/// A family's factory, as a one-line pointer; the family itself (members,
/// full recipe) is listed under Behavioural.
fn factory_line(f: &Pattern) -> String {
    let Some(factory) = &f.factory else {
        return String::new();
    };
    format!(
        "  factory: `{}` builds {} of {} `{}` implementations {}{}\n    \
         to add one: see the `{}` strategy family below\n\n",
        factory.at.name,
        factory.arms,
        f.members.len(),
        f.base.name,
        location(&factory.at.file, factory.at.line),
        confidence_tag(factory.confidence),
        f.base.name
    )
}

/// How to use this singleton.
pub(super) fn singleton_recipe(s: &Singleton) -> String {
    let get = if s.lazy {
        format!("call `{}()`", s.instance.name)
    } else {
        format!("use `{}`", s.instance.name)
    };
    format!(
        "{get} ({}:{}); don't create another `{}`",
        s.instance.file, s.instance.line, s.class.name
    )
}

/// One singleton: its type and how its instance is created.
fn singleton_block(s: &Singleton) -> String {
    let how = if s.lazy {
        format!("created on first use by `{}()`", s.instance.name)
    } else {
        let via = s
            .constructor
            .as_ref()
            .map(|c| format!(", built by `{}`", c.name))
            .unwrap_or_default();
        format!("`{}`{via}", s.instance.name)
    };
    format!(
        "  singleton: `{}` has one shared instance, {how} {}\n    to use it: {}\n\n",
        s.class.name,
        location(&s.class.file, s.class.line),
        singleton_recipe(s)
    )
}

/// How to add a step to this builder.
pub(super) fn builder_recipe(b: &Builder) -> String {
    format!(
        "add a method on `{}` that returns `{}`, so it chains like the rest",
        b.at.name, b.at.name
    )
}

/// One builder: its chainable steps and how it finishes.
fn builder_block(b: &Builder) -> String {
    let chain: Vec<&str> = b.chainable.iter().map(String::as_str).collect();
    let finish: Vec<&str> = b.finishers.iter().map(String::as_str).collect();
    let start = b
        .created_by
        .as_ref()
        .map(|c| format!("start with `{}`, ", c.name))
        .unwrap_or_default();
    format!(
        "  builder: `{}` {}\n    {start}chain {}, finish with {}\n    to add an option: {}\n\n",
        b.at.name,
        location(&b.at.file, b.at.line),
        preview(&chain),
        if finish.is_empty() {
            "—".to_string()
        } else {
            preview(&finish)
        },
        builder_recipe(b)
    )
}
