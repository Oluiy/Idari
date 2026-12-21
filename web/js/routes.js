// Frontend ↔ backend (`idari routes`): each HTTP route the backend serves,
// read left to right: the frontend code calling it → the request → the
// backend function handling it. Matched by URL, so every link is tagged
// "http". Data: /api/routes (src/query/http/mod.rs).

import { chip, confidenceChip, el, empty, pageHeader, pathLabel, plural, stat, symlink } from "./ui.js";

/** `Shop.Api.SalesController.List` -> `SalesController.List`; file-level code -> its file name. */
function endName(row) {
  if (!row.name) return row.file.split("/").pop();
  return row.name.split(/::|[./]/).slice(-2).join(".");
}

/** A caller or handler: its name (a link when it's a function), and where it is. */
function end(row, onSelect) {
  const box = el("div", "route-end");
  const name = row.name ? symlink(row.name.split(/::|[./]/).pop(), onSelect, endName(row)) : el("span", "mono", endName(row));
  box.append(name, pathLabel(row.file, row.line));
  return box;
}

/** The middle of a row: method chip and address. */
function request(method, path) {
  const box = el("div", "route-request");
  box.append(chip(method || "ANY", method === "GET" ? "green" : "amber"), el("span", "mono", path === "{}" ? "(URL built in code)" : path));
  return box;
}

/** Same route: one handler row. */
const sameRow = (a, b) => a.symbol === b.symbol && a.file === b.file && a.line === b.line;

/**
 * One route: its callers (tagged http) → request → handler. Test calls are
 * summarised as a count, not listed: a test exercising the endpoint proves
 * coverage, but it isn't the frontend, and one route can have a dozen.
 */
function routeRow(route, links, onSelect) {
  const row = el("div", "route-row");
  const callers = el("div", "route-callers");
  const app = links.filter((l) => !l.is_test);
  const tests = links.filter((l) => l.is_test);
  for (const l of app) {
    const c = end(l.call, onSelect);
    const tags = el("div", "route-tags");
    tags.append(chip("http", "blue"));
    const conf = confidenceChip(l.confidence);
    if (conf) tags.append(conf);
    c.append(tags);
    callers.append(c);
  }
  if (!app.length) {
    callers.append(el("span", "faint", tests.length ? "only called by tests" : "no caller in this repo"));
  }
  if (tests.length) {
    const t = chip(`${plural(tests.length, "test call")}`);
    t.title = tests.map((l) => `${endName(l.call)} (${l.call.file}:${l.call.line})`).join("\n");
    callers.append(t);
  }
  row.append(callers, el("span", "route-arrow", "→"), request(route.method, route.path), el("span", "route-arrow", "→"), end(route, onSelect));
  return row;
}

/** A card per backend file: column titles, then a row per route in it. */
function fileCard(file, routes, report, onSelect) {
  const card = el("div", "card");
  const head = el("div", "entry-group-head");
  const title = el("div");
  title.append(el("h3", "card-title", file.split("/").pop()), pathLabel(file));
  const linked = routes.filter((r) => report.links.some((l) => sameRow(l.route, r) && !l.is_test)).length;
  head.append(title, el("span", "count-pill", `${linked} of ${plural(routes.length, "route")} called`));
  const cols = el("div", "route-row route-head");
  ["Frontend caller", "", "Request", "", "Backend handler"].forEach((t) => cols.append(el("span", null, t)));
  card.append(head, cols);
  for (const r of routes) card.append(routeRow(r, report.links.filter((l) => sameRow(l.route, r)), onSelect));
  return card;
}

/** Requests that reach no route in this repo, listed first so they get checked. */
function unmatchedCard(calls, testCount, onSelect) {
  const card = el("div", "card route-unmatched");
  card.append(
    el("h3", "card-title", "Calls that reach no route here"),
    el("p", "muted", "Each is a request to another service (a payment API, another repo), a route registered at runtime, or a broken link. Check each one."),
  );
  for (const c of calls) {
    const row = el("div", "route-row");
    row.append(end(c, onSelect), el("span", "route-arrow", "→"), request(c.method, c.path), el("span", "route-arrow", "→"), el("span", "faint", "nothing in this repo"));
    card.append(row);
  }
  if (testCount) {
    card.append(el("p", "faint", `${plural(testCount, "more request")} from test files, not shown.`));
  }
  return card;
}

/** The page: counts, a filter, unmatched calls, then a card per backend file. */
export function renderRoutes(container, report, onSelect) {
  container.replaceChildren();
  pageHeader(container, {
    title: "Frontend ↔ backend",
    sub: "Every web address the backend answers, and which frontend code calls it. This is how the two halves of the app connect.",
    howto: 'Read each row left to right: the frontend code making the request → the request (method and address) → the backend function that answers it. Links are matched by the web address, not followed through code, so each is tagged "http". Click any name to open it.',
  });
  const routes = report?.routes || [];
  const unmatched = report?.unmatched || [];
  const unmatchedTests = report?.unmatched_tests || [];
  if (!routes.length && !unmatched.length && !unmatchedTests.length) {
    container.append(empty(
      "No HTTP routes or calls found in this code.",
      "Idari looks for routes in C# (ASP.NET [HttpGet], app.MapGet), Java (Spring @GetMapping), Python (FastAPI/Flask @router.get), JavaScript/TypeScript (Express app.get, NestJS @Get), Go (http.HandleFunc, gin/echo r.GET) and Rust (axum .route), and for requests like fetch, axios, HttpClient and requests.get. A project without a web server (a CLI or library) has none. If the index is old, run `idari index` to refresh it.",
      "○",
    ));
    return;
  }

  const connected = routes.filter((r) => report.links.some((l) => sameRow(l.route, r) && !l.is_test)).length;
  const stats = el("div", "stats page-stats");
  stats.append(
    stat(routes.length, "routes the backend serves"),
    stat(connected, "called from app code in this repo", "good"),
    stat(unmatched.length, "calls that reach no route", unmatched.length ? "warn" : ""),
  );
  const note = el("p", "muted");
  if (!connected && routes.length) {
    note.append(el("span", null, "Nothing in this repo calls these routes: the frontend (web or mobile app) probably lives in another repo. The list is still this backend's full API."));
  }

  const filter = el("input", "filter page-filter");
  filter.type = "search";
  filter.placeholder = "Filter by address, function or file…";
  const body = el("div");
  container.append(stats, note, filter, body);

  const text = (r) => `${r.method} ${r.path} ${r.name} ${r.file}`.toLowerCase();
  // Redraws the cards, keeping only routes and calls that match the filter.
  function draw() {
    const q = filter.value.trim().toLowerCase();
    body.replaceChildren();
    const byFile = new Map();
    for (const r of routes) {
      const callers = report.links.filter((l) => sameRow(l.route, r)).map((l) => text(l.call)).join(" ");
      if (q && !`${text(r)} ${callers}`.includes(q)) continue;
      if (!byFile.has(r.file)) byFile.set(r.file, []);
      byFile.get(r.file).push(r);
    }
    const shownUnmatched = unmatched.filter((c) => !q || text(c).includes(q));
    if (shownUnmatched.length || unmatchedTests.length) {
      body.append(unmatchedCard(shownUnmatched, q ? 0 : unmatchedTests.length, onSelect));
    }
    const list = el("div", "grid");
    for (const [file, rs] of byFile) list.append(fileCard(file, rs, report, onSelect));
    body.append(list);
    if (!byFile.size && !shownUnmatched.length) body.append(empty(`Nothing matches "${filter.value.trim()}".`, "", "○"));
  }
  filter.addEventListener("input", draw);
  draw();
}
