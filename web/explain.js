// Renders an ExplainResult (src/query/mod.rs) into a container element.
// All text is inserted via textContent/DOM properties, never innerHTML —
// symbol names, docstrings, and signatures come from whatever source code
// was indexed, which may not be trusted content, so string-concatenating
// them into HTML would be an XSS hole even on a localhost-only server.

const EFFECT_LABELS = {
  io: "file I/O",
  net: "network",
  db: "database",
  env: "environment",
  process: "subprocess",
  global_mut: "mutates globals",
};

export function renderExplain(container, data) {
  container.replaceChildren();

  if (data.matches.length === 0) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = `No symbol named "${data.query}" found in the index.`;
    container.appendChild(p);
    return;
  }

  if (data.matches.length > 1) {
    const p = document.createElement("p");
    p.className = "ambiguous";
    p.textContent = `${data.matches.length} symbols named "${data.query}" — showing all, none picked for you:`;
    container.appendChild(p);
  }

  for (const m of data.matches) {
    container.appendChild(renderMatch(m));
  }
}

function renderMatch(m) {
  const s = m.symbol;
  const card = document.createElement("article");
  card.className = "symbol-card";

  const h = document.createElement("h3");
  h.textContent = `${s.kind.toLowerCase()} ${s.qualified}`;
  card.appendChild(h);

  for (const span of s.spans) {
    const loc = document.createElement("div");
    loc.className = "loc";
    loc.textContent = `${span.file}:${span.start_line}`;
    card.appendChild(loc);
  }
  if (s.spans.length > 1) {
    const note = document.createElement("div");
    note.className = "muted";
    note.textContent = `spans across ${s.spans.length} files (partial/merged definition)`;
    card.appendChild(note);
  }

  if (s.signature) {
    card.appendChild(field("Signature", s.signature));
  }
  if (s.doc) {
    card.appendChild(field("Doc", s.doc));
  }
  const effects = Object.entries(EFFECT_LABELS)
    .filter(([key]) => s.effects[key])
    .map(([, label]) => label);
  if (effects.length > 0) {
    card.appendChild(field("Effects", effects.join(", ")));
  }

  card.appendChild(edgeList("Calls out to", m.callees));
  card.appendChild(edgeList("Called from", m.callers));

  return card;
}

function field(label, value) {
  const div = document.createElement("div");
  div.className = "field";
  const strong = document.createElement("strong");
  strong.textContent = `${label}: `;
  div.appendChild(strong);
  div.appendChild(document.createTextNode(value));
  return div;
}

function edgeList(title, edges) {
  const wrap = document.createElement("div");
  const h = document.createElement("h4");
  h.textContent = `${title} (${edges.length})`;
  wrap.appendChild(h);

  if (edges.length === 0) {
    const p = document.createElement("p");
    p.className = "muted";
    p.textContent = "none resolved";
    wrap.appendChild(p);
    return wrap;
  }

  const ul = document.createElement("ul");
  ul.className = "list";
  for (const [edge, other] of edges) {
    const li = document.createElement("li");
    // Confidence is never hidden (ARCHITECTURE.md §4.3) — Exact is the
    // only tier shown silently; Likely/Guess are always tagged, same rule
    // the CLI's render/mod.rs follows.
    const tag = edge.confidence === "Exact" ? "" : ` [${edge.confidence.toLowerCase()}]`;
    li.textContent = `${edge.kind.toLowerCase()} ${other.qualified}${tag}`;
    if (tag) {
      li.classList.add(edge.confidence === "Guess" ? "confidence-guess" : "confidence-likely");
    }
    ul.appendChild(li);
  }
  wrap.appendChild(ul);
  return wrap;
}
