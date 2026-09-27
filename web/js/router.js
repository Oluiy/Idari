// Navigation history: every place visited is either a page (`overview`,
// `architecture`, …) or a symbol. Behaves like a browser: going back then
// somewhere new drops the forward entries, because retracing a call chain
// several symbols deep is the normal way this tool is used.
//
// The current place is mirrored in the URL (`#/architecture`,
// `#/symbol/GetUser`), so a reload keeps it and a link can be shared.

/** `#/symbol/GetUser` -> { type: "symbol", name: "GetUser" }; `#/cycles` -> a page. */
function fromHash(hash) {
  const [, type, ...rest] = hash.split("/");
  if (type === "symbol" && rest.length) return { type: "symbol", name: decodeURIComponent(rest.join("/")) };
  if (type) return { type: "tab", name: type };
  return { type: "tab", name: "overview" };
}

/** The reverse of `fromHash`. */
function toHash(entry) {
  return entry.type === "symbol" ? `#/symbol/${encodeURIComponent(entry.name)}` : `#/${entry.name}`;
}

/** The history; calls `onChange` after every move so the app redraws. */
export function createRouter(onChange) {
  let entries = [fromHash(location.hash)];
  let cursor = 0;

  const current = () => entries[cursor];
  const changed = () => {
    history.replaceState(null, "", toHash(current()));
    onChange();
  };

  // Goes somewhere new, dropping any "forward" places (like a browser).
  function push(entry) {
    const now = current();
    if (now.type === entry.type && now.name === entry.name) return; // no duplicate entries
    entries = entries.slice(0, cursor + 1);
    entries.push(entry);
    cursor = entries.length - 1;
    changed();
  }

  // Back (-1) or forward (1) through places already visited.
  function go(delta) {
    const next = cursor + delta;
    if (next < 0 || next >= entries.length) return;
    cursor = next;
    changed();
  }

  return {
    current,
    push,
    back: () => go(-1),
    forward: () => go(1),
    canGoBack: () => cursor > 0,
    canGoForward: () => cursor < entries.length - 1,
  };
}
