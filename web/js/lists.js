// Hotspots / dead-code / cycles views — all three are already computed
// server-side by `idari map` (src/query/map.rs); this only renders them.
// Kept in one file since the three are the same shape (a ranked or
// grouped list), unlike `tree.js`/`graph.js` which are genuinely different
// rendering strategies.

function emptyState(container, text) {
  const p = document.createElement("p");
  p.className = "muted";
  p.textContent = text;
  container.appendChild(p);
}

export function renderHotspots(container, hotspots, onSelect) {
  container.replaceChildren();
  const h2 = document.createElement("h2");
  h2.textContent = `Hotspots — highest fan-in (${hotspots.length})`;
  container.appendChild(h2);
  if (hotspots.length === 0) return emptyState(container, "None found — index may be empty or unresolved.");

  const ul = document.createElement("ul");
  ul.className = "preview-list";
  for (const [s, n] of hotspots) {
    const li = document.createElement("li");
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = `${s.kind.toLowerCase()} · ${s.qualified}`;
    name.addEventListener("click", () => onSelect(s.name));
    const count = document.createElement("span");
    count.className = "count";
    count.textContent = `${n} caller${n === 1 ? "" : "s"}`;
    li.append(name, count);
    ul.appendChild(li);
  }
  container.appendChild(ul);
}

export function renderDead(container, dead, onSelect) {
  container.replaceChildren();
  const h2 = document.createElement("h2");
  h2.textContent = `Possibly dead code (${dead.length})`;
  container.appendChild(h2);
  const note = document.createElement("p");
  note.className = "muted";
  note.textContent = "No detected callers — entry points and dynamically-invoked code will show up here too, so treat this as a starting point to check, not a verdict.";
  container.appendChild(note);
  if (dead.length === 0) return emptyState(container, "None found.");

  const ul = document.createElement("ul");
  ul.className = "preview-list";
  const sorted = [...dead].sort((a, b) => a.qualified.localeCompare(b.qualified));
  for (const s of sorted) {
    const li = document.createElement("li");
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = `${s.kind.toLowerCase()} · ${s.qualified}`;
    name.addEventListener("click", () => onSelect(s.name));
    const loc = document.createElement("span");
    loc.className = "count";
    const span = s.spans[0];
    loc.textContent = span ? `${span.file}:${span.start_line}` : "";
    li.append(name, loc);
    ul.appendChild(li);
  }
  container.appendChild(ul);
}

export function renderCycles(container, cycles) {
  container.replaceChildren();
  const h2 = document.createElement("h2");
  h2.textContent = `Import cycles (${cycles.length})`;
  container.appendChild(h2);
  const note = document.createElement("p");
  note.className = "muted";
  note.textContent = "Each line is a loop of modules that depend on each other — built only from confidently-resolved calls, never a guess, so a reported cycle is worth investigating.";
  container.appendChild(note);
  if (cycles.length === 0) return emptyState(container, "None found.");

  const ul = document.createElement("ul");
  ul.className = "preview-list";
  for (const cycle of cycles) {
    const li = document.createElement("li");
    li.textContent = cycle.join(" → ");
    ul.appendChild(li);
  }
  container.appendChild(ul);
}
