// Shell: fetches the map + graph data once, wires the nav rail (tab
// switching) and the search box, and hands data off to each view's own
// pure renderer. No view module fetches anything itself — this is the
// only file that talks to the API, same rule the previous version of this
// UI already followed, just now with more views to route between.

import { renderOverview } from "./overview.js";
import { renderTree } from "./tree.js";
import { renderHotspots, renderDead, renderCycles } from "./lists.js";
import { renderGraph } from "./graph.js";
import { renderExplain } from "./explain.js";

const views = {
  overview: document.getElementById("view-overview"),
  tree: document.getElementById("view-tree"),
  hotspots: document.getElementById("view-hotspots"),
  dead: document.getElementById("view-dead"),
  cycles: document.getElementById("view-cycles"),
  graph: document.getElementById("view-graph"),
  explain: document.getElementById("view-explain"),
};
const navItems = [...document.querySelectorAll(".nav-item")];

let activeTab = "overview";
let lastTabBeforeExplain = "overview";
let mapResult = null;
let graphResult = null;

async function getJson(url) {
  const res = await fetch(url);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(body.error || `request failed (${res.status})`);
  }
  return res.json();
}

function showView(name) {
  for (const [key, el] of Object.entries(views)) el.hidden = key !== name;
  for (const btn of navItems) btn.classList.toggle("active", btn.dataset.view === name);
  activeTab = name;
}

function renderActiveTab() {
  if (!mapResult || !graphResult) return;
  switch (activeTab) {
    case "overview":
      renderOverview(views.overview, mapResult, explainSymbol);
      break;
    case "tree":
      renderTree(views.tree, graphResult.symbols, explainSymbol);
      break;
    case "hotspots":
      renderHotspots(views.hotspots, mapResult.hotspots, explainSymbol);
      break;
    case "dead":
      renderDead(views.dead, mapResult.dead, explainSymbol);
      break;
    case "cycles":
      renderCycles(views.cycles, mapResult.cycles);
      break;
    case "graph":
      renderGraph(document.getElementById("graph"), document.getElementById("graph-legend"), graphResult, explainSymbol);
      break;
  }
}

async function loadData() {
  try {
    [mapResult, graphResult] = await Promise.all([getJson("/api/map"), getJson("/api/graph")]);
    renderActiveTab();
  } catch (e) {
    views.overview.replaceChildren();
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = `Couldn't load the index: ${e.message}. Run \`idari index\` first, then reload.`;
    views.overview.appendChild(p);
  }
}

async function explainSymbol(name) {
  const trimmed = name.trim();
  if (!trimmed) return;
  if (activeTab !== "explain") lastTabBeforeExplain = activeTab;
  showView("explain");
  views.explain.replaceChildren();
  const back = document.createElement("button");
  back.className = "back";
  back.textContent = "← back";
  back.addEventListener("click", () => showView(lastTabBeforeExplain));
  views.explain.appendChild(back);
  try {
    const data = await getJson(`/api/explain/${encodeURIComponent(trimmed)}`);
    renderExplain(views.explain, data);
  } catch (e) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = `Couldn't explain "${trimmed}": ${e.message}`;
    views.explain.appendChild(p);
  }
}

for (const btn of navItems) {
  btn.addEventListener("click", () => {
    showView(btn.dataset.view);
    renderActiveTab();
  });
}

document.getElementById("search-form").addEventListener("submit", (e) => {
  e.preventDefault();
  explainSymbol(document.getElementById("search").value);
});

loadData();
