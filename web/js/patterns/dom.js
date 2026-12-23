// Small DOM helpers shared by every pattern card.

import { el, pathLabel, symlink } from "../ui.js";

// One copy of each building block: the pattern cards use ui.js's.
export { el, symlink };

/** A comma-separated line of clickable names, with an optional prefix. */
export function linkList(names, onSelect, prefix = "") {
  const line = el("div", "pattern-members");
  if (prefix) line.append(prefix);
  // Members in different modules can share a bare name (four handlers all
  // called `count`); listing it four times says nothing, so collapse it.
  const seen = new Map();
  for (const n of names) seen.set(n, (seen.get(n) || 0) + 1);
  [...seen].forEach(([name, n], i) => {
    if (i > 0) line.append(", ");
    line.appendChild(symlink(name, onSelect));
    if (n > 1) line.append(` ×${n}`);
  });
  return line;
}

// The API sends "Exact" | "Likely" | "Guess". Exact shows no badge.
export function confidenceBadge(confidence, title) {
  if (!confidence || confidence === "Exact") return null;
  const lower = confidence.toLowerCase();
  const badge = el("span", `badge confidence-${lower}`, lower);
  if (title) badge.title = title;
  return badge;
}

// Folder-like first segments that don't tell one module from another.
const GENERIC = new Set(["crate", "src", "app", "lib", "backend", "frontend", "internal", "pkg"]);

/** The top-level module a symbol is in (`IdentityService`), or "". */
function moduleOf(ref) {
  const parts = (ref.qualified || "").split(/::|[./]/).filter(Boolean);
  return parts.slice(0, -1).find((p) => !GENERIC.has(p)) || "";
}

// Where a finding lives: its module (so same-named findings in different
// services are told apart), then the end of the path; full path on hover.
export function where(ref) {
  const label = pathLabel(ref.file, ref.line);
  const module = moduleOf(ref);
  if (module) label.textContent = `${module} · ${label.textContent}`;
  return label;
}

// One pattern card: a labelled heading, optional body lines, and the step a
// developer should follow ("To add one: ...").
export function card({ label, head, confidence, lines = [], recipe }) {
  const node = el("div", "pattern-card");
  const h3 = el("h3");
  // The location goes last, on its own line, after the confidence badge.
  const location = head.filter((n) => n instanceof Node && n.classList?.contains("path"));
  h3.append(el("span", "badge", label), " ", ...head.filter((n) => !location.includes(n)));
  const badge = confidenceBadge(confidence);
  if (badge) h3.append(" ", badge);
  h3.append(...location);
  node.appendChild(h3);
  for (const line of lines) if (line) node.appendChild(line);
  if (recipe) node.appendChild(el("div", "field muted", recipe));
  return node;
}
