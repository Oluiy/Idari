// The module map: a native, collapsible tree grouped by module path
// (`a.b.c` -> nested `a` > `b` > `c`), using <details>/<summary> rather
// than hand-rolled JS expand/collapse — keyboard- and screen-reader-
// accessible for free, and there is no crossing-lines hairball to get lost
// in: you only ever see what you've expanded.

function buildTree(symbols) {
  const root = { children: new Map(), symbols: [] };
  for (const s of symbols) {
    if (s.kind === "Module") continue; // one per file, bookkeeping only — not a useful node here
    const parts = s.module_path ? s.module_path.split(".") : [];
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

function renderNode(node, depth, parentEl, onSelect) {
  const keys = [...node.children.keys()].sort();
  for (const key of keys) {
    const child = node.children.get(key);
    const details = document.createElement("details");
    if (depth === 0) details.open = true; // a starting view, not everything expanded

    const summary = document.createElement("summary");
    const seg = document.createElement("span");
    seg.className = "seg";
    seg.textContent = key;
    const n = document.createElement("span");
    n.className = "n";
    n.textContent = `(${countAll(child)})`;
    summary.append(seg, n);
    details.appendChild(summary);

    renderNode(child, depth + 1, details, onSelect);
    parentEl.appendChild(details);
  }

  if (node.symbols.length > 0) {
    const ul = document.createElement("ul");
    const sorted = [...node.symbols].sort((a, b) => a.name.localeCompare(b.name));
    for (const s of sorted) {
      const li = document.createElement("li");
      li.className = "sym";
      li.title = s.qualified;
      const dot = document.createElement("span");
      dot.className = `dot kind-${s.kind}`;
      const label = document.createElement("span");
      label.textContent = s.name;
      li.append(dot, label);
      li.addEventListener("click", () => onSelect(s.name));
      ul.appendChild(li);
    }
    parentEl.appendChild(ul);
  }
}

export function renderTree(container, symbols, onSelect) {
  container.replaceChildren();
  const h2 = document.createElement("h2");
  h2.textContent = "Module map";
  container.appendChild(h2);

  if (symbols.length === 0) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = "Nothing indexed yet — run `idari index` first.";
    container.appendChild(p);
    return;
  }

  const legend = document.createElement("div");
  legend.className = "legend";
  for (const [kind, label] of [
    ["Function", "function/method"],
    ["Class", "class"],
    ["Interface", "interface"],
    ["Enum", "enum"],
    ["Const", "const"],
    ["TypeAlias", "type"],
  ]) {
    const span = document.createElement("span");
    const dot = document.createElement("span");
    dot.className = `dot kind-${kind}`;
    span.append(dot, document.createTextNode(label));
    legend.appendChild(span);
  }
  container.appendChild(legend);

  const tree = document.createElement("div");
  tree.id = "tree";
  renderNode(buildTree(symbols), 0, tree, onSelect);
  container.appendChild(tree);
}
