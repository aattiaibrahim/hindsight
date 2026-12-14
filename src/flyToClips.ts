import { moving } from "./activity";

/**
 * "It's in your Clips now", shown: the clip's picture shrinks into Clips in the sidebar,
 * which gives a small bump and a +1. Only transform and opacity move, so it costs next to
 * nothing, and nothing at all with animations off or the window hidden.
 */

const FLY_MS = 620;
const SHOW_MS = 260;

type Spot = { left: number; top: number; width: number; height: number };

/** A still of what `el` shows now (its video's frame or its picture), small enough to be cheap. */
export function stillOf(el: Element | null): HTMLCanvasElement | null {
  if (!el) return null;
  const video = el.querySelector("video");
  const img = el.querySelector("img");
  const src = video && video.readyState >= 2 && video.videoWidth ? video : img?.complete && img.naturalWidth ? img : null;
  if (!src) return null;
  const w = src instanceof HTMLVideoElement ? src.videoWidth : src.naturalWidth;
  const h = src instanceof HTMLVideoElement ? src.videoHeight : src.naturalHeight;
  const c = document.createElement("canvas");
  c.width = Math.min(640, w);
  c.height = Math.max(1, Math.round((c.width * h) / w));
  try {
    c.getContext("2d")?.drawImage(src, 0, 0, c.width, c.height);
  } catch {
    return null;
  }
  return c;
}

export const spotOf = (el: Element): Spot => {
  const r = el.getBoundingClientRect();
  return { left: r.left, top: r.top, width: r.width, height: r.height };
};

/** Can it be seen at all? (When not, the caller says it in words.) */
export const canFly = () => moving() && !document.hidden && !!document.querySelector('.nav-item[data-view="clips"]');

/**
 * Fly `picture` from `from` into Clips. `appear`: it wasn't on screen yet (a clip just
 * saved), so it fades in and rests a moment first. `plus`: how many were added, shown
 * when it lands (0: not this one, when several fly together).
 */
export function flyToClips(from: Spot, picture: HTMLElement | null, { appear = false, plus = 1, delay = 0 } = {}): boolean {
  const tile = document.querySelector<HTMLElement>('.nav-item[data-view="clips"] .nav-tile');
  if (!canFly() || !tile || from.width < 1 || from.height < 1) return false;
  const box = document.createElement("div");
  box.className = "fly-clip";
  box.setAttribute("aria-hidden", "true");
  Object.assign(box.style, { left: `${from.left}px`, top: `${from.top}px`, width: `${from.width}px`, height: `${from.height}px` });
  if (picture) box.append(picture);
  document.body.append(box);
  const go = () => {
    const to = tile.getBoundingClientRect();
    const scale = Math.max(to.width / from.width, 0.02);
    const x = to.left + to.width / 2 - (from.left + (from.width * scale) / 2);
    const y = to.top + to.height / 2 - (from.top + (from.height * scale) / 2);
    const fly = box.animate(
      [
        { transform: "none", opacity: 1 },
        { opacity: 1, offset: 0.75 },
        { transform: `translate(${x}px, ${y}px) scale(${scale})`, opacity: 0 },
      ],
      { duration: FLY_MS, delay, easing: "cubic-bezier(0.45, 0, 0.2, 1)", fill: "both" },
    );
    fly.onfinish = () => {
      box.remove();
      land(tile, plus);
    };
    fly.oncancel = () => box.remove();
  };
  if (!appear) go();
  else {
    const show = box.animate(
      [
        { opacity: 0, transform: "translateY(14px)" },
        { opacity: 1, transform: "none" },
      ],
      { duration: SHOW_MS, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
    );
    show.onfinish = () => window.setTimeout(go, 380);
  }
  return true;
}

function land(tile: HTMLElement, plus: number) {
  if (!plus || !tile.isConnected) return;
  tile.animate([{ transform: "none" }, { transform: "scale(1.22)", offset: 0.35 }, { transform: "none" }], { duration: 380, easing: "ease-out" });
  const at = tile.getBoundingClientRect();
  const n = document.createElement("span");
  n.className = "fly-plus";
  n.setAttribute("aria-hidden", "true");
  n.textContent = `+${plus}`;
  Object.assign(n.style, { left: `${at.right - 8}px`, top: `${at.top - 8}px` });
  document.body.append(n);
  n.animate(
    [
      { opacity: 0, transform: "translateY(6px)" },
      { opacity: 1, transform: "none", offset: 0.15 },
      { opacity: 1, transform: "none", offset: 0.75 },
      { opacity: 0, transform: "translateY(-6px)" },
    ],
    { duration: 1500, easing: "ease-out" },
  ).onfinish = () => n.remove();
}
