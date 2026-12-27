// Coming back to a clip: it's scrolled into view if it isn't already, and flickers
// for a moment so you see where you were. The same everywhere a clip is listed:
// anything drawn with data-path="<the clip's path>" can be found and flickered.

const FOR_MS = 1300;

/** The clip's element under `root` (the first one actually on screen, if several). */
function find(root: ParentNode, path: string): HTMLElement | null {
  const all = Array.from(root.querySelectorAll<HTMLElement>(`[data-path="${CSS.escape(path)}"]`));
  return all.find((el) => el.getClientRects().length > 0) ?? null;
}

/** Scroll to the clip (only if it's off screen) and flicker it. Returns whether it was found. */
export function flashClip(root: ParentNode, path: string): boolean {
  const el = find(root, path);
  if (!el) return false;
  const r = el.getBoundingClientRect();
  const view = (el.closest(".page, .lib-scroll") ?? document.documentElement).getBoundingClientRect();
  if (r.top < view.top + 60 || r.bottom > view.bottom) el.scrollIntoView({ block: "center" });
  // On the picture itself where there is one, not around its name and buttons too.
  const mark = el.querySelector<HTMLElement>(".hover-preview") ?? el;
  // Restart the flicker if it's still going from a moment ago.
  mark.removeAttribute("data-returned");
  void mark.offsetWidth;
  mark.setAttribute("data-returned", "");
  window.setTimeout(() => mark.removeAttribute("data-returned"), FOR_MS);
  return true;
}
