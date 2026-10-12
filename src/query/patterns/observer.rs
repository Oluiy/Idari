//! **Observer** (Behavioural): a subject keeps a list of listeners, lets
//! them subscribe, and notifies every one of them.
//!
//! Rule, all three on one type (the *subject*):
//! 1. it holds a list of an interface/base `I` (a field typed as a
//!    collection of `I`: the `Collects` edge),
//! 2. one of its methods takes an `I` parameter (*subscribe*: `I`'s name
//!    appears in that method's signature),
//! 3. another of its methods calls one of `I`'s methods (*notify*), seen as
//!    a resolved edge or as an untyped-receiver call by name (`o.Update()`
//!    on each element of the list).
//!
//! Without all three it's only a registry (a list of `I`, reported on the
//! Strategy family), since whether the list is notified or searched isn't
//! known.
//!
//! Untyped rule, for code with no listener type (plain Python/JS callbacks):
//! one method adds to a field of the subject (`subscribes:<field>`) and
//! another loops over that same field (`notifies:<field>`), as tagged by
//! `lang::bodies`. Reported `Likely`, since it's read from the body's shape.

use std::collections::HashSet;

use serde::Serialize;

use crate::graph::{Confidence, EdgeKind, Symbol, SymbolKind};

use super::context::{Ctx, SymbolRef};
use super::family::Pattern;

/// A subject that listeners sign up to, to be told when something happens.
#[derive(Serialize, Clone)]
pub struct Observer {
    pub subject: SymbolRef,
    /// The listener interface (`I`); `None` for untyped callbacks.
    pub listener: Option<SymbolRef>,
    /// The field holding the listeners, when known from the body.
    pub list_field: Option<String>,
    pub subscribe: SymbolRef,
    pub notify: SymbolRef,
    /// Known listener implementations, when `I` is a detected family.
    pub listeners: Vec<String>,
    pub confidence: Confidence,
}

/// Finds observers, typed (listener interfaces) and untyped (callbacks).
pub(super) fn detect(cx: &Ctx, families: &[Pattern]) -> Vec<Observer> {
    let mut out = typed(cx, families);
    let found: HashSet<String> = out.iter().map(|o| o.subject.qualified.clone()).collect();
    out.extend(
        untyped(cx)
            .into_iter()
            .filter(|o| !found.contains(&o.subject.qualified)),
    );
    out.sort_by(|a, b| a.subject.qualified.cmp(&b.subject.qualified));
    out
}

/// The untyped rule: `subscribes:F` and `notifies:F` on two methods of one type.
fn untyped(cx: &Ctx) -> Vec<Observer> {
    let tagged = |m: &Symbol, prefix: &str| -> Vec<String> {
        m.attrs
            .iter()
            .filter_map(|a| a.name.strip_prefix(prefix).map(str::to_string))
            .collect()
    };
    cx.symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Class && cx.keep(s))
        .filter_map(|subject| {
            let methods = cx.methods(&subject.id);
            methods.iter().find_map(|subscribe| {
                tagged(subscribe, "subscribes:")
                    .into_iter()
                    .find_map(|field| {
                        let notify = methods.iter().find(|n| {
                            n.id != subscribe.id && tagged(n, "notifies:").contains(&field)
                        })?;
                        Some(Observer {
                            subject: SymbolRef::of(subject),
                            listener: None,
                            list_field: Some(field),
                            subscribe: SymbolRef::of(subscribe),
                            notify: SymbolRef::of(notify),
                            listeners: Vec::new(),
                            confidence: Confidence::Likely,
                        })
                    })
            })
        })
        .collect()
}

/// The typed rule (module docs, steps 1–3).
fn typed(cx: &Ctx, families: &[Pattern]) -> Vec<Observer> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for e in cx.edges.iter().filter(|e| e.kind == EdgeKind::Collects) {
        let (Some(holder), Some(listener)) = (cx.get(&e.src), cx.get(&e.dst)) else {
            continue;
        };
        // A field list belongs to the type; a list built in a method
        // (`self.listeners = []` in `__init__`) belongs to its owner.
        let Some(subject) = owning_type(cx, holder) else {
            continue;
        };
        let listener_methods: HashSet<&str> = cx
            .methods(&listener.id)
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        if listener_methods.is_empty()
            || !cx.keep(subject)
            || !seen.insert((subject.id.as_str(), listener.id.as_str()))
        {
            continue;
        }
        let methods = cx.methods(&subject.id);
        let Some(subscribe) = methods
            .iter()
            .find(|m| mentions_word(m.signature.as_deref().unwrap_or(""), &listener.name))
        else {
            continue;
        };
        let Some(notify) = methods.iter().find(|m| {
            m.id != subscribe.id && calls_any(cx, &m.id, &listener_methods, &listener.id)
        }) else {
            continue;
        };
        let listeners = families
            .iter()
            .find(|f| f.base.qualified == listener.qualified)
            .map(|f| f.members.iter().map(|m| m.name.clone()).collect())
            .unwrap_or_default();
        out.push(Observer {
            subject: SymbolRef::of(subject),
            listener: Some(SymbolRef::of(listener)),
            list_field: None,
            subscribe: SymbolRef::of(subscribe),
            notify: SymbolRef::of(notify),
            listeners,
            confidence: Confidence::Exact,
        });
    }
    out
}

/// The type a method or field belongs to (the type itself for a class).
fn owning_type<'a>(cx: &Ctx<'a>, holder: &'a Symbol) -> Option<&'a Symbol> {
    match holder.kind {
        SymbolKind::Class => Some(holder),
        SymbolKind::Method => cx
            .get(holder.container.as_deref()?)
            .filter(|t| t.kind == SymbolKind::Class),
        _ => None,
    }
}

/// Does `method` call one of the listener's methods, resolved (an edge to a
/// method of the listener type or anything implementing it) or by name
/// through an untyped receiver?
fn calls_any(cx: &Ctx, method: &str, names: &HashSet<&str>, listener: &str) -> bool {
    let resolved = cx.edges.iter().any(|e| {
        e.src == method
            && e.kind == EdgeKind::Calls
            && cx.get(&e.dst).is_some_and(|t| {
                names.contains(t.name.as_str())
                    && (t.container.as_deref() == Some(listener) || t.kind == SymbolKind::Method)
            })
    });
    resolved
        || cx
            .dynamic_calls
            .iter()
            .any(|(src, name)| src == method && names.contains(name.as_str()))
}

/// `word` appears in `text` as a whole identifier (so `Listener` doesn't
/// match `ListenerConfig`).
fn mentions_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|t| t == word)
}
