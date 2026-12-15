// Pointing at a clip's picture: an accent line starts on its edge where the mouse came
// in and runs both ways around it until the two ends meet on the far side; leaving runs
// it back. Only the edge is drawn (App.css, ".thumb::before"), so the picture and the
// text on it read as before.

const PICTURES = ".card .thumb, .auto-card .auto-thumb";
// Pointing at a clip (picture or name) fades every other clip on the page a little
// (App.css, "[data-pointing]"); the gaps between clips and the headings don't.
const CARDS = ".lib .card, .auto-card";

/** The CSS conic angle (0 at the top, clockwise) from the picture's middle to the point. */
function angleTo(el: HTMLElement, x: number, y: number) {
  const r = el.getBoundingClientRect();
  const dx = x - (r.left + r.width / 2);
  const dy = y - (r.top + r.height / 2);
  // Stretched to a square first, so a corner of a wide picture is at 45°.
  return (Math.atan2(dx / (r.width || 1), -dy / (r.height || 1)) * 180) / Math.PI;
}

let installed = false;

/** Once, for the whole app. */
export function installBorderSweep() {
  if (installed) return;
  installed = true;
  document.addEventListener(
    "pointerover",
    (e) => {
      const card = (e.target as Element | null)?.closest?.<HTMLElement>(CARDS);
      card?.closest(".page")?.setAttribute("data-pointing", "");
    },
    true,
  );
  document.addEventListener(
    "pointerout",
    (e) => {
      const card = (e.target as Element | null)?.closest?.<HTMLElement>(CARDS);
      if (!card || (e.relatedTarget instanceof Node && card.contains(e.relatedTarget))) return;
      card.closest(".page")?.removeAttribute("data-pointing");
    },
    true,
  );
  document.addEventListener(
    "pointerover",
    (e) => {
      const el = (e.target as Element | null)?.closest?.<HTMLElement>(PICTURES);
      if (!el || (e.relatedTarget instanceof Node && el.contains(e.relatedTarget))) return;
      el.style.setProperty("--sweep-from", `${angleTo(el, e.clientX, e.clientY)}deg`);
      el.setAttribute("data-swept", "");
    },
    true,
  );
  document.addEventListener(
    "pointerout",
    (e) => {
      const el = (e.target as Element | null)?.closest?.<HTMLElement>(PICTURES);
      if (!el || (e.relatedTarget instanceof Node && el.contains(e.relatedTarget))) return;
      el.removeAttribute("data-swept");
    },
    true,
  );
}
