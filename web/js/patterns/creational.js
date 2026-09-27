// Creational: how objects get created. Factory, Singleton, Builder.
// Wording mirrors src/render/patterns/creational.rs.

import { card, el, symlink, where } from "./dom.js";

/** Factory: one function that decides which class to create. */
function factoryCard(f, onSelect) {
  const fac = f.factory;
  return card({
    label: "factory",
    head: [symlink(fac.at.name, onSelect), ` builds ${fac.arms} of ${f.members.length} `,
      symlink(f.base.name, onSelect), " implementations ", where(fac.at)],
    confidence: fac.confidence,
    recipe: `To add one: see the ${f.base.name} strategy family under Behavioural.`,
  });
}

/** Singleton: a type with exactly one shared instance. */
function singletonCard(s, onSelect) {
  // Lazy: created on first use by a function. Eager: held by a constant.
  const how = s.lazy
    ? [" has one shared instance, created on first use by ", symlink(s.instance.name, onSelect), "() "]
    : [" has one shared instance, ", symlink(s.instance.name, onSelect),
      `${s.constructor ? `, built by ${s.constructor.name}` : ""} `];
  const get = s.lazy ? `call ${s.instance.name}()` : `use ${s.instance.name}`;
  return card({
    label: "singleton",
    head: [symlink(s.class.name, onSelect), ...how, where(s.class)],
    recipe: `To use it: ${get} (${s.instance.file}:${s.instance.line}); don't create another ${s.class.name}.`,
  });
}

/** Builder: an object assembled step by step, then built. */
function builderCard(b, onSelect) {
  const start = b.created_by ? `start with ${b.created_by.name}, ` : "";
  const finish = b.finishers.length ? b.finishers.join(", ") : "—";
  return card({
    label: "builder",
    head: [symlink(b.at.name, onSelect), " ", where(b.at)],
    lines: [el("div", "field", `${start}chain ${b.chainable.join(", ")}, finish with ${finish}`)],
    recipe: `To add an option: add a method on ${b.at.name} that returns ${b.at.name}, so it chains like the rest.`,
  });
}

/** Every creational card for this repo, in page order. */
export function creationalCards(p, onSelect) {
  return [
    ...p.families.filter((f) => f.factory).map((f) => factoryCard(f, onSelect)),
    ...p.singletons.map((s) => singletonCard(s, onSelect)),
    ...p.builders.map((b) => builderCard(b, onSelect)),
  ];
}
