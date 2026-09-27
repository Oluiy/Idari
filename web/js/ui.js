// Building blocks every page uses, so pages read as "what's on it", not DOM
// plumbing. Text always goes in via textContent (never innerHTML): symbol
// names and docs come from indexed source, which isn't trusted content.
//
// Styling: JS only sets class names (`el("p", "muted", …)`); every style is
// in web/css/. To restyle something, search web/css/ for its class. Which
// file holds which classes: CONTRIBUTING.md, "Changing how the web UI looks".

/** A new element with an optional class and text: `el("div", "card", "Hi")`. */
export function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = text;
  return node;
}

/** Title, one-line purpose, and a "how to use this page" strip. */
export function pageHeader(container, { title, sub, howto, actions = [] }) {
  const head = el("div", "page-head");
  const left = el("div");
  left.append(el("h1", "page-title", title));
  if (sub) left.append(el("p", "page-sub", sub));
  head.append(left);
  if (actions.length) {
    const box = el("div", "page-actions");
    box.append(...actions);
    head.append(box);
  }
  container.append(head);
  if (howto) {
    const strip = el("div", "howto");
    strip.append(el("strong", null, "How to use:"), el("span", null, howto));
    container.append(strip);
  }
}

/** A heading that starts a section within a page. */
export function sectionTitle(text) {
  return el("h2", "section-title", text);
}

/** A button that runs `onClick`; `variant` adds a style (e.g. "primary"). */
export function button(text, onClick, variant = "") {
  const b = el("button", `btn ${variant}`.trim(), text);
  b.type = "button";
  b.addEventListener("click", onClick);
  return b;
}

/** A big number with a label under it; clickable when `onClick` is given. */
export function stat(value, label, tone, onClick) {
  const card = el("div", `card stat ${tone || ""}`.trim());
  card.append(el("div", "stat-value", String(value)), el("div", "stat-label", label));
  if (onClick) {
    card.classList.add("clickable");
    card.addEventListener("click", onClick);
  }
  return card;
}

/** An empty state. The ✓ is for good news ("no cycles"); pass "○" when nothing was found. */
export function empty(title, text, icon = "✓") {
  const box = el("div", "empty");
  box.append(el("div", "empty-big", icon), el("div", null, title));
  if (text) box.append(el("div", "faint", text));
  return box;
}

/** The coloured dot for a symbol kind (colours: `.kind-*` in components.css). */
export function kindDot(kind) {
  const dot = el("span", `dot kind-${kind}`);
  dot.title = kindLabel(kind);
  return dot;
}

/** "TypeAlias" -> "type alias". */
export function kindLabel(kind) {
  return (kind || "").replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase();
}

/** A symbol name that opens the symbol's page. */
export function symlink(name, onSelect, label = name) {
  const b = el("button", "symlink", label);
  b.type = "button";
  b.title = `Open ${name}`;
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    onSelect(name);
  });
  return b;
}

/** A small rounded tag; `tone` is green, amber, red or blue. */
export function chip(text, tone = "") {
  return el("span", `chip ${tone ? `chip-${tone}` : ""}`.trim(), text);
}

/** "Exact" shows nothing; "Likely" / "Guess" are always labelled. */
export function confidenceChip(confidence) {
  if (!confidence || confidence === "Exact") return null;
  const c = chip(confidence.toLowerCase(), confidence === "Guess" ? "red" : "amber");
  c.title = confidence === "Guess"
    ? "Matched only by name: could be the wrong one"
    : "Matched through an import, a declared type or an interface: not textually certain";
  return c;
}

/** A span from the API as `file:line`. */
export function location(span) {
  return span ? `${span.file}:${span.start_line}` : "";
}

/** A card showing a ranked count as a small bar. */
export function bar(value, max, tone = "") {
  const b = el("span", `bar ${tone}`.trim());
  const fill = el("span");
  fill.style.width = `${Math.max(4, Math.round((value / Math.max(max, 1)) * 100))}%`;
  b.append(fill);
  return b;
}

/** "1 entry", "3 entries", "2 callers". */
export function plural(n, word) {
  if (n === 1) return `${n} ${word}`;
  const many = /[^aeiou]y$/.test(word) ? `${word.slice(0, -1)}ies` : `${word}s`;
  return `${n} ${many}`;
}

/** The end of a path is what identifies it: `…/routers/mentions.py`. */
export function shortPath(path, keep = 3) {
  const parts = (path || "").split("/");
  return parts.length > keep ? `…/${parts.slice(-keep).join("/")}` : path;
}

/** A file path (or `path:line`) that fits its box; the full path on hover. */
export function pathLabel(path, line) {
  const full = line ? `${path}:${line}` : path;
  const node = el("span", "path", line ? `${shortPath(path)}:${line}` : shortPath(path));
  node.title = full;
  return node;
}
