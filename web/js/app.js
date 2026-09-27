// Entry point: loads the index data once, then connects the router,
// search, shortcuts and guide to the pages. Each page module is a pure
// renderer (data in, DOM out); this file decides which one is showing.
//
//   api.js        every server request        router.js    back/forward history
//   search.js     top-bar search              shortcuts.js keyboard shortcuts
//   guide.js      the guided walkthrough      ui.js        shared building blocks
//   links.js      diagram connectors
//   Pages: overview.js, entry.js, routes.js, architecture.js (+ arch-model.js),
//   patterns/index.js, tree.js, lists.js, symbol.js

import { fetchExplain, fetchGraph, fetchMap, fetchRoutes, fetchTour } from "./api.js";
import { renderArchitecture } from "./architecture.js";
import { renderEntry } from "./entry.js";
import { setupGuide } from "./guide.js";
import { renderCycles, renderDead, renderHotspots } from "./lists.js";
import { renderOverview } from "./overview.js";
import { renderPatterns } from "./patterns/index.js";
import { createRouter } from "./router.js";
import { renderRoutes } from "./routes.js";
import { setupSearch } from "./search.js";
import { setupShortcuts } from "./shortcuts.js";
import { renderSymbol } from "./symbol.js";
import { renderTree } from "./tree.js";
import { el } from "./ui.js";

const $ = (id) => document.getElementById(id);

const PAGES = ["overview", "entry", "routes", "architecture", "patterns", "browse", "hotspots", "dead", "cycles"];
const views = Object.fromEntries([...PAGES, "symbol"].map((p) => [p, $(`view-${p}`)]));
const navItems = [...document.querySelectorAll(".nav-item")];

const data = { map: null, graph: null, tour: null, routes: null };

const router = createRouter(render);
// The two ways to move: open a symbol's page, or a page from the side bar.
const openSymbol = (name) => router.push({ type: "symbol", name });
const go = (page) => router.push({ type: "tab", name: page });

// Page name -> how to draw it. To add a page: a <section id="view-NAME"> and
// a nav button in index.html, its name in PAGES, and a line here.
const pages = {
  overview: () => renderOverview(views.overview, data, openSymbol, go),
  entry: () => renderEntry(views.entry, data.tour, openSymbol),
  routes: () => renderRoutes(views.routes, data.routes, openSymbol),
  architecture: () => renderArchitecture(views.architecture, data.graph, openSymbol),
  patterns: () => renderPatterns(views.patterns, data.map.patterns, openSymbol),
  browse: () => renderTree(views.browse, data.graph.symbols, openSymbol),
  hotspots: () => renderHotspots(views.hotspots, data.map.hotspots, openSymbol),
  dead: () => renderDead(views.dead, data.map.dead, openSymbol),
  cycles: () => renderCycles(views.cycles, data.map.cycles),
};

/** Replaces a page with one line of text (loading, or an error). */
function message(container, text) {
  container.replaceChildren(el("p", "muted", text));
}

/** Shows the page the router is on: hides the others, updates the nav. */
function render() {
  const entry = router.current();
  if (entry.type === "tab" && !PAGES.includes(entry.name)) entry.name = "overview"; // unknown #/page
  const visible = entry.type === "symbol" ? "symbol" : entry.name;
  for (const [key, view] of Object.entries(views)) view.hidden = key !== visible;
  $("nav-back").disabled = !router.canGoBack();
  $("nav-forward").disabled = !router.canGoForward();
  for (const btn of navItems) {
    btn.classList.toggle("active", entry.type === "tab" && btn.dataset.view === entry.name);
  }
  window.scrollTo(0, 0);

  if (entry.type === "symbol") return showSymbol(entry.name);
  if (data.map && data.graph) pages[entry.name]?.();
  else message(views[visible], "Loading the index…");
}

/** Fetches one symbol's details and draws its page. */
async function showSymbol(name) {
  message(views.symbol, `Looking up ${name}…`);
  try {
    const result = await fetchExplain(name);
    // A slow response mustn't overwrite a page the user already left.
    const now = router.current();
    if (now.type !== "symbol" || now.name !== name) return;
    renderSymbol(views.symbol, result, openSymbol);
  } catch (e) {
    message(views.symbol, `Couldn't open "${name}": ${e.message}`);
  }
}

/** Fetches everything the pages need, once, then draws the current page. */
async function load() {
  try {
    [data.map, data.graph] = await Promise.all([fetchMap(), fetchGraph()]);
    // Entry points are a nice-to-have: the rest of the app works without them.
    data.tour = await fetchTour().catch(() => ({ services: [] }));
    data.routes = await fetchRoutes().catch(() => ({ routes: [], links: [], unmatched: [] }));
    render();
  } catch (e) {
    message(views.overview, `Couldn't load the index: ${e.message}. Run \`idari index\` first, then reload.`);
  }
}

setupSearch({
  form: $("search-form"),
  input: $("search"),
  list: $("suggestions"),
  getSymbols: () => data.graph?.symbols,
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

/**
 * The tour's example function: one a beginner can read. Its name is
 * unique (no "pick one of 6"), and it has both callers and callees through
 * non-guess links, so both sides of its page show something. Best is the
 * one with the most on its weaker side.
 */
function tourExample() {
  const { symbols = [], edges = [] } = data.graph || {};
  const count = new Map();
  for (const s of symbols) count.set(s.name, (count.get(s.name) || 0) + 1);
  const ins = new Map();
  const outs = new Map();
  for (const e of edges) {
    if (e.kind !== "Calls" || e.confidence === "Guess") continue;
    outs.set(e.src, (outs.get(e.src) || 0) + 1);
    ins.set(e.dst, (ins.get(e.dst) || 0) + 1);
  }
  let best = null;
  let bestScore = 0;
  for (const s of symbols) {
    if ((s.kind !== "Function" && s.kind !== "Method") || count.get(s.name) !== 1) continue;
    const score = Math.min(ins.get(s.id) || 0, outs.get(s.id) || 0, 6);
    if (score > bestScore) [best, bestScore] = [s.name, score];
  }
  return best;
}

setupGuide({
  button: $("guide-start"),
  go,
  openExample: async () => {
    const name = tourExample();
    if (name) openSymbol(name);
    return Boolean(name);
  },
});

$("nav-back").addEventListener("click", router.back);
$("nav-forward").addEventListener("click", router.forward);
for (const btn of navItems) btn.addEventListener("click", () => go(btn.dataset.view));

render();
load();
