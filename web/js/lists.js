// The "Keep it healthy" pages: hotspots, possibly unused code, cycles. All
// three are computed by `idari map` (src/query/map.rs); this only shows them.

import { bar, chip, el, empty, kindDot, kindLabel, pageHeader, pathLabel, plural, symlink } from "./ui.js";

/** Hotspots: the most depended-on symbols, ranked, each with a bar. */
export function renderHotspots(container, hotspots, onSelect) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Hotspots",
    sub: "The code the most other code depends on. A change here reaches the widest.",
    howto: "Before changing one of these, open it to see its callers, then check them. The bar shows how many places depend on it.",
  });
  if (!hotspots.length) return container.append(empty("No hotspots found.", "The index may be empty; run `idari index`."));

  const card = el("div", "card");
  const rows = el("ul", "rows");
  const max = hotspots[0][1];
  hotspots.forEach(([s, n], i) => {
    const noun = s.kind === "Function" || s.kind === "Method" ? "caller" : "use";
    const li = el("li");
    const name = el("span", "grow");
    name.append(symlink(s.name, onSelect, s.qualified));
    li.append(el("span", "count-pill", `#${i + 1}`), kindDot(s.kind), chip(kindLabel(s.kind)), name,
      bar(n, max), el("span", "count-pill", plural(n, noun)));
    rows.append(li);
  });
  card.append(rows);
  container.append(card);
}

/** Possibly unused: symbols with no detected use, grouped by file. */
export function renderDead(container, dead, onSelect) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Possibly unused",
    sub: "Code with no caller Idari can see. Framework-called code (routes, DI, handlers) is already left out.",
    howto: "Treat this as a list to check, not to delete: open each one and confirm nothing calls it by name at runtime (reflection, config, external callers) before removing it.",
  });
  if (!dead.length) return container.append(empty("Nothing looks unused.", "Every function, method and type has a detected use."));

  const byFile = new Map();
  for (const s of dead) {
    const file = s.spans[0]?.file || "(unknown file)";
    if (!byFile.has(file)) byFile.set(file, []);
    byFile.get(file).push(s);
  }
  const grid = el("div", "grid grid-auto");
  for (const [file, symbols] of [...byFile].sort((a, b) => b[1].length - a[1].length)) {
    const card = el("div", "card");
    card.append(pathLabel(file));
    const rows = el("ul", "rows");
    for (const s of symbols) {
      const li = el("li");
      const name = el("span", "grow");
      name.append(symlink(s.name, onSelect));
      li.append(kindDot(s.kind), name, el("span", "count-pill", `line ${s.spans[0]?.start_line ?? "?"}`));
      rows.append(li);
    }
    card.append(rows);
    grid.append(card);
  }
  container.append(grid);
}

/** Cycles: groups of modules that depend on each other in a loop. */
export function renderCycles(container, cycles) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Import cycles",
    sub: "Modules that depend on each other in a loop. Built only from certain links, so each one is real.",
    howto: "A loop makes both sides hard to change or test alone. Break it by moving the shared piece into its own module that both use.",
  });
  if (!cycles.length) return container.append(empty("No cycles.", "Every module dependency points one way."));

  const card = el("div", "card");
  const rows = el("ul", "rows");
  for (const cycle of cycles) {
    const li = el("li", "cycle");
    cycle.forEach((m, i) => {
      if (i) li.append(el("span", "arrow", "→"));
      li.append(chip(m, i === 0 || i === cycle.length - 1 ? "amber" : ""));
    });
    rows.append(li);
  }
  card.append(rows);
  container.append(card);
}
