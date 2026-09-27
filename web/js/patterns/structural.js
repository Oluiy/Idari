// Structural: how types are composed. Adapter, Facade.
// Wording mirrors src/render/patterns/structural.rs.

import { card, linkList, symlink, where } from "./dom.js";

/** Adapter: a type that makes one interface fit another. */
function adapterCard(a, onSelect) {
  return card({
    label: "adapter",
    head: [symlink(a.at.name, onSelect), ` adapts its ${a.adaptee_field} field to `,
      symlink(a.target.name, onSelect), " ", where(a.at)],
    confidence: a.confidence,
    recipe: `To adapt another: implement ${a.target.name} and forward each method to the wrapped object, like ${a.at.name} does.`,
  });
}

/** Facade: one simple entry in front of several parts. */
function facadeCard(f, onSelect) {
  return card({
    label: "facade",
    head: [symlink(f.at.name, onSelect), ` fronts ${f.subsystems.join(", ")} for ${f.clients.length} caller(s) `,
      where(f.at)],
    confidence: f.confidence,
    lines: [linkList(f.clients.map((c) => c.name), onSelect, "callers: ")],
    recipe: `To use it: call ${f.at.name}, not ${f.subsystems.join(", ")} directly; add new operations to it.`,
  });
}

/** Every structural card for this repo, in page order. */
export function structuralCards(p, onSelect) {
  return [
    ...p.adapters.map((a) => adapterCard(a, onSelect)),
    ...p.facades.map((f) => facadeCard(f, onSelect)),
  ];
}
