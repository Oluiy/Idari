// Entry point: loads the index data once, then connects the router,
// search, and shortcuts to the views. Each view module is a pure renderer
// (data in, DOM out); this file decides *which* one is showing.
//
//   api.js       — every server request
//   router.js    — back/forward history
//   search.js    — search box + live suggestions
//   shortcuts.js — global keyboard shortcuts
//   overview.js, tree.js, lists.js, graph.js, explain.js — the views

import { fetchExplain, fetchGraph, fetchMap } from "./api.js";
import { createRouter } from "./router.js";
import { setupSearch } from "./search.js";
import { setupShortcuts } from "./shortcuts.js";
import { renderOverview } from "./overview.js";
import { renderTree } from "./tree.js";
import { renderHotspots, renderDead, renderCycles } from "./lists.js";
import { renderGraph } from "./graph.js";
import { renderExplain } from "./explain.js";

const $ = (id) => document.getElementById(id);

const views = {
  overview: $("view-overview"),
  tree: $("view-tree"),
  hotspots: $("view-hotspots"),
  dead: $("view-dead"),
  cycles: $("view-cycles"),
  graph: $("view-graph"),
  explain: $("view-explain"),
};
const navItems = [...document.querySelectorAll(".nav-item")];

let mapResult = null;
let graphResult = null;

const router = createRouter(render);
const openSymbol = (name) => router.push({ type: "symbol", name });

function message(container, text) {
  container.replaceChildren();
  const p = document.createElement("p");
  p.className = "muted";
  p.textContent = text;
  container.appendChild(p);
}

function updateChrome(entry) {
  $("nav-back").disabled = !router.canGoBack();
  $("nav-forward").disabled = !router.canGoForward();

  const crumb = $("crumb");
  crumb.replaceChildren();
  if (entry.type === "symbol") {
    const label = document.createElement("span");
    label.className = "muted";
    label.textContent = "Explaining ";
    const name = document.createElement("strong");
    name.textContent = entry.name;
    crumb.append(label, name);
  }
  for (const btn of navItems) {
    btn.classList.toggle("active", entry.type === "tab" && btn.dataset.view === entry.name);
  }
}

const tabRenderers = {
  overview: () => renderOverview(views.overview, mapResult, openSymbol),
  tree: () => renderTree(views.tree, graphResult.symbols, openSymbol),
  hotspots: () => renderHotspots(views.hotspots, mapResult.hotspots, openSymbol),
  dead: () => renderDead(views.dead, mapResult.dead, openSymbol),
  cycles: () => renderCycles(views.cycles, mapResult.cycles),
  graph: () => renderGraph($("graph"), $("graph-legend"), graphResult, openSymbol),
};

function render() {
  const entry = router.current();
  const visible = entry.type === "symbol" ? "explain" : entry.name;
  for (const [key, el] of Object.entries(views)) el.hidden = key !== visible;
  updateChrome(entry);

  if (entry.type === "symbol") return renderSymbol(entry.name);
  if (mapResult && graphResult) tabRenderers[entry.name]?.();
}

async function renderSymbol(name) {
  message(views.explain, `Looking up ${name}…`);
  try {
    const data = await fetchExplain(name);
    // A slow response mustn't overwrite a view the user already left.
    const now = router.current();
    if (now.type !== "symbol" || now.name !== name) return;
    renderExplain(views.explain, data, openSymbol);
  } catch (e) {
    message(views.explain, `Couldn't explain "${name}": ${e.message}`);
  }
}

async function loadData() {
  try {
    [mapResult, graphResult] = await Promise.all([fetchMap(), fetchGraph()]);
    render();
  } catch (e) {
    message(views.overview, `Couldn't load the index: ${e.message}. Run \`idari index\` first, then reload.`);
  }
}

setupSearch({
  form: $("search-form"),
  input: $("search"),
  list: $("suggestions"),
  getSymbols: () => graphResult?.symbols,
  onPick: openSymbol,
});

setupShortcuts({
  focusSearch: () => {
    $("search").focus();
    $("search").select();
  },
  back: router.back,
  forward: router.forward,
});

$("nav-back").addEventListener("click", router.back);
$("nav-forward").addEventListener("click", router.forward);
for (const btn of navItems) {
  btn.addEventListener("click", () => router.push({ type: "tab", name: btn.dataset.view }));
}

render();
loadData();
