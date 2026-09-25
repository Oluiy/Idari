// Dependency graph view: a plain SVG node-link diagram with a fixed
// circular layout, not a force-directed simulation — deliberately simple
// (no external graphing library, no network fetch of one, so `idari serve`
// works fully offline) and, being a fixed layout, cheap and deterministic
// to render even for a few hundred nodes.
//
// This is one of several views, not the primary way to navigate the
// codebase — for that, use the module map (tree.js), which doesn't have
// this view's fundamental readability ceiling (a hairball of crossing
// lines once there are more than a few dozen edges). This stays useful for
// "does anything look unusually tangled," not for finding a specific
// symbol.
const KIND_COLORS = {
  Module: "#56d4dd",
  Function: "#58a6ff",
  Method: "#58a6ff",
  Class: "#d29922",
  Interface: "#bc8cff",
  Enum: "#3fb950",
  Const: "#8b949e",
  TypeAlias: "#f85149",
};

// A repo-scale graph can easily have thousands of symbols; a circular
// layout gets unreadable well before that and the browser would start
// struggling to lay out that many DOM nodes smoothly. Capped, with a
// visible note — never silently drawing an incomplete graph as if it were
// the whole thing.
const MAX_NODES = 200;

const SVG_NS = "http://www.w3.org/2000/svg";

function renderLegend(container) {
  container.replaceChildren();
  for (const [kind, color] of Object.entries(KIND_COLORS)) {
    if (kind === "Module") continue; // not drawn as a node, see the filter below
    const span = document.createElement("span");
    const dot = document.createElement("span");
    dot.className = "dot";
    dot.style.background = color;
    span.append(dot, document.createTextNode(kind.toLowerCase()));
    container.appendChild(span);
  }
  const exact = document.createElement("span");
  exact.textContent = "— solid line: confidently resolved · dashed: likely/guess";
  container.appendChild(exact);
}

export function renderGraph(svg, legendEl, data, onSelectSymbol) {
  svg.replaceChildren();
  renderLegend(legendEl);
  const notes = svg.parentElement.querySelectorAll(".graph-note");
  notes.forEach((n) => n.remove());

  // Module symbols are one per file and would dominate the diagram by
  // count without being interesting to click through — every real edge
  // still connects two non-Module symbols, so dropping them loses no
  // information a user would ask `explain` about.
  const allSymbols = data.symbols.filter((s) => s.kind !== "Module");
  const truncated = allSymbols.length > MAX_NODES;
  const symbols = truncated ? allSymbols.slice(0, MAX_NODES) : allSymbols;

  if (symbols.length === 0) {
    const p = document.createElement("p");
    p.className = "muted graph-note";
    p.textContent = "Nothing to show yet — index a repo with `idari index` first.";
    svg.parentElement.appendChild(p);
    return;
  }

  const indexById = new Map(symbols.map((s, i) => [s.id, i]));
  const edges = data.edges.filter((e) => indexById.has(e.src) && indexById.has(e.dst) && e.src !== e.dst);

  const width = 960;
  const height = 720;
  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.min(width, height) / 2 - 60;
  svg.setAttribute("viewBox", `0 0 ${width} ${height}`);
  svg.setAttribute("preserveAspectRatio", "xMidYMid meet");

  const positions = symbols.map((_, i) => {
    const angle = (2 * Math.PI * i) / symbols.length - Math.PI / 2;
    return [cx + radius * Math.cos(angle), cy + radius * Math.sin(angle)];
  });

  const edgeGroup = document.createElementNS(SVG_NS, "g");
  edgeGroup.setAttribute("stroke", "#30363d");
  for (const e of edges) {
    const [x1, y1] = positions[indexById.get(e.src)];
    const [x2, y2] = positions[indexById.get(e.dst)];
    const line = document.createElementNS(SVG_NS, "line");
    line.setAttribute("x1", x1);
    line.setAttribute("y1", y1);
    line.setAttribute("x2", x2);
    line.setAttribute("y2", y2);
    // Confidence is never hidden — a Guess/Likely edge is visibly
    // different (dashed, thinner), not drawn identically to an Exact one.
    const exact = e.confidence === "Exact";
    line.setAttribute("stroke-width", exact ? "1.1" : "0.6");
    if (!exact) line.setAttribute("stroke-dasharray", "3,3");
    edgeGroup.appendChild(line);
  }
  svg.appendChild(edgeGroup);

  const nodeGroup = document.createElementNS(SVG_NS, "g");
  symbols.forEach((s, i) => {
    const [x, y] = positions[i];
    const g = document.createElementNS(SVG_NS, "g");
    g.setAttribute("class", "node");
    g.setAttribute("transform", `translate(${x},${y})`);

    const circle = document.createElementNS(SVG_NS, "circle");
    circle.setAttribute("r", "6");
    circle.setAttribute("fill", KIND_COLORS[s.kind] || "#8b949e");
    g.appendChild(circle);

    // Native SVG tooltip on hover — deliberately not an always-visible
    // text label, which would be illegible at this density.
    const title = document.createElementNS(SVG_NS, "title");
    title.textContent = `${s.kind.toLowerCase()} ${s.qualified}`;
    g.appendChild(title);

    g.addEventListener("click", () => onSelectSymbol(s.name));
    nodeGroup.appendChild(g);
  });
  svg.appendChild(nodeGroup);

  if (truncated) {
    const note = document.createElement("p");
    note.className = "muted graph-note";
    note.textContent = `Showing ${MAX_NODES} of ${allSymbols.length} symbols (highest fan-in first isn't guaranteed here — use the Hotspots tab for that).`;
    svg.parentElement.appendChild(note);
  }
}
