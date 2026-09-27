// Behavioural: how objects share work. Strategy families, Observer,
// Command dispatch. Wording mirrors src/render/patterns/behavioural.rs.

import { card, el, linkList, symlink, where } from "./dom.js";

const NOUN = { strategy: "implementations", hierarchy: "subclasses", shared_interface: "implementations" };
const VERB = { strategy: "implement", hierarchy: "subclass", shared_interface: "implement" };
const LABEL = { strategy: "strategy family", hierarchy: "class hierarchy", shared_interface: "shared interface" };
const LAYOUT = {
  file_per_member: (dir) => ` in a new file under ${dir}/ (one file each, like the rest)`,
  module_per_member: (dir) => ` in a new module folder under ${dir}/ (one folder each, like the rest)`,
};

// Every step a new member needs, or it never runs (same as `recipe`).
function familyRecipe(p) {
  const place = p.convention ? LAYOUT[p.convention.layout](p.convention.dir) : "";
  const steps = [`${VERB[p.kind]} ${p.base.name}${place}`];
  const f = p.factory;
  if (f) steps.push(`wire it into ${f.at.name} (${f.at.file}:${f.at.line})`);
  const r = p.registered_in;
  if (r && (!f || f.at.qualified !== r.qualified)) steps.push(`add it to ${r.name} (${r.file}:${r.line})`);
  return `To add one: ${steps.join(", then ")}.`;
}

/** A family: several types implementing or extending one base (Strategy, hierarchy). */
export function familyCard(p, onSelect) {
  const lines = [linkList(p.members.map((m) => m.name), onSelect)];
  const f = p.factory;
  if (f) {
    const chosen = el("div", "field");
    chosen.append("chosen by ", symlink(f.at.name, onSelect), " ", where(f.at));
    lines.push(chosen);
    if (f.missing.length) {
      lines.push(el("div", "field pattern-missing",
        `${f.at.name} never builds: ${f.missing.join(", ")}. New and not wired in yet, or built elsewhere?`));
    }
  }
  if (p.collected_by.length) {
    const verb = p.collected_by.length === 1 ? "holds or takes" : "hold or take";
    const registry = linkList(p.collected_by.map((c) => c.name), onSelect, "registry: ");
    registry.append(` ${verb} the full list of them`);
    lines.push(registry);
  }
  return card({
    label: LABEL[p.kind],
    head: [`${p.members.length} ${NOUN[p.kind]} of `, symlink(p.base.name, onSelect), " ", where(p.base)],
    confidence: p.membership,
    lines,
    recipe: familyRecipe(p),
  });
}

/** Observer: listeners that sign up to be told when something happens. */
function observerCard(o, onSelect) {
  // Typed: a listener interface. Untyped: plain callbacks kept in a field.
  const audience = o.listener
    ? [symlink(o.listener.name, onSelect), "s"]
    : [`the callbacks in ${o.list_field ?? "its list"}`];
  const what = o.listener ? `implement ${o.listener.name} and register it` : "register a callback";
  return card({
    label: "observer",
    head: [symlink(o.subject.name, onSelect), " notifies ", ...audience,
      ` — subscribe with ${o.subscribe.name}, notify with ${o.notify.name} `, where(o.subject)],
    confidence: o.confidence,
    lines: o.listeners.length ? [linkList(o.listeners, onSelect, "listeners: ")] : [],
    recipe: `To add a listener: ${what} with ${o.subject.name}.${o.subscribe.name}; don't call it directly.`,
  });
}

/** Dispatch: a name or key picks which command runs. */
function dispatchCard(d, onSelect) {
  const named = d.handler ? `${d.handler} ` : "";
  const layout = d.parent ? `, one module each under ${d.parent}` : "";
  const summary = d.via === "table"
    ? ` holds ${d.handlers.length} ${named}handlers${layout}, called by key`
    : ` routes to ${d.handlers.length} ${named}handlers${layout}`;
  const write = d.parent && d.handler
    ? `a new module under ${d.parent} with its own ${d.handler}`
    : d.handler ? `a new ${d.handler} function` : "the new handler";
  const wire = d.via === "table" ? "an entry for it in" : "a branch for it in";

  const handlers = el("div", "pattern-members");
  d.handlers.forEach((h, i) => {
    if (i > 0) handlers.append(", ");
    // One module each: `crate::commands::index.run` reads best as `index`.
    const label = d.parent ? h.qualified.split(/::|[./]/).slice(-2, -1)[0] || h.name : h.name;
    const btn = symlink(label, () => onSelect(h.name));
    btn.title = h.qualified;
    handlers.appendChild(btn);
  });
  return card({
    label: d.via === "table" ? "dispatch table" : "command dispatch",
    head: [symlink(d.at.name, onSelect), summary],
    confidence: d.confidence,
    lines: [handlers],
    recipe: `To add one: ${write}, then ${wire} ${d.at.name} (${d.at.file}:${d.at.line}).`,
  });
}

/** Every behavioural card for this repo, in page order. */
export function behaviouralCards(p, onSelect) {
  return [
    ...p.families.filter((f) => f.kind !== "shared_interface").map((f) => familyCard(f, onSelect)),
    ...p.observers.map((o) => observerCard(o, onSelect)),
    ...p.dispatch.map((d) => dispatchCard(d, onSelect)),
  ];
}
