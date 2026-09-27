// The guided walkthrough. Each step opens the page it talks about, shines
// a spotlight on one thing, and explains it in plain words, for someone
// who has never used a code tool like this. Runs once on a first visit
// (remembered in localStorage) and any time from the "Guide" button.
//
// To change the tour, edit STEPS: `target` is what to point at (a CSS
// selector), `page` the page to open first ("symbol" opens a real function).

import { el } from "./ui.js";

const STEPS = [
  {
    title: "Welcome to Idari",
    text: "Idari is a map of this project's code. It reads the files on your computer (nothing is uploaded, and no AI is involved) and shows how the pieces fit together. This tour takes about two minutes. Use Next, or the → key.",
  },
  {
    target: "#search-form",
    title: "Find anything by name",
    text: "Every function and class in the code has a name. If you know part of one, type it here to jump straight to it. Tip: press / on your keyboard to start typing from anywhere.",
  },
  {
    target: '[data-view="overview"]', page: "overview",
    title: "Overview: start here",
    text: "The home page. A summary of the project, and four numbered steps telling you what to look at first. Come back here whenever you feel lost.",
  },
  {
    target: '[data-view="entry"]', page: "entry",
    title: "Entry points: where the app starts working",
    text: "For a web app, these are the addresses it answers (a green \"HttpGet\" tag means someone opening a page or calling an API). Each one shows, after the →, which code runs next. The best place to learn what the app actually does.",
  },
  {
    target: '[data-view="routes"]', page: "routes",
    title: "Frontend ↔ backend: how the two halves connect",
    text: "Each row reads left to right: the frontend code sending a request → the web address it asks for → the backend function that answers. A blue \"http\" tag means Idari matched them by the address, so it's worth a quick check. Requests that reach nothing here are listed first: another service, or a broken link.",
  },
  {
    target: '[data-view="architecture"]', page: "architecture",
    title: "Architecture: the big picture",
    text: "Each box is one part of the project (a folder of related code). A line means one part uses the other. Parts on the left use the ones on the right; the far right is the base everything else relies on. Hover over a box to see its connections.",
  },
  {
    target: '[data-view="patterns"]', page: "patterns",
    title: "Patterns: how this project is organised",
    text: "Projects repeat the same shapes, for example \"every controller builds on BaseController\". Each card names one, lists where it's used, and in the amber box says exactly how to add a new one the same way, so your code fits in.",
  },
  {
    target: '[data-view="browse"]', page: "browse",
    title: "Browse code: like a file explorer",
    text: "Every folder, and everything defined in it. Click the arrows to open a folder, and click any name to see how it's used.",
  },
  {
    target: '[data-view="hotspots"]', page: "hotspots",
    title: "Hotspots: handle with care",
    text: "The code that the most other code relies on. Changing it affects many places at once, so change it carefully and test more.",
  },
  {
    target: '[data-view="dead"]', page: "dead",
    title: "Possibly unused: worth a look",
    text: "Code that nothing seems to use. It may be safe to delete, but check first: some code is started by name at runtime, in ways Idari can't see.",
  },
  {
    target: '[data-view="cycles"]', page: "cycles",
    title: "Cycles: parts tangled together",
    text: "Parts of the code that use each other in a circle (A uses B, and B uses A). That makes both harder to change. The usual fix is to move the shared piece into its own part.",
  },
  {
    target: "#view-symbol .diagram", page: "symbol",
    title: "Every name opens a page like this",
    text: "This is one function from your code. Left: the code that calls it. Middle: the function itself. Right: the code it calls. Click any box to jump there; that's how you follow what the code does, step by step.",
  },
  {
    target: "#view-symbol .symbol-card", page: "symbol",
    title: "The details",
    text: "Where it lives (file and line number), what it takes in (its signature), and side effects: a \"database\" tag means it reads or saves data, \"network\" means it talks to another server.",
  },
  {
    target: ".history",
    title: "Back and forward",
    text: "Clicked your way too far? These arrows take you back and forward through the pages you've visited, just like in a web browser.",
  },
  {
    target: "#guide-start", page: "overview",
    title: "That's the tour",
    text: "Open it again any time from this button. A good first step now: open Entry points and click one to see what it does.",
  },
];

const SEEN_KEY = "idari-guide-seen";
const PAD = 6; // space between the spotlight and what it shows

/**
 * `go(page)` opens a page; `openExample()` opens a real function's page and
 * resolves once it's shown (or false if the index has none).
 */
export function setupGuide({ button, go, openExample }) {
  button.addEventListener("click", () => start(go, openExample));
  if (!localStorage.getItem(SEEN_KEY)) setTimeout(() => start(go, openExample), 600);
}

/** Runs the walkthrough from step 1: dims the page and points at each target. */
function start(go, openExample) {
  localStorage.setItem(SEEN_KEY, "1");
  let i = 0;
  let target = null;
  const blocker = el("div", "guide-blocker"); // keeps clicks off the page
  const spot = el("div", "guide-spot");
  const card = el("div", "guide-card");
  const arrow = el("div", "guide-arrow");
  card.setAttribute("role", "dialog");
  card.setAttribute("aria-live", "polite");
  document.body.append(blocker, spot, card, arrow);

  // Captured and stopped, so Esc/arrows don't also navigate the page.
  const onKey = (e) => {
    const action = { Escape: close, ArrowRight: () => move(1), ArrowLeft: () => move(-1) }[e.key];
    if (!action) return;
    e.stopPropagation();
    e.preventDefault();
    action();
  };
  const onResize = () => place();
  document.addEventListener("keydown", onKey, true);
  addEventListener("resize", onResize);

  // Ends the walkthrough and removes everything it added.
  function close() {
    [blocker, spot, card, arrow].forEach((n) => n.remove());
    document.removeEventListener("keydown", onKey, true);
    removeEventListener("resize", onResize);
  }

  // One step forward (1) or back (-1); past the last step closes it.
  function move(delta) {
    const next = i + delta;
    if (next < 0) return;
    if (next >= STEPS.length) return close();
    i = next;
    show();
  }

  // Opens the step's page, waits for its target to appear, then shows the card.
  async function show() {
    const step = STEPS[i];
    if (step.page === "symbol") {
      if (!(await openExample())) return move(1); // nothing to show: skip
    } else if (step.page) {
      go(step.page);
    }
    target = step.target ? await waitFor(step.target) : null;
    target?.scrollIntoView({ block: "center", behavior: "instant" });
    renderCard(step);
    place();
  }

  // The step's text, progress dots, and Back / Next / Skip.
  function renderCard(step) {
    card.replaceChildren();
    const dots = el("div", "guide-dots");
    STEPS.forEach((_, n) => dots.append(el("span", n === i ? "on" : "")));
    const back = el("button", "btn btn-ghost", "Back");
    back.disabled = i === 0;
    back.addEventListener("click", () => move(-1));
    const next = el("button", "btn btn-primary", i === STEPS.length - 1 ? "Finish" : "Next");
    next.addEventListener("click", () => move(1));
    const skip = el("button", "guide-skip", "Skip tour");
    skip.addEventListener("click", close);
    const nav = el("div", "guide-buttons");
    nav.append(back, next);
    const actions = el("div", "guide-actions");
    actions.append(dots, nav);
    const head = el("div", "guide-head");
    head.append(el("span", "guide-step", `Step ${i + 1} of ${STEPS.length}`), skip);
    card.append(head, el("h3", null, step.title), el("p", null, step.text), actions);
    next.focus();
  }

  // The spotlight sits exactly over the target (its huge shadow dims the
  // rest); the card goes beside it where there's room, with an arrow
  // pointing at it. No target: card centred, whole page dimmed.
  function place() {
    const w = card.offsetWidth;
    const h = card.offsetHeight;
    if (!target) {
      Object.assign(spot.style, { left: "50%", top: "50%", width: "0px", height: "0px" });
      Object.assign(card.style, { left: `${(innerWidth - w) / 2}px`, top: `${(innerHeight - h) / 2}px` });
      arrow.hidden = true;
      return;
    }
    const r = target.getBoundingClientRect();
    Object.assign(spot.style, {
      left: `${r.left - PAD}px`, top: `${r.top - PAD}px`,
      width: `${r.width + PAD * 2}px`, height: `${r.height + PAD * 2}px`,
    });
    const gap = 18;
    const clampY = (y) => Math.max(12, Math.min(y, innerHeight - h - 12));
    const clampX = (x) => Math.max(12, Math.min(x, innerWidth - w - 12));
    let side;
    let left;
    let top;
    if (r.right + gap + w < innerWidth) {
      side = "right"; left = r.right + gap; top = clampY(r.top + r.height / 2 - h / 2);
    } else if (r.bottom + gap + h < innerHeight) {
      side = "below"; left = clampX(r.left + r.width / 2 - w / 2); top = r.bottom + gap;
    } else if (r.top - gap - h > 0) {
      side = "above"; left = clampX(r.left + r.width / 2 - w / 2); top = r.top - gap - h;
    } else {
      side = "left"; left = Math.max(12, r.left - gap - w); top = clampY(r.top + r.height / 2 - h / 2);
    }
    Object.assign(card.style, { left: `${left}px`, top: `${top}px` });

    // The arrow: on the card's edge facing the target, aimed at its middle.
    arrow.hidden = false;
    arrow.className = `guide-arrow ${side}`;
    const midX = Math.max(left + 20, Math.min(r.left + r.width / 2, left + w - 20));
    const midY = Math.max(top + 20, Math.min(r.top + r.height / 2, top + h - 20));
    const pos = {
      right: [left - 7, midY - 7], left: [left + w - 7, midY - 7],
      below: [midX - 7, top - 7], above: [midX - 7, top + h - 7],
    }[side];
    Object.assign(arrow.style, { left: `${pos[0]}px`, top: `${pos[1]}px` });
  }

  show();
}

/** The element for `selector` once the page has drawn it (up to ~3 s). */
async function waitFor(selector) {
  for (let n = 0; n < 60; n++) {
    const node = document.querySelector(selector);
    if (node && node.offsetParent !== null) return node;
    await new Promise((r) => setTimeout(r, 50));
  }
  return null;
}
