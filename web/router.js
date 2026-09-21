// Navigation history: every place visited is either a tab (`overview`,
// `tree`, …) or a symbol being explained. Behaves like a browser — going
// back then somewhere new drops the forward entries — because retracing a
// call chain several symbols deep is the normal way this tool is used.

export function createRouter(onChange) {
  let entries = [{ type: "tab", name: "overview" }];
  let cursor = 0;

  const current = () => entries[cursor];

  function push(entry) {
    const now = current();
    if (now.type === entry.type && now.name === entry.name) return; // no duplicate entries
    entries = entries.slice(0, cursor + 1);
    entries.push(entry);
    cursor = entries.length - 1;
    onChange();
  }

  function go(delta) {
    const next = cursor + delta;
    if (next < 0 || next >= entries.length) return;
    cursor = next;
    onChange();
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
