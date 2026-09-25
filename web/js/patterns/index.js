// "Design patterns" on the overview, grouped the Gang of Four way:
// Creational / Structural / Behavioural, plus Idioms. One file per group,
// mirroring src/render/patterns/. Data: /api/map's `patterns`.

import { el } from "./dom.js";
import { behaviouralCards } from "./behavioural.js";
import { creationalCards } from "./creational.js";
import { idiomCards } from "./idioms.js";
import { structuralCards } from "./structural.js";

const GROUPS = [
  ["Creational", "how objects get created", creationalCards],
  ["Structural", "how types are composed", structuralCards],
  ["Behavioural", "how objects share work", behaviouralCards],
  ["Idioms", "conventions worth keeping", idiomCards],
];

// Older index files may lack newer lists; treat a missing one as empty.
const EMPTY = {
  families: [], singletons: [], builders: [], adapters: [], facades: [],
  observers: [], dispatch: [], tables: [], resources: [],
};

export function renderPatterns(container, patterns, onSelect) {
  const p = { ...EMPTY, ...(patterns ?? {}) };
  const groups = GROUPS
    .map(([name, blurb, cards]) => [name, blurb, cards(p, onSelect)])
    .filter(([, , cards]) => cards.length);
  if (!groups.length) return;

  container.append(
    el("h2", null, "Design patterns"),
    el("p", "muted", "Inferred from what the code declares, constructs, calls and holds, never from naming style. Each says how to follow the pattern when you change code.")
  );
  for (const [name, blurb, cards] of groups) {
    const heading = el("h3", "pattern-group");
    heading.append(name, " ", el("span", "muted", `— ${blurb}`));
    container.appendChild(heading);
    for (const c of cards) container.appendChild(c);
  }
}
