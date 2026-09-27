// A symbol's page (`idari explain`): a call-flow diagram, callers → the
// symbol → what it calls, plus its details. Every box is a link, because
// understanding code is a walk: "what calls this, and what does that call?"
// Data: /api/explain/{name} (src/query/mod.rs).

import { drawLinks, keepDrawn } from "./links.js";
import { chip, confidenceChip, el, kindDot, kindLabel, location, pageHeader, plural } from "./ui.js";

const SHOWN = 10; // boxes per side before "show all"
// Exact > Likely > Guess, so the weakest link to a box is the one shown.
const rank = (c) => (c === "Exact" ? 2 : c === "Likely" ? 1 : 0);

let observer; // redraws the lines when the layout changes size

/** Several call sites to one target are one box with a count; the weakest confidence wins. */
function dedupe(edges) {
  const byTarget = new Map();
  for (const [edge, other] of edges) {
    const key = `${other.id} ${edge.kind}`;
    const seen = byTarget.get(key);
    if (seen) {
      seen.count += 1;
      if (rank(edge.confidence) < rank(seen.edge.confidence)) seen.edge = edge;
    } else {
      byTarget.set(key, { edge, other, count: 1 });
    }
  }
  return [...byTarget.values()];
}

/** `PostgresVerifier.new` for a method: five boxes all saying `new` tell nothing. */
function shortName(s) {
  if (s.kind !== "Method") return s.name;
  const parts = s.qualified.split(/::|\./);
  return parts.slice(-2).join(".");
}

/**
 * An `[http]` link (src/query/http) as a box: the frontend caller, or the
 * route handler a request reaches. Matched by URL, so always tagged.
 */
function httpRows(links, incoming) {
  return links.map((l) => {
    const end = incoming ? l.call : l.route;
    const qualified = end.name || end.file;
    const other = { id: end.symbol, name: qualified.split(/[./:]/).pop(), qualified, kind: "Function" };
    const edge = { kind: `${l.call.method || "ANY"} ${l.call.path}`, confidence: l.confidence, http: true };
    return { edge, other, count: 1 };
  });
}

/** One box in the diagram: kind dot, name, tags, and how it's linked. Click to open. */
function flowNode({ edge, other, count }, onSelect) {
  const node = el("div", "node");
  const row = el("div", "node-row");
  row.append(kindDot(other.kind), el("div", "node-name", shortName(other)));
  if (edge.http) {
    const tag = chip("http", "blue");
    tag.title = "A web request, matched to this route by its URL, not followed through code.";
    row.append(tag);
  }
  const conf = confidenceChip(edge.confidence);
  if (conf) row.append(conf);
  const kind = edge.http ? edge.kind : edge.kind.toLowerCase();
  const meta = el("div", "node-meta", `${kind}${count > 1 ? ` ×${count}` : ""} · ${other.qualified}`);
  node.append(row, meta);
  node.title = `Open ${other.qualified}`;
  node.addEventListener("click", () => onSelect(other.name));
  return node;
}

/**
 * A column of boxes ("Called by" / "Calls"), SHOWN at first with a
 * "Show all" button; `nodesOut` collects the boxes so lines can be drawn.
 */
function column(title, rows, onSelect, nodesOut, emptyText) {
  const col = el("div", "column");
  col.append(el("div", "column-title", `${title} (${rows.length})`));
  if (!rows.length) col.append(el("div", "faint", emptyText));
  const draw = (limit) => {
    [...col.querySelectorAll(".node, .more-btn")].forEach((n) => n.remove());
    nodesOut.length = 0;
    for (const row of rows.slice(0, limit)) {
      const node = flowNode(row, onSelect);
      nodesOut.push({ node, row });
      col.append(node);
    }
    if (rows.length > limit) {
      const more = el("button", "more-btn", `Show all ${rows.length}`);
      more.addEventListener("click", () => {
        draw(rows.length);
        col.dispatchEvent(new Event("relayout", { bubbles: true }));
      });
      col.append(more);
    }
  };
  draw(SHOWN);
  return col;
}

/** The side card: full name, where it's defined, signature, doc, side effects. */
function details(m) {
  const s = m.symbol;
  const card = el("aside", "card side-panel symbol-card");
  const h = el("h1");
  h.append(kindDot(s.kind), el("span", null, s.name));
  card.append(h, el("div", "muted", kindLabel(s.kind)));
  const kv = el("dl", "kv");
  const row = (k, v, cls) => {
    if (!v) return;
    kv.append(el("dt", null, k), el("dd", cls, v));
  };
  row("Full name", s.qualified, "mono");
  row("Defined in", s.spans.map(location).join("\n"), "mono");
  row("Signature", s.signature, "mono");
  row("Doc", s.doc);
  card.append(kv);
  if (m.effects.length) {
    const fx = el("div", "chip-row");
    for (const e of m.effects) {
      const c = chip(e.via ? `${e.effect} (via ${e.via.split(/[./:]/).pop()})` : e.effect, "amber");
      c.title = e.via ? `Through ${e.via}` : "Done directly here";
      fx.append(c);
    }
    card.append(el("div", "faint", "Side effects"), fx);
  }
  if (m.untyped_callers_reason) card.append(el("div", "note", `Some callers are likely, not certain: ${m.untyped_callers_reason}.`));
  return card;
}

/** One symbol's page: callers → it → callees, lines between, and the side card. */
function renderMatch(target, m, onSelect) {
  observer?.disconnect();
  target.replaceChildren();
  const wrap = el("div", "diagram-wrap");
  const diagram = el("div", "diagram");
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.classList.add("links");
  const columns = el("div", "columns");

  const callerNodes = [];
  const calleeNodes = [];
  const center = el("div", "node center");
  center.append(el("div", "node-name", shortName(m.symbol)), el("div", "node-meta", `${kindLabel(m.symbol.kind)} · ${location(m.symbol.spans[0])}`));
  const mid = el("div", "column middle");
  mid.append(center);

  // Set by the server (`Attr::is_route`) when the web framework calls it,
  // so "no callers" would mislead.
  const route = m.route;
  columns.append(
    column("Called by", [...dedupe(m.callers), ...httpRows(m.http_callers, true)], onSelect, callerNodes,
      route ? `An HTTP endpoint (${route}): the web framework calls it when a request arrives.` : "No callers found in this repo"),
    mid,
    column("Calls", [...dedupe(m.callees), ...httpRows(m.http_calls, false)], onSelect, calleeNodes, "Calls nothing else in this repo"),
  );
  diagram.append(svg, columns);
  wrap.append(diagram, details(m));
  target.append(wrap);

  const cls = (row) => [row.edge.confidence === "Exact" ? "" : row.edge.confidence.toLowerCase(), row.edge.http ? "http" : ""].join(" ").trim();
  const draw = () => drawLinks(diagram, svg, [
    ...callerNodes.map(({ node, row }) => ({ from: node, to: center, cls: cls(row) })),
    ...calleeNodes.map(({ node, row }) => ({ from: center, to: node, cls: cls(row) })),
  ]);
  observer = keepDrawn(diagram, draw);
  diagram.addEventListener("relayout", () => requestAnimationFrame(draw));
}

/** The page for a searched name; tabs when several symbols share it. */
export function renderSymbol(container, data, onSelect) {
  container.replaceChildren();
  if (!data.matches.length) {
    pageHeader(container, { title: data.query, sub: `Nothing named "${data.query}" was found in the index.` });
    return;
  }
  pageHeader(container, {
    title: data.query,
    sub: data.matches.length > 1
      ? `${data.matches.length} things are named "${data.query}". Pick one below: Idari doesn't guess which you meant.`
      : "What calls it, what it calls, and where it lives.",
    howto: "Left: code that calls this. Right: what this calls. Solid lines are certain; dashed lines are likely (amber tag) or guesses (red tag). A blue http tag is a web request from the frontend, matched by its URL. Click any box to walk to it; use ← → in the top bar to retrace.",
  });

  const body = el("div");
  if (data.matches.length > 1) {
    const tabs = el("div", "match-tabs");
    data.matches.forEach((m, i) => {
      // "PaymentAccountService in BusinessTransactionService": the owner and
      // top-level module tell same-named symbols apart; full name on hover.
      const parts = m.symbol.qualified.split(/::|\./);
      const owner = parts.length > 2 ? `${parts[parts.length - 2]} in ${parts[0]}` : m.symbol.qualified;
      const tab = chip(`${owner} · ${plural(m.callers.length, "caller")}`);
      tab.title = m.symbol.qualified;
      tab.classList.add("match-tab");
      tab.addEventListener("click", () => {
        [...tabs.children].forEach((t) => t.classList.toggle("active", t === tab));
        renderMatch(body, m, onSelect);
      });
      if (i === 0) tab.classList.add("active");
      tabs.append(tab);
    });
    container.append(tabs);
  }
  container.append(body);
  renderMatch(body, data.matches[0], onSelect);
}
