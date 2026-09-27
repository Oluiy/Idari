// Search with live suggestions, filtered client-side against the symbol
// list already loaded for the graph view: no request per keystroke, and
// it works offline. Not needing a symbol's exact name is the point — not
// knowing the name is usually *why* someone is searching.

import { el, kindDot } from "./ui.js";

const MIN_QUERY = 2;
const MAX_SUGGESTIONS = 8;
const SCAN_CAP = 400; // enough candidates to rank well without scanning a huge repo twice

/** Ranks symbols by how well their name matches: exact, prefix, substring, then path. */
function rank(symbols, query) {
  if (query.length < MIN_QUERY) return [];
  const q = query.toLowerCase();
  const scored = [];
  for (const s of symbols) {
    if (s.kind === "Module") continue;
    const name = s.name.toLowerCase();
    let score = -1;
    if (name === q) score = 0;
    else if (name.startsWith(q)) score = 1;
    else if (name.includes(q)) score = 2;
    else if (s.qualified.toLowerCase().includes(q)) score = 3;
    if (score >= 0) scored.push([score, s]);
    if (scored.length > SCAN_CAP) break;
  }
  scored.sort((a, b) => a[0] - b[0] || a[1].name.length - b[1].name.length);
  return scored.slice(0, MAX_SUGGESTIONS).map(([, s]) => s);
}

/**
 * Wires the search box. `getSymbols` returns the current symbol list (or
 * null before it loads); `onPick(name)` opens a symbol.
 */
export function setupSearch({ form, input, list, getSymbols, onPick }) {
  let active = -1;

  // Closes the suggestion list.
  function hide() {
    list.hidden = true;
    active = -1;
  }

  // Opens the chosen symbol and clears the box.
  function pick(name) {
    hide();
    input.value = "";
    onPick(name);
  }

  // Fills the list: a kind dot, the name, and where it lives, per match.
  function show(symbols) {
    list.replaceChildren();
    active = -1;
    if (symbols.length === 0) return hide();
    for (const s of symbols) {
      const li = el("li");
      li.dataset.name = s.name;
      li.append(kindDot(s.kind), el("span", "s-name", s.name), el("span", "s-qual", s.qualified));
      li.addEventListener("mousedown", (e) => {
        e.preventDefault(); // beat the input's blur, which would hide the list first
        pick(s.name);
      });
      list.appendChild(li);
    }
    list.hidden = false;
  }

  // Re-ranks against what's typed now.
  function refresh() {
    show(rank(getSymbols() || [], input.value.trim()));
  }

  // Moves the keyboard highlight down (1) or up (-1), wrapping around.
  function move(delta) {
    const items = [...list.children];
    if (items.length === 0) return;
    active = (active + delta + items.length) % items.length;
    items.forEach((item, i) => item.classList.toggle("active", i === active));
    items[active].scrollIntoView({ block: "nearest" });
  }

  input.addEventListener("input", refresh);
  input.addEventListener("focus", () => input.value.trim() && refresh());
  input.addEventListener("blur", () => setTimeout(hide, 120));
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      move(1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      move(-1);
    } else if (e.key === "Escape") {
      hide();
      input.blur();
    }
  });

  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const chosen = active >= 0 ? list.children[active]?.dataset.name : input.value;
    if (chosen && chosen.trim()) pick(chosen.trim());
  });
}
