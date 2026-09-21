// The dashboard landing view: stat cards + a short preview of what's most
// worth looking at, each linking into the fuller tab for that data. This
// is deliberately the *first* thing shown — a summary, not the graph.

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
      count.textContent = `${n} caller${n === 1 ? "" : "s"}`;
      li.append(name, count);
      ul.appendChild(li);
    }
    container.appendChild(ul);
  }
}
