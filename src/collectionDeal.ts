import { moving } from "./activity";

/**
 * Opening a collection deals its clips out of the cover's stack into their places;
 * going back stacks them up again. Collections.tsx takes a `before` picture, switches
 * the page, then plays it. With animations off, `before` is null and nothing plays.
 */

type Pic = { rect: DOMRect; opacity: number };
type Before = { covers: Map<string, Pic>; clips: Map<string, { rect: DOMRect; src: string | null }> };

const EASE = "cubic-bezier(0.2, 0.8, 0.2, 1)";
/** The pictures of a cover, front one first. */
const picsOf = (tile: Element) => [...tile.querySelectorAll<HTMLElement>(".coll-pic[data-path]")].reverse();
const tileOf = (page: Element, id: string) => page.querySelector(`.coll-tile[data-coll="${CSS.escape(id)}"]`);
const fade = (el: Element | null, duration: number, delay = 0) =>
  el?.animate([{ opacity: 0 }, { opacity: 1 }], { duration, delay, easing: EASE, fill: "backwards" });
const onto = (from: DOMRect, to: DOMRect) => `translate(${from.left - to.left}px, ${from.top - to.top}px) scale(${from.width / to.width}, ${from.height / to.height})`;
const onScreen = (r: DOMRect) => r.bottom > 0 && r.top < window.innerHeight && r.width > 0;

/** Where the pictures are now: `id`'s cover when it's about to open, the clips when going back. */
export function before(page: Element, id: string): Before | null {
  if (!moving()) return null;
  const covers: Before["covers"] = new Map();
  const tile = tileOf(page, id);
  if (tile) picsOf(tile).forEach((p) => covers.set(p.dataset.path!, { rect: p.getBoundingClientRect(), opacity: Number(getComputedStyle(p).opacity) }));
  const clips: Before["clips"] = new Map();
  page.querySelectorAll<HTMLElement>(".coll-clip").forEach((c) => {
    const thumb = c.querySelector(".coll-thumb")!;
    const rect = thumb.getBoundingClientRect();
    if (onScreen(rect)) clips.set(c.dataset.path!, { rect, src: thumb.querySelector("img")?.src ?? null });
  });
  return { covers, clips };
}

/** The covers slide off the pile into their places, and the rest follow from the same pile. */
export function dealOut(page: Element, was: Before) {
  fade(page.querySelector(".toolbar"), 200);
  const front = [...was.covers.values()][0];
  if (!front) return;
  const order = [...was.covers.keys()];
  let others = 0;
  const flights = [...page.querySelectorAll<HTMLElement>(".coll-clip")]
    .map((card) => ({ card, thumb: card.querySelector<HTMLElement>(".coll-thumb")!, at: order.indexOf(card.dataset.path!) }))
    .map((f) => ({ ...f, rect: f.thumb.getBoundingClientRect() }))
    .filter((f) => f.at >= 0 || onScreen(f.rect));
  for (const { card, thumb, at, rect } of flights) {
    const place = at >= 0 ? at : order.length + others++;
    const pic = was.covers.get(card.dataset.path!) ?? { rect: front.rect, opacity: 0 };
    const delay = Math.min(place * 22, 200);
    const z = { zIndex: Math.max(1, 50 - place) };
    card.animate([z, z], { duration: 340 + delay });
    thumb.animate(
      [
        { transformOrigin: "0 0", transform: onto(pic.rect, rect), opacity: pic.opacity },
        { opacity: 1, offset: 0.35 },
        { transformOrigin: "0 0", transform: "none", opacity: 1 },
      ],
      { duration: 340, delay, easing: EASE, fill: "backwards" },
    );
    [...card.children].filter((c) => c !== thumb).forEach((c) => fade(c, 160, 220 + delay));
  }
}

/** Back onto the pile. The clips are gone from the page by now, so copies of their pictures
 *  fly instead. Returns a function that takes away any still flying. */
export function stackUp(page: Element, id: string, was: Before) {
  const tile = tileOf(page, id);
  const pics = tile ? picsOf(tile) : [];
  fade(page.querySelector(".coll-tiles"), 220);
  if (!pics.length) return () => {};
  const ends = pics.map((p) => ({ path: p.dataset.path!, rect: p.getBoundingClientRect(), opacity: Number(getComputedStyle(p).opacity) }));
  const copies = [...was.clips].map(([path, { rect, src }]) => {
    const at = ends.findIndex((e) => e.path === path);
    const end = ends[at] ?? { ...ends[0], opacity: 0 };
    const copy = document.createElement("div");
    copy.className = "coll-fly";
    Object.assign(copy.style, { left: `${rect.left}px`, top: `${rect.top}px`, width: `${rect.width}px`, height: `${rect.height}px`, zIndex: String(at < 0 ? 40 : 50 - at) });
    if (src) copy.append(Object.assign(new Image(), { src, alt: "" }));
    document.body.append(copy);
    const hold = { opacity: 0 };
    pics[at]?.animate([hold, hold], { duration: 260 });
    copy.animate([{ transform: "none", opacity: 1 }, { transform: onto(end.rect, rect), opacity: end.opacity }], { duration: 260, easing: EASE, fill: "forwards" }).onfinish = () => copy.remove();
    return copy;
  });
  return () => copies.forEach((c) => c.remove());
}
