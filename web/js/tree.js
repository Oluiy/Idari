// The module map: a native, collapsible tree grouped by module path, using
// <details>/<summary> rather than hand-rolled expand/collapse — keyboard-
// and screen-reader-accessible for free, and no crossing-lines hairball:
// you only ever see what you've expanded.
//
// Module paths use three different separators depending on the language —
// `.` (Python, Java, C#), `/` (Go, JS/TS), `::` (Rust) — so they're split
// on all three. Splitting on `.` alone (the old behavior) collapsed every
// Go, JS and Rust path into a single flat node, which made the "map" a list.

import { button, el, pageHeader } from "./ui.js";

const SEPARATOR = /::|[./]/;

/** Symbols as nested folders: `a.b.C` goes in a -> b, as C. */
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

/** Symbols in a folder and every folder inside it: the `(12)` beside its name. */
function countAll(node) {
  let n = node.symbols.length;
  for (const child of node.children.values()) n += countAll(child);
  return n;
}

/**
 * Highlights the matched substring without touching innerHTML — the text
 * comes from indexed source, so it's built from text nodes only.
 */
function highlighted(text, query) {
  const frag = document.createDocumentFragment();
  const i = query ? text.toLowerCase().indexOf(query) : -1;
  if (i < 0) {
    frag.append(text);
    return frag;
  }
  frag.append(text.slice(0, i), el("mark", null, text.slice(i, i + query.length)), text.slice(i + query.length));
  return frag;
}

/** One folder level: a collapsible row per sub-folder, then its own symbols. */
function renderNode(node, depth, parentEl, onSelect, query, openAll) {
  for (const key of [...node.children.keys()].sort()) {
    const child = node.children.get(key);
    const details = el("details");
    // Top level open by default; everything open while filtering, so a
    // match is never hidden three collapsed levels down.
    details.open = openAll || depth === 0;
    const summary = el("summary");
    summary.append(el("span", "seg", key), el("span", "n", `(${countAll(child)})`));
    details.append(summary);
    renderNode(child, depth + 1, details, onSelect, query, openAll);
    parentEl.append(details);
  }

  if (node.symbols.length > 0) {
    const ul = el("ul");
    for (const s of [...node.symbols].sort((a, b) => a.name.localeCompare(b.name))) {
      // A real button, not a clickable <li>: reachable with Tab and
      // activated with Enter, which a bare list item never was.
      const btn = el("button", "sym");
      btn.title = s.qualified;
      const label = el("span");
      label.append(highlighted(s.name, query));
      btn.append(el("span", `dot kind-${s.kind}`), label);
      btn.addEventListener("click", () => onSelect(s.name));
      const li = el("li");
      li.append(btn);
      ul.append(li);
    }
    parentEl.append(ul);
  }
}

// Each colour, and what it's called in each language Idari reads (on hover).
const LEGEND = [
  ["Function", "function / method", "Code that does something when called. Python def, JS/TS function, Java/C# method, Go func, Rust fn."],
  ["Class", "class / struct", "A type that groups data and the functions working on it. Python/JS/TS/Java/C# class or record, Go and Rust struct."],
  ["Interface", "interface / trait", "A promise of which methods a type has, without the code. Java/C#/TS/Go interface, Rust trait. (Python has none: a Protocol or ABC shows as a class.)"],
  ["Enum", "enum", "A fixed list of named choices (like Red, Green, Blue)."],
  ["Const", "constant / field / property", "A named value: a constant, or a piece of data stored in a class or struct."],
  ["TypeAlias", "type alias", "A new name for an existing type. TS type, Go type X Y, Rust type."],
];

/** The colour key under the toolbar. */
function renderLegend() {
  const legend = el("div", "legend");
  for (const [kind, label, tip] of LEGEND) {
    const item = el("span");
    item.title = tip;
    item.append(el("span", `dot kind-${kind}`), label);
    legend.append(item);
  }
  return legend;
}

/** The page: filter + expand/collapse buttons, the colour key, then the tree. */
export function renderTree(container, symbols, onSelect) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Browse code",
    sub: "Every module and what's defined in it, as a folder tree.",
    howto: "Each module is a file or folder. Expand it to see what's inside; the dot's colour says what each item is (hover a colour in the key for its name in your language). Click an item to open it.",
  });

  if (symbols.length === 0) {
    container.append(el("p", "muted", "Nothing indexed yet — run `idari index` first."));
    return;
  }

  const tree = el("div");
  tree.id = "tree";
  const setAll = (open) => tree.querySelectorAll("details").forEach((d) => (d.open = open));
  const filter = el("input", "filter");
  filter.type = "search";
  filter.placeholder = "Filter by name or path…";
  const toolbar = el("div", "tree-toolbar");
  toolbar.append(filter, button("Expand all", () => setAll(true)), button("Collapse all", () => setAll(false)));
  const status = el("p", "muted");
  container.append(toolbar, renderLegend(), status, tree);

  // Redraws the tree with only the symbols matching the filter.
  function draw() {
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
    renderNode(buildTree(shown), 0, tree, onSelect, query, Boolean(query));
  }

  // Debounced: re-rendering a large repo's tree on every keystroke is
  // noticeable; ~120ms is imperceptible while typing and avoids that.
  let timer;
  filter.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(draw, 120);
  });

  draw();
}
