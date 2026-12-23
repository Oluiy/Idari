// Entry points (`idari tour`): per service, where requests enter and the
// code each one runs. Data: /api/tour (src/query/tour.rs).

import { chip, el, empty, pageHeader, pathLabel, plural, symlink } from "./ui.js";

// "AdminService.GetAllSales" -> open "GetAllSales" (explain looks up by name).
const methodOf = (qualified) => qualified.split(".").pop();

/** One entry point: its trigger, its name, then what it calls and touches. */
function entryRow(e, onSelect) {
  const row = el("div", "entry");
  const trigger = chip(e.trigger, e.trigger.startsWith("Http") ? "green" : "amber");
  trigger.title = e.trigger; // a long one is cut short with "…" (views.css)
  row.append(trigger);
  const name = el("div");
  name.append(symlink(e.name, onSelect));
  row.append(name);

  const reach = el("div", "entry-reach");
  if (e.reaches.length) {
    e.reaches.forEach((r) => {
      const item = el("span", "reach-item");
      item.append(el("span", "arrow", "→ "), symlink(methodOf(r), onSelect, r));
      reach.append(item);
    });
    if (e.more_reached) reach.append(el("span", "faint", `+${e.more_reached} more`));
  } else {
    const inline = el("span", "faint", "no calls into other project code");
    inline.title = "Everything this endpoint does is written inside it (or calls libraries only).";
    reach.append(inline);
  }
  for (const fx of e.effects) reach.append(chip(fx, "amber"));
  if (e.creates.length) reach.append(el("span", "faint", `creates ${e.creates.join(", ")}`));
  if (e.called_from.length) {
    // A short chip plus one reach-item per caller: a single chip holding the
    // whole list can't wrap (chips are nowrap) and overflowed the card.
    const tag = chip("http · from frontend", "blue");
    tag.title = "Frontend code whose web request matches this endpoint's URL (not followed through code).";
    reach.append(tag);
    e.called_from.forEach((n) => {
      const item = el("span", "reach-item");
      item.append(symlink(methodOf(n), onSelect, n));
      reach.append(item);
    });
  }
  row.append(el("span"), reach);
  return row;
}

/** A card per controller/file: its entry points, one row each. */
function groupCard(g, onSelect) {
  const card = el("div", "card");
  const head = el("div", "entry-group-head");
  const title = el("div");
  title.append(el("h3", "card-title", g.owner), pathLabel(g.file));
  head.append(title, el("span", "count-pill", plural(g.entries.length, "entry")));
  card.append(head);
  for (const e of g.entries) card.append(entryRow(e, onSelect));
  return card;
}

/** The page: a filter, then each service's cards. */
export function renderEntry(container, tour, onSelect) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Entry points",
    sub: "Where requests and messages come into the code, grouped by service, and the code each one runs.",
    howto: "Read left to right: the trigger (an HTTP route, a handler, main), the entry method, then → the service code it calls. Amber tags are side effects like database access. Click any name to open it.",
  });

  const services = tour?.services || [];
  if (!services.length) {
    container.append(empty("No entry points found.", "No HTTP route attributes, message handlers or main were detected. Routes registered by string at runtime aren't visible to static analysis."));
    return;
  }

  const filter = el("input", "filter page-filter");
  filter.type = "search";
  filter.placeholder = "Filter by endpoint, controller or service…";
  const body = el("div");
  container.append(filter, body);

  // Redraws the services, keeping only entries that match the filter.
  function draw() {
    const q = filter.value.trim().toLowerCase();
    body.replaceChildren();
    for (const s of services) {
      const groups = s.groups
        .map((g) => ({ ...g, entries: g.entries.filter((e) => !q || `${s.name} ${g.owner} ${e.name} ${e.reaches.join(" ")}`.toLowerCase().includes(q)) }))
        .filter((g) => g.entries.length);
      if (!groups.length) continue;
      const section = el("section", "service");
      const head = el("div", "service-head");
      const count = groups.reduce((n, g) => n + g.entries.length, 0);
      head.append(el("h2", null, s.name), chip(plural(count, "entry point"), "green"));
      const grid = el("div", "grid grid-auto");
      groups.forEach((g) => grid.append(groupCard(g, onSelect)));
      section.append(head, grid);
      body.append(section);
    }
    if (!body.children.length) body.append(empty(`Nothing matches "${filter.value.trim()}".`));
  }
  filter.addEventListener("input", draw);
  draw();
}
