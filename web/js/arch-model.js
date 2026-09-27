// The Architecture diagram's data: modules grouped to a readable level,
// the dependencies between them, and a left-to-right layering.
//
// - Grouping: module paths are cut to `depth` segments (`a.b.c` at depth 2
//   is `a.b`). The default depth (`defaultDepth`) is the first where the
//   boxes actually connect, so neither a Rust `crate::…` (one box) nor a
//   monorepo's unrelated top folders (boxes, no arrows) is the first view.
// - Dependencies: calls/uses between symbols in different groups, counted.
//   Name-only (`Guess`) edges are left out: a box diagram of guesses would
//   mislead.
// - Layers: a group sits one column right of everything that depends on
//   it, so the left edge is what nothing else uses (entry code) and the
//   right edge is the foundation. Cycles are cut where first found; the
//   cut edges are drawn as backward (amber) links.

const SEPARATOR = /::|[./]/;
const MIN_GROUPS = 4;
const MAX_DEPTH = 6;

/** A module path's parts: `crate::a::b` or `app.services.x` -> its names. */
const segments = (path) => (path ? path.split(SEPARATOR).filter(Boolean) : ["(root)"]);

/** Most boxes the default view shows; "More detail" goes further. */
const MAX_DEFAULT_GROUPS = 24;

/**
 * The first depth where the diagram says something: at least MIN_GROUPS
 * boxes, and at least one box in two connected to another. Top-level
 * folders of a monorepo (`backend/`, `frontend/`) often share no code, so
 * depth 1 would be boxes without arrows. Falls back to the depth with the
 * most connections under MAX_DEFAULT_GROUPS boxes.
 */
export function defaultDepth(graph) {
  let best = { depth: 1, links: -1 };
  for (let depth = 1; depth <= MAX_DEPTH; depth++) {
    const model = buildModel(graph, depth);
    const groups = [...model.groups.values()].filter((g) => g.symbols.length);
    if (groups.length > MAX_DEFAULT_GROUPS) break;
    const connected = groups.filter((g) => g.out.size || g.in.size).length;
    if (groups.length >= MIN_GROUPS && connected * 2 >= groups.length) return depth;
    const links = groups.reduce((n, g) => n + g.out.size, 0);
    if (links > best.links) best = { depth, links };
  }
  return best.depth;
}

/**
 * The diagram at one level of detail: `groups` (the boxes, each with the
 * boxes it uses and is used by) and `columns` (the boxes, layer by layer).
 */
export function buildModel({ symbols, edges }, depth) {
  const groupOf = new Map();
  const groups = new Map();
  for (const s of symbols) {
    const key = segments(s.module_path).slice(0, depth).join(".");
    groupOf.set(s.id, key);
    if (!groups.has(key)) groups.set(key, { key, symbols: [], out: new Map(), in: new Map() });
    if (s.kind !== "Module") groups.get(key).symbols.push(s);
  }

  for (const e of edges) {
    if (e.confidence === "Guess") continue;
    const a = groupOf.get(e.src);
    const b = groupOf.get(e.dst);
    if (!a || !b || a === b) continue;
    const ga = groups.get(a);
    const gb = groups.get(b);
    ga.out.set(b, (ga.out.get(b) || 0) + 1);
    gb.in.set(a, (gb.in.get(a) || 0) + 1);
  }

  const list = [...groups.values()].filter((g) => g.symbols.length);
  const back = cutCycles(list, groups);
  const layer = layers(list, groups, back);
  const columns = [];
  for (const g of list) {
    const c = layer.get(g.key);
    (columns[c] ||= []).push(g);
  }
  for (const col of columns) col?.sort((x, y) => y.symbols.length - x.symbols.length);
  return { groups, columns: columns.filter(Boolean), back };
}

/** Edges closing a cycle, as "from→to" keys, found by depth-first search. */
function cutCycles(list, groups) {
  const state = new Map(); // key -> 1 visiting, 2 done
  const back = new Set();
  const visit = (key) => {
    state.set(key, 1);
    for (const next of groups.get(key).out.keys()) {
      if (state.get(next) === 1) back.add(`${key}→${next}`);
      else if (!state.get(next)) visit(next);
    }
    state.set(key, 2);
  };
  for (const g of list) if (!state.get(g.key)) visit(g.key);
  return back;
}

/** Column per group: 1 + the deepest group depending on it. */
function layers(list, groups, back) {
  const memo = new Map();
  const depthOf = (key, seen = new Set()) => {
    if (memo.has(key)) return memo.get(key);
    if (seen.has(key)) return 0;
    seen.add(key);
    let d = 0;
    for (const from of groups.get(key).in.keys()) {
      if (back.has(`${from}→${key}`)) continue;
      d = Math.max(d, depthOf(from, seen) + 1);
    }
    memo.set(key, d);
    return d;
  };
  const out = new Map();
  for (const g of list) out.set(g.key, depthOf(g.key));
  return out;
}
