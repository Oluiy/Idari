// Shell: loads the map overview into the sidebar, loads the dependency
// graph, and wires the search box — both `explain.js` and `graph.js` are
// pure renderers with no fetch logic of their own, so this file is the
// only place that talks to the API.

import { renderGraph } from "./graph.js";
import { renderExplain } from "./explain.js";

const graphPanel = document.getElementById("graph-panel");
const explainPanel = document.getElementById("explain-panel");
const graphSvg = document.getElementById("graph");

async function getJson(url) {
  const res = await fetch(url);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(body.error || `request failed (${res.status})`);
  }
  return res.json();
}

async function loadMap() {
  const summary = document.getElementById("summary");
  try {
    const data = await getJson("/api/map");
    summary.textContent = `${data.total_files} files indexed`;
    fillClickableList("hotspots", data.hotspots.map(([s, n]) => [`${n} × ${s.qualified}`, s.name]));
    fillClickableList("dead", data.dead.map((s) => [s.qualified, s.name]));
    fillPlainList("cycles", data.cycles.map((c) => c.join(" → ")));
  } catch (e) {
    summary.textContent = `Couldn't load overview: ${e.message}`;
  }
}

function fillClickableList(id, entries) {
  const ul = document.getElementById(id);
  ul.replaceChildren();
  if (entries.length === 0) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = "none";
    ul.appendChild(li);
    return;
  }
  for (const [label, symbolName] of entries) {
    const li = document.createElement("li");
    li.textContent = label;
    li.classList.add("clickable");
    li.addEventListener("click", () => explainSymbol(symbolName));
    ul.appendChild(li);
  }
}

function fillPlainList(id, labels) {
  const ul = document.getElementById(id);
  ul.replaceChildren();
  if (labels.length === 0) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = "none found";
    ul.appendChild(li);
    return;
  }
  for (const label of labels) {
    const li = document.createElement("li");
    li.textContent = label;
    ul.appendChild(li);
  }
}

async function loadGraph() {
  try {
    const data = await getJson("/api/graph");
    renderGraph(graphSvg, data, explainSymbol);
  } catch (e) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = `Couldn't load graph: ${e.message}`;
    graphPanel.appendChild(p);
  }
}

async function explainSymbol(name) {
  const trimmed = name.trim();
  if (!trimmed) return;
  graphPanel.hidden = true;
  explainPanel.hidden = false;
  explainPanel.replaceChildren();
  try {
    const data = await getJson(`/api/explain/${encodeURIComponent(trimmed)}`);
    renderExplain(explainPanel, data);
  } catch (e) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = `Couldn't explain "${trimmed}": ${e.message}`;
    explainPanel.appendChild(p);
  }
  const back = document.createElement("button");
  back.textContent = "← back to graph";
  back.addEventListener("click", () => {
    explainPanel.hidden = true;
    graphPanel.hidden = false;
  });
  explainPanel.prepend(back);
}

document.getElementById("search-form").addEventListener("submit", (e) => {
  e.preventDefault();
  explainSymbol(document.getElementById("search").value);
});

loadMap();
loadGraph();
