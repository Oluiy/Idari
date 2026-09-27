// The Patterns page, grouped the Gang of Four way: Creational / Structural /
// Behavioural, plus Idioms. One file per group, mirroring
// src/render/patterns/. Data: /api/map's `patterns`.

import { el, empty, pageHeader } from "../ui.js";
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

/** The page: one section per pattern group, each with its cards. */
export function renderPatterns(container, patterns, onSelect) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Patterns",
    sub: "The design patterns this code already follows, found from what it declares, creates and calls (never from names).",
    howto: "Each card names a pattern, where it lives, and, in the amber box, exactly what to do when you add to it. Following these keeps new code consistent with the old.",
  });

  const p = { ...EMPTY, ...(patterns ?? {}) };
  const groups = GROUPS
    .map(([name, blurb, cards]) => [name, blurb, cards(p, onSelect)])
    .filter(([, , cards]) => cards.length);
  if (!groups.length) {
    container.append(empty("No patterns found.", "Nothing here meets a pattern's evidence threshold yet."));
    return;
  }
  for (const [name, blurb, cards] of groups) {
    const title = el("div", "pattern-group-title");
    title.append(el("h2", null, name), el("span", "faint", blurb));
    const grid = el("div", "pattern-grid");
    cards.forEach((c) => grid.append(c));
    container.append(title, grid);
  }
}
