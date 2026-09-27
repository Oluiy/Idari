// Global keyboard shortcuts (listed in the sidebar so they're
// discoverable): `/` search, `[`/`]`/`Esc` history. Ignored while typing
// in a text field, except `/` which only fires outside one.

/** Listens for the shortcut keys and calls the matching action. */
export function setupShortcuts({ focusSearch, back, forward }) {
  document.addEventListener("keydown", (e) => {
    const typing = ["INPUT", "TEXTAREA"].includes(document.activeElement?.tagName);
    if (typing) return;
    switch (e.key) {
      case "/":
        e.preventDefault();
        focusSearch();
        break;
      case "Escape":
      case "[":
        back();
        break;
      case "]":
        forward();
        break;
    }
  });
}
