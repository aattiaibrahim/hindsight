import { useRef, useState } from "react";

/** Part of the picture to keep, as fractions of the frame (0..1). With `fit`, the whole
 * picture is kept in a new shape instead (`ratio` is width / height), over a blurred
 * copy of itself or black bars, and x, y, w and h are ignored. */
export type Crop = { x: number; y: number; w: number; h: number; fit?: { ratio: number; blur: boolean } };

export const WHOLE: Crop = { x: 0, y: 0, w: 1, h: 1 };

export const isWhole = (c: Crop | null) => !c || (!c.fit && c.x <= 0.002 && c.y <= 0.002 && c.w >= 0.998 && c.h >= 0.998);

/** Shapes people crop to; `null` is free. */
export const CROP_PRESETS: [string, number | null, string][] = [
  ["Free", null, "Any shape"],
  ["16:9", 16 / 9, "Widescreen, YouTube"],
  ["9:16", 9 / 16, "TikTok, Shorts, Reels"],
  ["1:1", 1, "Square"],
  ["4:5", 4 / 5, "Instagram, portrait"],
  ["4:3", 4 / 3, "Classic"],
  ["21:9", 21 / 9, "Ultrawide, cinema"],
];

/** The saved size of a new shape (as the app makes it): holds the whole picture, its
 * long side no longer than the clip's, in even pixels. */
export function fitFrame(ratio: number, width: number, height: number) {
  const even = (v: number) => Math.max(2, Math.floor(Math.round(v) / 2) * 2);
  const w = Math.max(2, width), h = Math.max(2, height);
  const r = Math.min(5, Math.max(0.2, ratio));
  const [fw, fh] = r < w / h ? [w, w / r] : [h * r, h];
  const s = Math.min(1, Math.max(w, h) / Math.max(fw, fh));
  return [even(fw * s), even(fh * s)];
}

const MIN = 0.05;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** The biggest box of `ratio` (width / height in pixels) that fits, in the middle. */
export function fitRatio(ratio: number, videoAr: number): Crop {
  // In fractions: (w * W) / (h * H) = ratio, so w / h = ratio / videoAr.
  const k = ratio / videoAr;
  const [w, h] = k >= 1 ? [1, 1 / k] : [k, 1];
  return { x: (1 - w) / 2, y: (1 - h) / 2, w, h };
}

/** Output size in pixels, to show next to the box. */
export function cropPixels(c: Crop, width: number, height: number) {
  const even = (v: number) => Math.max(2, Math.floor(Math.round(v) / 2) * 2);
  return [even(c.w * width), even(c.h * height)];
}

type Handle = "move" | "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";
const HANDLES: Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

/**
 * A box over the video: drag it to move, drag its edges or corners to resize.
 * With a shape picked (`ratio`), it keeps that shape. Outside the box is dimmed.
 * The corners are thick accent brackets, and every edge can be grabbed along its
 * whole length (it lights up under the pointer). Handles sit inside the box, so
 * they're never cut off when it fills the frame. The thirds grid shows only while
 * dragging, and the size sits in a pill at the bottom.
 */
export function CropBox({
  value,
  onChange,
  ratio,
  videoAr,
  editing,
  label,
}: {
  value: Crop;
  onChange: (c: Crop) => void;
  ratio: number | null;
  videoAr: number;
  editing: boolean;
  label?: string;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [dragging, setDragging] = useState(false);

  const start = (handle: Handle) => (e: React.PointerEvent) => {
    if (!editing || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const rect = root.current!.getBoundingClientRect();
    const c0 = value;
    const p0 = [e.clientX, e.clientY];
    const k = ratio ? ratio / videoAr : null; // w / h in fractions when the shape is locked
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    setDragging(true);
    const move = (ev: PointerEvent) => {
      const dx = (ev.clientX - p0[0]) / rect.width;
      const dy = (ev.clientY - p0[1]) / rect.height;
      if (handle === "move") {
        onChange({ ...c0, x: clamp(c0.x + dx, 0, 1 - c0.w), y: clamp(c0.y + dy, 0, 1 - c0.h) });
        return;
      }
      let l = c0.x, t = c0.y, r = c0.x + c0.w, b = c0.y + c0.h;
      if (handle.includes("w")) l = clamp(l + dx, 0, r - MIN);
      if (handle.includes("e")) r = clamp(r + dx, l + MIN, 1);
      if (handle.includes("n")) t = clamp(t + dy, 0, b - MIN);
      if (handle.includes("s")) b = clamp(b + dy, t + MIN, 1);
      if (k) {
        // Keep the shape: the dragged side leads, the other follows, anchored
        // on the opposite side (or the middle, for a plain edge).
        let w = r - l, h = b - t;
        if (handle === "n" || handle === "s") w = h * k;
        else h = w / k;
        // Shrink to fit the frame.
        const cx = handle === "n" || handle === "s" ? (c0.x + c0.w / 2) : handle.includes("w") ? r : l;
        const cy = handle === "e" || handle === "w" ? (c0.y + c0.h / 2) : handle.includes("n") ? b : t;
        const maxW = handle === "n" || handle === "s" ? 2 * Math.min(cx, 1 - cx) : handle.includes("w") ? cx : 1 - cx;
        const maxH = handle === "e" || handle === "w" ? 2 * Math.min(cy, 1 - cy) : handle.includes("n") ? cy : 1 - cy;
        const s = Math.min(1, maxW / w, maxH / h);
        w *= s;
        h *= s;
        l = handle === "n" || handle === "s" ? cx - w / 2 : handle.includes("w") ? cx - w : cx;
        t = handle === "e" || handle === "w" ? cy - h / 2 : handle.includes("n") ? cy - h : cy;
        r = l + w;
        b = t + h;
      }
      onChange({ x: l, y: t, w: r - l, h: b - t });
    };
    const up = () => {
      setDragging(false);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  const pc = (v: number) => `${v * 100}%`;
  return (
    <div ref={root} className={`crop-layer ${editing ? "editing" : ""} ${dragging ? "dragging" : ""}`}>
      <div
        className="crop-box"
        style={{ left: pc(value.x), top: pc(value.y), width: pc(value.w), height: pc(value.h) }}
        onPointerDown={start("move")}
      >
        {editing && (
          <>
            {dragging && <div className="crop-grid" />}
            {HANDLES.map((h) => (
              <div key={h} className={`crop-h ${h}`} onPointerDown={start(h)}>
                {h.length === 2 && (
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M 3 21 V 3 H 21" />
                  </svg>
                )}
              </div>
            ))}
          </>
        )}
        {label && <span className="crop-size mono">{label}</span>}
      </div>
    </div>
  );
}
