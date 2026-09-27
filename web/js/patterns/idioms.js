// Idioms: conventions worth keeping that aren't Gang of Four patterns.
// Wording mirrors src/render/patterns/idioms.rs.

import { card, confidenceBadge, el, linkList, symlink, where } from "./dom.js";
import { familyCard } from "./behavioural.js";

/** Table-driven: a list of rows the code loops over instead of repeating code. */
function tableCard(t, onSelect) {
  const tables = el("div", "pattern-members");
  t.tables.forEach(([table, n], i) => {
    if (i > 0) tables.append(", ");
    tables.append(symlink(table.name, onSelect), ` (${n})`);
  });
  const [first] = t.tables[0];
  const which = t.tables.length === 1
    ? `to ${first.name} (${first.file}:${first.line})`
    : "to whichever of these tables it belongs in";
  const hook = t.hooks.length ? ", plus any function it uses" : "";
  return card({
    label: "table-driven",
    head: [`${t.entries} `, symlink(t.of.name, onSelect),
      ` rows in ${t.tables.length} table${t.tables.length === 1 ? "" : "s"}`],
    lines: [tables,
      t.hooks.length ? linkList(t.hooks.map((h) => h.name), onSelect, "rows use (passed or called): ") : null],
    recipe: `To add one: append a ${t.of.name} row ${which}${hook}.`,
  });
}

/** Scoped resources: types that clean up after themselves (RAII, `Drop`, `Dispose`). */
function resourcesCard(resources, onSelect) {
  const lines = resources.map((r) => {
    const line = el("div", "field");
    line.append(symlink(r.at.name, onSelect), ` via ${r.hook} `, where(r.at));
    const badge = confidenceBadge(r.confidence);
    if (badge) line.append(" ", badge);
    return line;
  });
  const n = resources.length;
  return card({
    label: "scoped resources (RAII)",
    head: [`${n} ${n === 1 ? "type cleans up automatically when it goes" : "types clean up automatically when they go"} out of scope`],
    lines,
    recipe: "Keep one alive for exactly as long as the thing it guards should exist.",
  });
}

/** Every idiom card for this repo, in page order. */
export function idiomCards(p, onSelect) {
  return [
    // Shared interfaces: a shape to follow, nothing swaps between them.
    ...p.families.filter((f) => f.kind === "shared_interface").map((f) => familyCard(f, onSelect)),
    ...p.tables.map((t) => tableCard(t, onSelect)),
    ...(p.resources.length ? [resourcesCard(p.resources, onSelect)] : []),
  ];
}
