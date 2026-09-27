// The module map: a native, collapsible tree grouped by module path, using
// <details>/<summary> rather than hand-rolled expand/collapse — keyboard-
// and screen-reader-accessible for free, and no crossing-lines hairball:
// you only ever see what you've expanded.
//
// Module paths use three different separators depending on the language —
// `.` (Python, Java, C#), `/` (Go, JS/TS), `::` (Rust) — so they're split
// on all three. Splitting on `.` alone (the old behavior) collapsed every
// Go, JS and Rust path into a single flat node, which made the "map" a list.

import { pageHeader } from "./ui.js";

const SEPARATOR = /::|[./]/;

function buildTree(symbols) {
  const root = { children: new Map(), symbols: [] };
  for (const s of symbols) {
    if (s.kind === "Module") continue; // one per file, bookkeeping only — not a useful node here
    const parts = s.module_path ? s.module_path.split(SEPARATOR).filter(Boolean) : [];
    let node = root;
    for (const part of parts) {
      if (!node.children.has(part)) node.children.set(part, { children: new Map(), symbols: [] });
      node = node.children.get(part);
    }
    node.symbols.push(s);
  }
  return root;
}

function countAll(node) {
  let n = node.symbols.length;
  for (const child of node.children.values()) n += countAll(child);
  return n;
}

/// Highlights the matched substring without touching innerHTML — the text
/// comes from indexed source, so it's built from text nodes only.
function highlighted(text, query) {
  const frag = document.createDocumentFragment();
  if (!query) {
    frag.append(text);
    return frag;
  }
  const i = text.toLowerCase().indexOf(query);
  if (i < 0) {
    frag.append(text);
    return frag;
  }
  const mark = document.createElement("mark");
  mark.textContent = text.slice(i, i + query.length);
  frag.append(text.slice(0, i), mark, text.slice(i + query.length));
  return frag;
}

function renderNode(node, depth, parentEl, onSelect, query, openAll) {
  const keys = [...node.children.keys()].sort();
  for (const key of keys) {
    const child = node.children.get(key);
    const details = document.createElement("details");
    // Top level open by default; everything open while filtering, so a
    // match is never hidden three collapsed levels down.
    details.open = openAll || depth === 0;

    const summary = document.createElement("summary");
    const seg = document.createElement("span");
    seg.className = "seg";
    seg.textContent = key;
    const n = document.createElement("span");
    n.className = "n";
    n.textContent = `(${countAll(child)})`;
    summary.append(seg, n);
    details.appendChild(summary);

    renderNode(child, depth + 1, details, onSelect, query, openAll);
    parentEl.appendChild(details);
  }

  if (node.symbols.length > 0) {
    const ul = document.createElement("ul");
    const sorted = [...node.symbols].sort((a, b) => a.name.localeCompare(b.name));
    for (const s of sorted) {
      const li = document.createElement("li");
      // A real button, not a clickable <li>: reachable with Tab and
      // activated with Enter, which a bare list item never was.
      const btn = document.createElement("button");
      btn.className = "sym";
      btn.title = s.qualified;
      const dot = document.createElement("span");
      dot.className = `dot kind-${s.kind}`;
      const label = document.createElement("span");
      label.appendChild(highlighted(s.name, query));
      btn.append(dot, label);
      btn.addEventListener("click", () => onSelect(s.name));
      li.appendChild(btn);
      ul.appendChild(li);
    }
    parentEl.appendChild(ul);
  }
}

function renderLegend() {
  const legend = document.createElement("div");
  legend.className = "legend";
  for (const [kind, label] of [
    ["Function", "function / method"],
    ["Class", "class / struct"],
    ["Interface", "interface / trait"],
    ["Enum", "enum"],
    ["Const", "constant / field / property"],
    ["TypeAlias", "type alias"],
  ]) {
    const span = document.createElement("span");
    const dot = document.createElement("span");
    dot.className = `dot kind-${kind}`;
    span.append(dot, document.createTextNode(label));
    legend.appendChild(span);
  }
  return legend;
}

export function renderTree(container, symbols, onSelect) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Browse code",
    sub: "Every module and what's defined in it, as a folder tree.",
    howto: "Expand a module to see its classes and functions; click one to open it. Type in the filter to find something when you know part of its name.",
  });

  if (symbols.length === 0) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = "Nothing indexed yet — run `idari index` first.";
    container.appendChild(p);
    return;
  }

  const toolbar = document.createElement("div");
  toolbar.className = "tree-toolbar";
  const filter = document.createElement("input");
  filter.type = "search";
  filter.className = "filter";
  filter.placeholder = "Filter by name or path…";
  const expand = document.createElement("button");
  expand.className = "btn";
  expand.textContent = "Expand all";
  const collapse = document.createElement("button");
  collapse.className = "btn";
  collapse.textContent = "Collapse all";
  toolbar.append(filter, expand, collapse);
  container.append(toolbar, renderLegend());

  const status = document.createElement("p");
  status.className = "muted";
  const tree = document.createElement("div");
  tree.id = "tree";
  container.append(status, tree);

  function draw(openAll = false) {
    const query = filter.value.trim().toLowerCase();
    const shown = query
      ? symbols.filter(
          (s) =>
            s.kind !== "Module" &&
            (s.name.toLowerCase().includes(query) || s.qualified.toLowerCase().includes(query)),
        )
      : symbols;
    tree.replaceChildren();
    status.textContent = query ? `${shown.length} match${shown.length === 1 ? "" : "es"}` : "";
    if (query && shown.length === 0) {
      status.textContent = `Nothing matches "${filter.value.trim()}".`;
      return;
    }
    renderNode(buildTree(shown), 0, tree, onSelect, query, openAll || Boolean(query));
  }

  // Debounced: re-rendering a large repo's tree on every keystroke is
  // noticeable; ~120ms is imperceptible while typing and avoids that.
  let timer;
  filter.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => draw(), 120);
  });
  expand.addEventListener("click", () => tree.querySelectorAll("details").forEach((d) => (d.open = true)));
  collapse.addEventListener("click", () => tree.querySelectorAll("details").forEach((d) => (d.open = false)));

  draw();
}
