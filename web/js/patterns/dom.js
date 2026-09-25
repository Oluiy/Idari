// Small DOM helpers shared by every pattern card.

export function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

// A clickable symbol name: opens it in the Explain view.
export function symlink(name, onSelect) {
  const btn = el("button", "symlink", name);
  btn.type = "button";
  btn.addEventListener("click", () => onSelect(name));
  return btn;
}

// A comma-separated line of symlinks, optionally with a prefix.
export function linkList(names, onSelect, prefix = "") {
  const line = el("div", "pattern-members");
  if (prefix) line.append(prefix);
  names.forEach((name, i) => {
    if (i > 0) line.append(", ");
    line.appendChild(symlink(name, onSelect));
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

export function where(ref) {
  return el("span", "muted", `${ref.file}:${ref.line}`);
}

// One pattern card: a labelled heading, optional body lines, and the step a
// developer should follow ("To add one: ...").
export function card({ label, head, confidence, lines = [], recipe }) {
  const node = el("div", "pattern-card");
  const h3 = el("h3");
  h3.append(el("span", "badge", label), " ", ...head);
  const badge = confidenceBadge(confidence);
  if (badge) h3.append(" ", badge);
  node.appendChild(h3);
  for (const line of lines) if (line) node.appendChild(line);
  if (recipe) node.appendChild(el("div", "field muted", recipe));
  return node;
}
