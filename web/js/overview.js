// Overview: the landing page. The repo at a glance, then four numbered
// steps that walk a newcomer through the rest of the app in order.

import { bar, button, el, kindDot, sectionTitle, stat, symlink } from "./ui.js";

const OUTLIER_RATIO = 3; // same rule as the CLI: 3x this repo's median file

/** How many patterns were found, across every pattern type. */
function patternCount(p) {
  if (!p) return 0;
  return ["families", "singletons", "builders", "adapters", "facades", "observers", "dispatch", "tables"]
    .reduce((n, key) => n + (p[key]?.length || 0), 0);
}

/** How many entry points the tour found, across all services. */
function entryCount(tour) {
  return (tour?.services || []).reduce(
    (n, s) => n + s.groups.reduce((m, g) => m + g.entries.length, 0), 0);
}

/** The four numbered "what to look at next" cards, each opening a page. */
function steps(go) {
  const list = [
    ["See where requests enter", "Every HTTP endpoint, handler and main, and the code each one runs.", "entry", "Open entry points"],
    ["See how it's put together", "Modules as boxes, arranged by who depends on whom.", "architecture", "Open architecture"],
    ["Learn the house style", "The design patterns this code already follows, and how to add to them.", "patterns", "Open patterns"],
    ["Check what's risky", "Code many things depend on, and code nothing seems to use.", "hotspots", "Open hotspots"],
  ];
  const grid = el("div", "steps");
  list.forEach(([title, text, view, cta], i) => {
    const card = el("div", "card clickable step");
    card.append(el("span", "step-num", String(i + 1)), el("h3", "card-title", title), el("p", "muted", text),
      el("span", "step-go", `${cta} →`));
    card.addEventListener("click", () => go(view));
    grid.append(card);
  });
  return grid;
}

/** The top few most depended-on symbols, with a link to the full list. */
function hotspotsCard(hotspots, onSelect, go) {
  const card = el("div", "card");
  card.append(el("h3", "card-title", "Most depended-on code"),
    el("p", "muted", "Change these carefully: the most other code relies on them."));
  const rows = el("ul", "rows");
  const max = hotspots[0]?.[1] || 1;
  for (const [s, n] of hotspots.slice(0, 6)) {
    const li = el("li");
    li.append(kindDot(s.kind), el("span", "grow"), bar(n, max), el("span", "count-pill", String(n)));
    li.children[1].append(symlink(s.name, onSelect, s.qualified));
    rows.append(li);
  }
  card.append(rows, button("All hotspots →", () => go("hotspots"), "btn-ghost"));
  return card;
}

/** The largest files, flagging any far above this repo's usual size. */
function filesCard({ largest_files: files = [], median_file_lines: median }) {
  const card = el("div", "card");
  card.append(el("h3", "card-title", "Largest files"),
    el("p", "muted", `A typical file here is ${median} lines. Amber ones are ${OUTLIER_RATIO}× that or more: often doing too much.`));
  const rows = el("ul", "rows");
  const max = files[0]?.lines || 1;
  for (const f of files) {
    const outlier = median > 0 && f.lines >= median * OUTLIER_RATIO;
    const li = el("li");
    li.append(el("span", "grow path", f.path), bar(f.lines, max, outlier ? "amber" : ""),
      el("span", "count-pill", `${f.lines} lines`));
    rows.append(li);
  }
  card.append(rows);
  return card;
}

/** The page: headline numbers, the four steps, then the two summary cards. */
export function renderOverview(container, { map, tour }, onSelect, go) {
  container.replaceChildren();
  const hero = el("div", "hero");
  const text = el("div");
  text.append(el("h1", null, "Welcome. Here's this codebase at a glance."),
    el("p", null, "Idari reads the code itself (no AI, nothing leaves your machine) and shows how it's built, where to start, and what to be careful with. New here? Take the two-minute guide."));
  hero.append(text, button("Take the guide", () => document.getElementById("guide-start").click(), "btn-primary"));
  container.append(hero);

  const dead = map.dead.length;
  const cycles = map.cycles.length;
  const stats = el("div", "stats");
  stats.append(
    stat(map.total_files, "files indexed"),
    stat(entryCount(tour), "entry points", "good", () => go("entry")),
    stat(patternCount(map.patterns), "patterns found", "good", () => go("patterns")),
    stat(map.hotspots.length, "hotspots", "", () => go("hotspots")),
    stat(dead, "possibly unused", dead ? "warn" : "good", () => go("dead")),
    stat(cycles, "import cycles", cycles ? "bad" : "good", () => go("cycles")),
  );
  container.append(stats, sectionTitle("Where to start"), steps(go), sectionTitle("Worth knowing"));

  const two = el("div", "grid grid-2");
  two.append(hotspotsCard(map.hotspots, onSelect, go), filesCard(map));
  container.append(two);
}
