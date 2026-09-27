// Architecture: modules as boxes in dependency layers (arch-model.js), with
// a panel explaining the selected box. Replaces the old circular graph,
// which drew every symbol and read as noise.

import { buildModel, defaultDepth } from "./arch-model.js";
import { drawLinks, keepDrawn } from "./links.js";
import { button, el, kindDot, pageHeader, plural, sectionTitle, symlink } from "./ui.js";

// The side panel lists a module's main symbols in this order, at most PANEL_SYMBOLS.
const KIND_ORDER = ["Interface", "Class", "Enum", "Function", "Method"];
const PANEL_SYMBOLS = 12;

let observer; // redraws the lines when the layout changes size

/** The page: detail buttons, legend, the layered diagram and its side panel. */
export function renderArchitecture(container, graph, onSelect) {
  observer?.disconnect();
  container.replaceChildren();
  let depth = defaultDepth(graph);

  const less = button("− Less detail", () => setDepth(depth - 1));
  const more = button("+ More detail", () => setDepth(depth + 1));
  pageHeader(container, {
    title: "Architecture",
    sub: "Each box is a module. Arrows point from code that uses a module to the module it uses.",
    howto: "Each box is a folder or file of code. Each column is a layer: a box uses the boxes to its right. Leftmost: where the app starts. Rightmost: the foundation the rest relies on. Hover a box to see its lines; click it to look inside.",
    actions: [less, more],
  });

  const legend = el("div", "diagram-legend");
  // One line per kind of arrow, with a longer explanation on hover.
  for (const [cls, text, tip] of [
    ["", "uses", "Solid line: the code on the left calls or imports the code on the right. Idari followed a real import, so this is certain."],
    ["dashed", "probably uses", "Dashed line: Idari matched the call by type or by name, not by an import. Likely right, but worth checking."],
    ["amber", "loop: they use each other", "Amber dashed line going left: two boxes depend on each other, so neither can change alone. Worth untangling."],
    ["green", "lines of the box you point at", "Green: every line into or out of the box under your mouse (or the one you clicked)."],
  ]) {
    const item = el("span");
    item.title = tip;
    item.append(el("span", `swatch-line ${cls}`), text);
    legend.append(item);
  }

  const wrap = el("div", "diagram-wrap");
  const diagram = el("div", "diagram");
  const panel = el("aside", "card side-panel");
  wrap.append(diagram, panel);
  container.append(legend, wrap);

  let paths = [];
  let nodes = new Map();
  let model;

  // Coarser or finer boxes (1 = top folders only), then redraw.
  function setDepth(d) {
    depth = Math.max(1, Math.min(6, d));
    draw();
  }

  // Lays out the columns of boxes, then the lines between them.
  function draw() {
    model = buildModel(graph, depth);
    less.disabled = depth <= 1;
    diagram.replaceChildren();
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.classList.add("links");
    const columns = el("div", "columns");
    nodes = new Map();
    model.columns.forEach((col, i) => {
      const column = el("div", "column");
      const last = i === model.columns.length - 1;
      const title = el("div", "column-title", i === 0 ? "Starts here" : last ? "Foundation" : `Layer ${i + 1}`);
      title.title = i === 0
        ? "Nothing else uses these: entry points like pages, main or config."
        : last
          ? "Used by the layers to the left, uses nothing further right: the base the app is built on."
          : `Used by the layers to the left; uses the layers to the right.`;
      column.append(title);
      for (const g of col) {
        const node = el("div", "node");
        node.append(el("div", "node-name", g.key), el("div", "node-meta", plural(g.symbols.length, "symbol")),
          el("div", "node-meta", `uses ${g.out.size} · used by ${g.in.size}`));
        node.title = g.key;
        node.addEventListener("mouseenter", () => highlight(g.key));
        node.addEventListener("mouseleave", () => highlight(selected));
        node.addEventListener("click", () => select(g.key));
        nodes.set(g.key, node);
        column.append(node);
      }
      columns.append(column);
    });
    diagram.append(svg, columns);
    observer?.disconnect();
    observer = keepDrawn(diagram, () => {
      const links = [];
      for (const g of model.groups.values()) {
        for (const [to, n] of g.out) {
          if (!nodes.has(g.key) || !nodes.has(to)) continue;
          links.push({ from: nodes.get(g.key), to: nodes.get(to), key: [g.key, to], n });
        }
      }
      paths = drawLinks(diagram, svg, links).map((p, i) => ({ path: p, key: links[i].key }));
      highlight(selected);
    });
    if (selected && !model.groups.has(selected)) selected = null;
    select(selected);
  }

  let selected = null;

  // Lights up one box and its lines, and dims the rest (no key: all normal).
  function highlight(key) {
    for (const { path, key: [a, b] } of paths) {
      const hot = key && (a === key || b === key);
      path.classList.toggle("hot", Boolean(hot));
      path.classList.toggle("dim", Boolean(key) && !hot);
    }
    const related = new Set([key]);
    if (key && model.groups.has(key)) {
      const g = model.groups.get(key);
      [...g.out.keys(), ...g.in.keys()].forEach((k) => related.add(k));
    }
    for (const [k, node] of nodes) {
      node.classList.toggle("active", k === key);
      node.classList.toggle("dim", Boolean(key) && !related.has(k));
    }
  }

  // Pins a box: keeps it lit and shows it in the side panel.
  function select(key) {
    selected = key;
    highlight(key);
    if (key) renderPanel(panel, model.groups.get(key), onSelect, select);
    else renderIndex(panel, model, select);
  }

  draw();
}

/** A clickable module name with a count beside it, for the side panel lists. */
function moduleItem(key, count, onPick) {
  const li = el("li");
  const b = el("button", "symlink", key);
  b.title = key;
  b.addEventListener("click", () => onPick(key));
  li.append(b, el("span", "count-pill", count));
  return li;
}

/** "Uses (3)" / "Used by (2)": the modules on one side, most links first. */
function depList(title, map, onPick) {
  const box = el("div");
  box.append(sectionTitle(`${title} (${map.size})`));
  if (!map.size) {
    box.append(el("div", "faint", "none"));
    return box;
  }
  const ul = el("ul", "side-list");
  for (const [key, n] of [...map].sort((a, b) => b[1] - a[1])) ul.append(moduleItem(key, `${n}×`, onPick));
  box.append(ul);
  return box;
}

/** Nothing selected yet: every module, largest first, as a way in. */
function renderIndex(panel, model, onPick) {
  panel.replaceChildren();
  panel.append(el("h3", null, "Modules"), el("p", "muted", "Click a box, or pick one here, to see what's inside and what it connects to."));
  const ul = el("ul", "side-list");
  const all = [...model.groups.values()].filter((g) => g.symbols.length).sort((a, b) => b.symbols.length - a.symbols.length);
  for (const g of all) ul.append(moduleItem(g.key, String(g.symbols.length), onPick));
  panel.append(ul);
}

/** One module selected: what it uses, what uses it, and its main symbols. */
function renderPanel(panel, g, onSelect, onPick) {
  panel.replaceChildren();
  const clear = el("button", "btn btn-ghost back-btn", "← All modules");
  clear.addEventListener("click", () => onPick(null));
  panel.append(clear, el("h3", null, g.key), el("div", "muted", plural(g.symbols.length, "symbol")));
  panel.append(depList("Uses", g.out, onPick), depList("Used by", g.in, onPick));

  panel.append(sectionTitle("Main symbols"));
  const ul = el("ul", "side-list");
  const rank = (s) => (KIND_ORDER.indexOf(s.kind) + 1) || 99;
  for (const s of [...g.symbols].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name)).slice(0, PANEL_SYMBOLS)) {
    const li = el("li");
    const left = el("span", "inline-row");
    left.append(kindDot(s.kind), symlink(s.name, onSelect));
    li.append(left);
    ul.append(li);
  }
  panel.append(ul);
  if (g.symbols.length > PANEL_SYMBOLS) {
    panel.append(el("div", "faint", `+${g.symbols.length - PANEL_SYMBOLS} more: use Browse code or search to see them all.`));
  }
}
