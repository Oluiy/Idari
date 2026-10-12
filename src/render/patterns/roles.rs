//! `explain`'s "what role does this symbol play" lines. Each role reuses
//! the same recipe wording as `map`, so the advice is identical wherever
//! it's shown. (`changes`' pattern notes live in `changes::conformance`.)

use crate::query::patterns::{DispatchVia, Patterns};

use super::behavioural::{
    describe_dispatch, dispatch_recipe, member_noun, membership_note, observer_audience,
    observer_recipe, recipe,
};
use super::confidence_tag;
use super::creational::{builder_recipe, singleton_recipe};
use super::idioms::table_recipe;
use super::structural::{adapter_recipe, facade_recipe};

/// Every role `qualified` plays, one line each.
pub fn role_of(qualified: &str, patterns: &Patterns) -> Vec<String> {
    let mut roles = Vec::new();
    family_roles(qualified, patterns, &mut roles);

    for s in &patterns.singletons {
        if s.class.qualified == qualified {
            roles.push(format!(
                "singleton — one shared instance. To use it: {}",
                singleton_recipe(s)
            ));
        } else if s.instance.qualified == qualified {
            roles.push(format!(
                "the one shared `{}` instance (singleton)",
                s.class.name
            ));
        }
    }
    for b in patterns
        .builders
        .iter()
        .filter(|b| b.at.qualified == qualified)
    {
        roles.push(format!(
            "builder — chain {}. To add an option: {}",
            b.chainable.join(", "),
            builder_recipe(b)
        ));
    }
    for a in patterns
        .adapters
        .iter()
        .filter(|a| a.at.qualified == qualified)
    {
        roles.push(format!(
            "adapter — adapts its `{}` field to `{}`{}. To adapt another: {}",
            a.adaptee_field,
            a.target.name,
            confidence_tag(a.confidence),
            adapter_recipe(a)
        ));
    }
    for f in patterns
        .facades
        .iter()
        .filter(|f| f.at.qualified == qualified)
    {
        roles.push(format!(
            "facade{} — to use it: {}",
            confidence_tag(f.confidence),
            facade_recipe(f)
        ));
    }
    for o in &patterns.observers {
        if o.subject.qualified == qualified {
            roles.push(format!(
                "observer subject{} — notifies {}. To add a listener: {}",
                confidence_tag(o.confidence),
                observer_audience(o),
                observer_recipe(o)
            ));
        } else if o
            .listener
            .as_ref()
            .is_some_and(|l| l.qualified == qualified)
        {
            roles.push(format!(
                "listener interface of `{}` (observer). To add one: {}",
                o.subject.name,
                observer_recipe(o)
            ));
        }
    }
    for d in &patterns.dispatch {
        if d.at.qualified == qualified {
            roles.push(format!(
                "command dispatch — {}. To add one: {}",
                describe_dispatch(d),
                dispatch_recipe(d)
            ));
        } else if d.handlers.iter().any(|h| h.qualified == qualified) {
            let how = match d.via {
                DispatchVia::Calls => "dispatched by",
                DispatchVia::Table => "registered in the lookup table",
            };
            roles.push(format!(
                "one of {} handlers {how} `{}`",
                d.handlers.len(),
                d.at.name
            ));
        }
    }
    for r in patterns
        .resources
        .iter()
        .filter(|r| r.at.qualified == qualified)
    {
        roles.push(format!(
            "scoped resource (RAII) — cleans up via {} when it goes out of scope{}",
            r.hook,
            confidence_tag(r.confidence)
        ));
    }
    for t in &patterns.tables {
        if t.of.qualified == qualified {
            roles.push(format!(
                "row type of a table-driven setup — {} rows in {} table(s). To add one: {}",
                t.entries,
                t.tables.len(),
                table_recipe(t)
            ));
        } else if let Some((_, n)) = t.tables.iter().find(|(s, _)| s.qualified == qualified) {
            roles.push(format!(
                "table-driven: holds {n} `{}` rows. To add one: {}",
                t.of.name,
                table_recipe(t)
            ));
        } else if t.hooks.iter().any(|h| h.qualified == qualified) {
            roles.push(format!(
                "used by `{}` rows (table-driven), not called directly",
                t.of.name
            ));
        }
    }
    roles
}

/// Adds the roles a symbol plays in families (base, member, factory) to `roles`.
fn family_roles(qualified: &str, patterns: &Patterns, roles: &mut Vec<String>) {
    for p in &patterns.families {
        let size = format!("{} {}", p.members.len(), member_noun(p.kind));
        let chooser = p
            .factory
            .as_ref()
            .map(|f| format!(", chosen by `{}`", f.at.name))
            .unwrap_or_default();
        if p.base.qualified == qualified {
            roles.push(format!(
                "base of a {} — {size}{chooser}. To add one: {}",
                p.kind.as_str(),
                recipe(p)
            ));
        } else if p.members.iter().any(|m| m.qualified == qualified) {
            roles.push(format!(
                "one of {size} of `{}` ({}){chooser}{}",
                p.base.name,
                p.kind.as_str(),
                membership_note(p.membership)
            ));
        } else if let Some(f) = p.factory.as_ref().filter(|f| f.at.qualified == qualified) {
            roles.push(format!(
                "factory for the `{}` {} — builds {} of its {} {}{}",
                p.base.name,
                p.kind.as_str(),
                f.arms,
                p.members.len(),
                member_noun(p.kind),
                confidence_tag(f.confidence)
            ));
        }
        if p.collected_by.iter().any(|c| c.qualified == qualified) {
            roles.push(format!(
                "registry: holds or takes the full list of `{}` {}",
                p.base.name,
                member_noun(p.kind)
            ));
        }
    }
}
