// The dashboard landing view: stat cards + a short preview of what's most
// worth looking at, each linking into the fuller tab for that data. This
// is deliberately the *first* thing shown — a summary, not the graph.

import { renderPatterns } from "./patterns/index.js";

function statCard(value, label, tone) {
  const div = document.createElement("div");
  div.className = tone ? `stat-card ${tone}` : "stat-card";
  const v = document.createElement("div");
  v.className = "value";
  v.textContent = value;
  const l = document.createElement("div");
  l.className = "label";
  l.textContent = label;
  div.append(v, l);
  return div;
}

export function renderOverview(container, mapResult, onSelect) {
  container.replaceChildren();
  const h2 = document.createElement("h2");
  h2.textContent = "Overview";
  container.appendChild(h2);

  const grid = document.createElement("div");
  grid.className = "stat-grid";
  grid.append(
    statCard(mapResult.total_files, "files indexed"),
    statCard(mapResult.hotspots.length, "hotspots"),
    statCard(mapResult.dead.length, "possibly dead", mapResult.dead.length > 0 ? "warn" : ""),
    statCard(mapResult.cycles.length, "import cycles", mapResult.cycles.length > 0 ? "danger" : "")
  );
  container.appendChild(grid);

  if (mapResult.hotspots.length > 0) {
    const h3 = document.createElement("h2");
    h3.textContent = "Top hotspots";
    container.appendChild(h3);
    const ul = document.createElement("ul");
    ul.className = "preview-list";
    for (const [s, n] of mapResult.hotspots.slice(0, 5)) {
      const li = document.createElement("li");
      const name = document.createElement("span");
      name.className = "name";
      name.textContent = s.qualified;
      name.addEventListener("click", () => onSelect(s.name));
      const count = document.createElement("span");
      count.className = "count";
      // Functions are called; types are used (constructed, declared, listed).
      const noun = s.kind === "Function" || s.kind === "Method" ? "caller" : "use";
      count.textContent = `${n} ${noun}${n === 1 ? "" : "s"}`;
      li.append(name, count);
      ul.appendChild(li);
    }
    container.appendChild(ul);
  }

  renderPatterns(container, mapResult.patterns, onSelect);
  renderLargestFiles(container, mapResult);
}

// Same outlier rule as the CLI (render/map.rs): 3x the median for *this*
// codebase, not a fixed line limit.
const OUTLIER_RATIO = 3;

function renderLargestFiles(container, { largest_files: files, median_file_lines: median }) {
  if (!files?.length) return;
  const h2 = document.createElement("h2");
  h2.textContent = "Largest files";
  const note = document.createElement("p");
  note.className = "muted";
  note.textContent = `A typical file here is about ${median} lines.`;
  container.append(h2, note);

  const ul = document.createElement("ul");
  ul.className = "preview-list";
  for (const f of files) {
    const outlier = median > 0 && f.lines >= median * OUTLIER_RATIO;
    const li = document.createElement("li");
    const path = document.createElement("span");
    path.className = "mono";
    path.textContent = f.path;
    const count = document.createElement("span");
    count.className = outlier ? "count outlier" : "count";
    count.textContent = `${f.lines} lines · ${f.symbols} symbol${f.symbols === 1 ? "" : "s"}`;
    if (outlier) count.title = `${Math.floor(f.lines / median)}× the median, may be doing too much`;
    li.append(path, count);
    ul.appendChild(li);
  }
  container.appendChild(ul);
}
