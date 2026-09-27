// Connectors for the box-and-column diagrams (architecture, call flow):
// curved SVG lines from the right edge of one box to the left edge of
// another, drawn behind the boxes after they're laid out by CSS. Lines
// going backwards (right to left) curve under, so they stay readable.

const SVG = "http://www.w3.org/2000/svg";

/**
 * Draws every link into `svg` (sized to `diagram`). Each link:
 * `{ from, to, cls }`, `from`/`to` being node elements inside `diagram`.
 * Returns the created paths, in the same order.
 */
export function drawLinks(diagram, svg, links) {
  svg.replaceChildren();
  const box = diagram.getBoundingClientRect();
  const width = diagram.scrollWidth;
  const height = diagram.scrollHeight;
  svg.setAttribute("width", width);
  svg.setAttribute("height", height);
  svg.setAttribute("viewBox", `0 0 ${width} ${height}`);

  const at = (node) => {
    const r = node.getBoundingClientRect();
    return {
      left: r.left - box.left + diagram.scrollLeft,
      right: r.right - box.left + diagram.scrollLeft,
      midY: r.top - box.top + diagram.scrollTop + r.height / 2,
    };
  };

  return links.map(({ from, to, cls }) => {
    const a = at(from);
    const b = at(to);
    const forward = b.left >= a.right;
    const x1 = forward ? a.right : a.left;
    const x2 = forward ? b.left : b.right;
    const bend = Math.max(40, Math.abs(x2 - x1) / 2);
    const d = forward
      ? `M ${x1} ${a.midY} C ${x1 + bend} ${a.midY}, ${x2 - bend} ${b.midY}, ${x2} ${b.midY}`
      : `M ${x1} ${a.midY} C ${x1 - bend} ${a.midY + 60}, ${x2 + bend} ${b.midY + 60}, ${x2} ${b.midY}`;
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", d);
    path.setAttribute("class", `link ${cls || ""} ${forward ? "" : "back"}`.trim());
    svg.append(path);
    return path;
  });
}

/** Redraws when the diagram changes size (window resize, font load). */
export function keepDrawn(diagram, draw) {
  const observer = new ResizeObserver(() => draw());
  observer.observe(diagram);
  requestAnimationFrame(draw);
  return observer;
}
