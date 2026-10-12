//! `idari tour`: the question a new developer actually has. Where do
//! requests enter, which service handles each, and what does it touch?
//! One short page per service.
//!
//! - **Entry points**: HTTP endpoints (a route attribute: `[HttpGet]`,
//!   `@GetMapping`, `@app.get`), message handlers (a subscriber attribute,
//!   or a `Handle`/`Consume` method on a type the framework is handed), and
//!   `Main`.
//! - **Reaches**: the project methods each entry point calls. A call on an
//!   interface (`_adminService.GetAllSales()`) is followed to the
//!   implementations, since that's the code that runs.
//! - **Touches**: side effects traced through what it reaches (database,
//!   network, file I/O), following `[likely]` calls and interfaces too
//!   (`effects::likely_effects`, so shown as likely), and the types it
//!   creates.
//! - **Service**: the first directory where entry points' paths differ
//!   (`backend/<Service>/...`), so each deployable reads as one page.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde::Serialize;

use crate::graph::{EdgeKind, GraphStore, Symbol, SymbolKind};
use crate::store::{MentionKind, Store};
use crate::testcode::is_test_code;

use super::effects::{implementations_of, likely_effects};

/// Attributes marking a message/event handler.
const SUBSCRIBER_ATTRS: &[&str] = &[
    "ServiceBusTrigger",
    "QueueTrigger",
    "EventGridTrigger",
    "KafkaListener",
    "RabbitListener",
    "JmsListener",
    "SqsListener",
    "EventPattern",
    "MessagePattern",
    "Topic",
    "Subscribe",
];

/// Method names a framework calls on a handler type it was handed
/// (`AddHostedService<Worker>`, a consumer registration).
const HANDLER_METHODS: &[&str] = &[
    "Handle",
    "HandleAsync",
    "Consume",
    "ConsumeAsync",
    "ExecuteAsync",
    "ProcessMessageAsync",
];

/// Calls listed per entry point before summarising.
const REACH_LIMIT: usize = 4;

/// What `idari tour` shows: entry points, service by service.
#[derive(Serialize)]
pub struct Tour {
    pub services: Vec<Service>,
}

/// One service (a top folder or project) and its entry points.
#[derive(Serialize)]
pub struct Service {
    pub name: String,
    /// Entry points grouped by the type declaring them (a controller).
    pub groups: Vec<EntryGroup>,
}

/// The entry points one type (usually a controller) declares.
#[derive(Serialize)]
pub struct EntryGroup {
    pub owner: String,
    pub file: String,
    pub entries: Vec<Entry>,
}

/// One entry point: what triggers it, what it calls, what it touches.
#[derive(Serialize)]
pub struct Entry {
    pub name: String,
    pub line: u32,
    /// `HttpGet("sales")`, `ServiceBusTrigger`, `Main`: why it's an entry.
    pub trigger: String,
    /// Qualified-ish names (`AdminService.GetAllSales`) of what it calls.
    pub reaches: Vec<String>,
    pub more_reached: usize,
    pub effects: Vec<&'static str>,
    pub creates: Vec<String>,
    /// Frontend code calling this over HTTP (`app.loadSales`), matched by
    /// URL: shown tagged `[http]`.
    pub called_from: Vec<String>,
}

/// Finds every entry point and what each reaches, grouped by service and owner.
pub fn build(store: &Store, include_tests: bool) -> Result<Tour> {
    let symbols = store.all_symbols()?;
    let by_id: HashMap<&str, &Symbol> = symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let registered = store.mentioned(MentionKind::Registered)?;
    let keep = |s: &Symbol| {
        include_tests
            || !s
                .spans
                .first()
                .is_some_and(|sp| is_test_code(&sp.file, &s.qualified))
    };

    let mut found: Vec<(&Symbol, String)> = symbols
        .iter()
        .filter(|s| matches!(s.kind, SymbolKind::Method | SymbolKind::Function) && keep(s))
        .filter_map(|s| trigger(s, &by_id, &registered).map(|t| (s, t)))
        .collect();
    found.sort_by(|a, b| a.0.qualified.cmp(&b.0.qualified));

    let files: Vec<&str> = found.iter().map(|(s, _)| file_of(s)).collect();
    let common = common_dir_depth(&files);

    let http = super::http::report(store)?;
    let mut services: Vec<Service> = Vec::new();
    for (sym, trigger) in found {
        let file = file_of(sym);
        let service = service_name(file, common);
        let owner = sym
            .container
            .as_deref()
            .and_then(|c| by_id.get(c))
            .map_or_else(
                || file.rsplit('/').next().unwrap_or(file).to_string(),
                |o| o.name.clone(),
            );
        let mut entry = entry(store, sym, trigger, &by_id)?;
        entry.called_from = called_from(&http, sym);

        let svc = match services.iter_mut().position(|s| s.name == service) {
            Some(i) => &mut services[i],
            None => {
                services.push(Service {
                    name: service,
                    groups: Vec::new(),
                });
                services.last_mut().unwrap()
            }
        };
        match svc
            .groups
            .iter_mut()
            .find(|g| g.owner == owner && g.file == file)
        {
            Some(g) => g.entries.push(entry),
            None => svc.groups.push(EntryGroup {
                owner,
                file: file.to_string(),
                entries: vec![entry],
            }),
        }
    }
    for s in &mut services {
        for g in &mut s.groups {
            g.entries.sort_by_key(|e| e.line);
        }
    }
    Ok(Tour { services })
}

/// Why `s` is an entry point, if it is one.
fn trigger(
    s: &Symbol,
    by_id: &HashMap<&str, &Symbol>,
    registered: &HashSet<String>,
) -> Option<String> {
    if let Some(route) = s.attrs.iter().find(|a| a.is_route()) {
        return Some(route.name.clone());
    }
    if let Some(sub) = s.attrs.iter().find(|a| {
        let last = a.name.rsplit('.').next().unwrap_or(&a.name);
        SUBSCRIBER_ATTRS.contains(&last)
    }) {
        return Some(sub.name.clone());
    }
    let owner = s.container.as_deref().and_then(|c| by_id.get(c));
    if HANDLER_METHODS.contains(&s.name.as_str())
        && owner.is_some_and(|o| registered.contains(&o.name))
    {
        return Some(format!(
            "handler ({})",
            owner.map_or("", |o| o.name.as_str())
        ));
    }
    s.name
        .eq_ignore_ascii_case("main")
        .then(|| "program entry".to_string())
}

/// One entry point's details: the code it reaches (through interfaces) and its effects.
fn entry(
    store: &Store,
    sym: &Symbol,
    trigger: String,
    by_id: &HashMap<&str, &Symbol>,
) -> Result<Entry> {
    let mut reaches: Vec<String> = Vec::new();
    let mut creates: Vec<String> = Vec::new();
    let mut effects: Vec<&'static str> = likely_effects(store, sym)?
        .iter()
        .map(|e| e.effect)
        .collect();
    let owner_name = |s: &Symbol| {
        s.container
            .as_deref()
            .and_then(|c| by_id.get(c))
            .map_or(String::new(), |o| format!("{}.", o.name))
    };
    for (edge, callee) in store.callees(&sym.id)? {
        match edge.kind {
            EdgeKind::Instantiates if callee.kind == SymbolKind::Class => {
                if !creates.contains(&callee.name) {
                    creates.push(callee.name.clone());
                }
            }
            EdgeKind::Calls if callee.kind == SymbolKind::Method => {
                // A call on an interface runs its implementations.
                let targets = implementations_of(store, &callee)?;
                let targets = if targets.is_empty() {
                    vec![callee]
                } else {
                    targets
                };
                for t in targets {
                    let name = format!("{}{}", owner_name(&t), t.name);
                    if !reaches.contains(&name) {
                        reaches.push(name);
                    }
                }
            }
            _ => {}
        }
    }
    effects.sort();
    effects.dedup();
    let more_reached = reaches.len().saturating_sub(REACH_LIMIT);
    reaches.truncate(REACH_LIMIT);
    Ok(Entry {
        name: sym.name.clone(),
        line: sym.spans.first().map_or(0, |sp| sp.start_line),
        trigger,
        reaches,
        more_reached,
        effects,
        creates,
        called_from: Vec::new(),
    })
}

/// Who calls `sym` over HTTP: `app.loadSales`, or the file for file-level code.
fn called_from(http: &super::http::HttpReport, sym: &Symbol) -> Vec<String> {
    let mut names: Vec<String> = http
        .for_symbol(&sym.id)
        .0
        .into_iter()
        .filter(|l| !is_test_code(&l.call.file, &l.call.name))
        .map(|l| {
            let c = l.call;
            if c.name.is_empty() {
                c.file
            } else {
                c.name
                    .rsplit(['/', ':'])
                    .next()
                    .unwrap_or(&c.name)
                    .to_string()
            }
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The file a symbol is defined in.
fn file_of(s: &Symbol) -> &str {
    s.spans.first().map_or("", |sp| sp.file.as_str())
}

/// How many leading directories every path shares.
fn common_dir_depth(files: &[&str]) -> usize {
    let dirs: Vec<Vec<&str>> = files
        .iter()
        .map(|f| {
            let mut parts: Vec<&str> = f.split('/').collect();
            parts.pop();
            parts
        })
        .collect();
    let Some(first) = dirs.first() else {
        return 0;
    };
    (0..first.len())
        .take_while(|&i| dirs.iter().all(|d| d.get(i) == first.get(i)))
        .count()
}

/// The first directory past the shared prefix; the repo itself when all
/// entry points share one directory.
fn service_name(file: &str, common: usize) -> String {
    let dirs: Vec<&str> = file.split('/').collect();
    match dirs.get(common) {
        Some(d) if common < dirs.len() - 1 => d.to_string(),
        _ => dirs
            .get(common.saturating_sub(1))
            .filter(|_| common > 0)
            .map_or("(repo root)".to_string(), |d| d.to_string()),
    }
}
