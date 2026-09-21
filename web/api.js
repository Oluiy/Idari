// The only module that talks to the server. Every endpoint Idari's UI
// uses is listed here, so the client/server contract is readable in one
// place (the server side is src/web/mod.rs).

async function getJson(url) {
  const res = await fetch(url);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(body.error || `request failed (${res.status})`);
  }
  return res.json();
}

/** Hotspots, possibly-dead code, cycles — `idari map` as JSON. */
export const fetchMap = () => getJson("/api/map");

/** Every symbol and edge — feeds the module tree, graph, and search. */
export const fetchGraph = () => getJson("/api/graph");

/** One symbol's definition, callers, and callees — `idari explain`. */
export const fetchExplain = (name) => getJson(`/api/explain/${encodeURIComponent(name)}`);
