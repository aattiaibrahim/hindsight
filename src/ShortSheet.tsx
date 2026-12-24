import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { CropRect, Hide, ShortOpts } from "./api";

/** Make a Short: a vertical 9:16 copy of the clip, framed here (short.rs makes it). */

const W = 1080;
const H = 1920;
/** The preview's size on screen (a quarter of the Short). */
const PW = 270;
const PH = 480;

type Layout = ShortOpts["layout"];
const LAYOUTS: { id: Layout; label: string; sub: string }[] = [
  { id: "crop", label: "Crop", sub: "fills the screen" },
  { id: "fit", label: "Fit, blurred fill", sub: "the whole picture" },
  { id: "cam", label: "Facecam on top", sub: "your camera over the game" },
];

const even = (v: number) => Math.max(2, Math.round(v)) & ~1;

/** The biggest part of a w×h picture with the shape `aspect`, centred on `x` across (as short.rs). */
export function shortWindow(w: number, h: number, aspect: number, x: number) {
  const [cw, ch] = w / h > aspect ? [Math.min(even(h * aspect), w & ~1), h & ~1] : [w & ~1, Math.min(even(w / aspect), h & ~1)];
  const left = Math.min(Math.max(0, Math.round(x * w - cw / 2)), (w & ~1) - cw) & ~1;
  return { cw, ch, left, top: ((h & ~1) - ch) / 2 };
}
/** How tall the camera is on top, in the Short's pixels (as short.rs). */
const camHeight = (cw: number, ch: number) => even(Math.min(960, Math.max(480, (W * ch) / Math.max(1, cw))));

/** The title as a picture: white, bold, on a dark rounded box, at most two lines. */
export function titleCanvas(text: string): HTMLCanvasElement | null {
  const t = text.trim();
  if (!t) return null;
  const c = document.createElement("canvas");
  const g = c.getContext("2d");
  if (!g) return null;
  const family = getComputedStyle(document.body).fontFamily || "sans-serif";
  const font = `800 64px ${family}`;
  g.font = font;
  const max = 900;
  // Words into lines that fit; a third line's words go on the second, cut with "…".
  const lines: string[] = [];
  for (const word of t.split(/\s+/)) {
    const last = lines[lines.length - 1];
    if (last != null && g.measureText(`${last} ${word}`).width <= max) lines[lines.length - 1] = `${last} ${word}`;
    else lines.push(word);
  }
  if (lines.length > 2) lines.splice(1, lines.length, lines.slice(1).join(" "));
  const fit = (s: string) => {
    if (g.measureText(s).width <= max) return s;
    while (s.length > 1 && g.measureText(`${s}…`).width > max) s = s.slice(0, -1);
    return `${s.trimEnd()}…`;
  };
  const shown = lines.map(fit);
  const lineH = 78;
  const padX = 36;
  const padY = 22;
  const width = Math.min(W - 40, Math.ceil(Math.max(...shown.map((l) => g.measureText(l).width))) + padX * 2);
  c.width = width;
  c.height = shown.length * lineH + padY * 2;
  g.font = font;
  g.fillStyle = "rgba(0, 0, 0, 0.62)";
  g.beginPath();
  g.roundRect(0, 0, c.width, c.height, 28);
  g.fill();
  g.fillStyle = "#fff";
  g.textAlign = "center";
  g.textBaseline = "middle";
  shown.forEach((l, i) => g.fillText(l, c.width / 2, padY + lineH * i + lineH / 2 + 2));
  return c;
}

const fmt = (s: number) => {
  const t = Math.max(0, Math.round(s));
  return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`;
};

/** Where the camera is in the clip by default: its place in Settings, or the top right. */
export function defaultCam(s: { cameraX?: number; cameraY?: number; cameraSize?: number; cameraFill?: boolean } | null | undefined, vw: number, vh: number): CropRect {
  const size = s?.cameraSize && s.cameraSize > 0.02 ? s.cameraSize : 0.24;
  const aspect = s?.cameraFill ? 4 / 3 : 16 / 9;
  const h = Math.min(1, (size * (vw || 16)) / aspect / (vh || 9));
  const x = s?.cameraSize ? Math.min(1 - size, Math.max(0, s.cameraX ?? 0)) : 1 - size - 0.01;
  const y = s?.cameraSize ? Math.min(1 - h, Math.max(0, s.cameraY ?? 0)) : 0.02;
  return { x, y, w: size, h };
}

export type ShortTrim = { len: number; pieces: [number, number][]; ramp: string | null; fast?: number[]; quiet?: boolean[]; hides?: Hide[] };

export function ShortSheet({
  name,
  video,
  wholeLen,
  trim,
  camDefault,
  onSave,
  onClose,
}: {
  /** The clip's name, without its extension */
  name: string;
  /** Studio's player: its current frame is the preview */
  video: HTMLVideoElement | null;
  wholeLen: number;
  /** Studio's trim, if there is one */
  trim: ShortTrim | null;
  camDefault: (vw: number, vh: number) => CropRect;
  onSave: (opts: ShortOpts, trim: ShortTrim | null, title: HTMLCanvasElement | null) => void;
  onClose: () => void;
}) {
  const [layout, setLayout] = useState<Layout>(() => {
    const l = localStorage.getItem("rewind.shortLayout");
    return l === "fit" || l === "cam" ? l : "crop";
  });
  const [x, setX] = useState(0.5);
  const vw = video?.videoWidth || 1920;
  const vh = video?.videoHeight || 1080;
  const [cam, setCam] = useState<CropRect>(() => camDefault(vw, vh));
  const [useTrim, setUseTrim] = useState(!!trim);
  const [titleOn, setTitleOn] = useState(false);
  const [title, setTitle] = useState(name);
  const preview = useRef<HTMLCanvasElement>(null);
  const source = useRef<HTMLCanvasElement>(null);
  const titlePic = titleOn ? titleCanvas(title) : null;
  const titleKey = titleOn ? title : "";
  const len = useTrim && trim ? trim.len : wholeLen;

  // The camera's box in pixels, and how tall it is on top of the Short.
  const camPx = { cw: Math.max(16, cam.w * vw), ch: Math.max(16, cam.h * vh) };
  const top = camHeight(camPx.cw, camPx.ch);
  // The part of the picture the main window shows, and its shape.
  const win = layout === "cam" ? shortWindow(vw, vh, W / (H - top), x) : shortWindow(vw, vh, W / H, x);

  const draw = useCallback(() => {
    const c = preview.current;
    const g = c?.getContext("2d");
    if (!c || !g) return;
    const dpr = window.devicePixelRatio || 1;
    if (c.width !== PW * dpr) {
      c.width = PW * dpr;
      c.height = PH * dpr;
    }
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.fillStyle = "#000";
    g.fillRect(0, 0, PW, PH);
    const v = video;
    const ready = !!v && v.readyState >= 2;
    const k = PW / W;
    if (ready) {
      if (layout === "fit") {
        // Cover, blurred and darker; then the whole picture across the middle.
        const s = Math.max(PW / vw, PH / vh);
        g.filter = "blur(10px) brightness(0.78)";
        g.drawImage(v, (PW - vw * s) / 2, (PH - vh * s) / 2, vw * s, vh * s);
        g.filter = "none";
        const f = Math.min(PW / vw, PH / vh);
        g.drawImage(v, (PW - vw * f) / 2, (PH - vh * f) / 2, vw * f, vh * f);
      } else if (layout === "cam") {
        const t = top * k;
        // The camera covers its strip (cut to fit, like the Short).
        const sx = cam.x * vw;
        const sy = cam.y * vh;
        const s = Math.max(PW / camPx.cw, t / camPx.ch);
        const cw = PW / s;
        const ch = t / s;
        g.drawImage(v, sx + (camPx.cw - cw) / 2, sy + (camPx.ch - ch) / 2, cw, ch, 0, 0, PW, t);
        g.drawImage(v, win.left, win.top, win.cw, win.ch, 0, t, PW, PH - t);
      } else {
        g.drawImage(v, win.left, win.top, win.cw, win.ch, 0, 0, PW, PH);
      }
    }
    if (titlePic) {
      const w = titlePic.width * k;
      const h = titlePic.height * k;
      const y = layout === "cam" ? top * k - h / 2 : 150 * k;
      g.drawImage(titlePic, (PW - w) / 2, y, w, h);
    }
    // The whole picture, with the camera's box on it (Facecam only).
    const sc = source.current;
    const sg = sc?.getContext("2d");
    if (layout === "cam" && sc && sg) {
      const SW = 240;
      const SH = Math.round((SW * vh) / vw);
      if (sc.width !== SW * dpr || sc.height !== SH * dpr) {
        sc.width = SW * dpr;
        sc.height = SH * dpr;
        sc.style.height = `${SH}px`;
      }
      sg.setTransform(dpr, 0, 0, dpr, 0, 0);
      sg.fillStyle = "#000";
      sg.fillRect(0, 0, SW, SH);
      if (ready) sg.drawImage(v!, 0, 0, SW, SH);
      sg.strokeStyle = "#fff";
      sg.lineWidth = 2;
      sg.setLineDash([]);
      sg.strokeRect(cam.x * SW, cam.y * SH, cam.w * SW, cam.h * SH);
      sg.fillStyle = "rgba(0, 0, 0, 0.35)";
      sg.fillRect(0, 0, SW, cam.y * SH);
      sg.fillRect(0, (cam.y + cam.h) * SH, SW, SH - (cam.y + cam.h) * SH);
      sg.fillRect(0, cam.y * SH, cam.x * SW, cam.h * SH);
      sg.fillRect((cam.x + cam.w) * SW, cam.y * SH, SW - (cam.x + cam.w) * SW, cam.h * SH);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [video, layout, x, cam, vw, vh, titleKey]);

  useLayoutEffect(draw, [draw]);
  // A new frame (seeking, playing) redraws it.
  useEffect(() => {
    const v = video;
    if (!v) return;
    const events = ["seeked", "loadeddata", "timeupdate"];
    events.forEach((e) => v.addEventListener(e, draw));
    return () => events.forEach((e) => v.removeEventListener(e, draw));
  }, [video, draw]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose]);

  // Dragging the preview moves the frame across the picture.
  const drag = useRef<{ x0: number; v0: number } | null>(null);
  const movable = layout !== "fit" && win.cw < vw - 2;
  const onDown = (e: React.PointerEvent) => {
    if (!movable) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x0: e.clientX, v0: x };
  };
  const onMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    // A pixel on the preview is this much of the picture's width.
    const per = win.cw / PW / vw;
    const lo = win.cw / 2 / vw;
    setX(Math.min(1 - lo, Math.max(lo, d.v0 - (e.clientX - d.x0) * per)));
  };
  const onUp = () => {
    drag.current = null;
  };
  // Dragging the camera's box on the whole picture.
  const camDrag = useRef<{ x0: number; y0: number; c: CropRect } | null>(null);
  const onCamDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    camDrag.current = { x0: e.clientX, y0: e.clientY, c: cam };
  };
  const onCamMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const d = camDrag.current;
    if (!d) return;
    const r = e.currentTarget.getBoundingClientRect();
    const nx = Math.min(1 - d.c.w, Math.max(0, d.c.x + (e.clientX - d.x0) / r.width));
    const ny = Math.min(1 - d.c.h, Math.max(0, d.c.y + (e.clientY - d.y0) / r.height));
    setCam({ ...d.c, x: nx, y: ny });
  };
  const resizeCam = (w: number) =>
    setCam((c) => {
      const h = Math.min(1, (c.h / c.w) * w);
      return { x: Math.min(c.x, 1 - w), y: Math.min(c.y, 1 - h), w, h };
    });

  const pick = (l: Layout) => {
    setLayout(l);
    localStorage.setItem("rewind.shortLayout", l);
  };
  const lengthNote =
    len <= 180 ? "fits Shorts, TikTok and Reels" : "over 3 minutes: YouTube won't count it as a Short, and Reels stop at 3 minutes";

  return createPortal(
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal short-sheet" role="dialog" aria-modal="true" aria-labelledby="short-title" onClick={(e) => e.stopPropagation()}>
        <div className="short-preview">
          <canvas
            ref={preview}
            className={movable ? "movable" : ""}
            style={{ width: PW, height: PH }}
            onPointerDown={onDown}
            onPointerMove={onMove}
            onPointerUp={onUp}
            onPointerCancel={onUp}
            aria-label="Preview of the Short"
          />
          <small className="muted">{movable ? "Drag to move the frame" : layout === "fit" ? "The whole picture, nothing cut off" : " "}</small>
        </div>
        <div className="short-side">
          <div>
            <h2 id="short-title">Make a Short</h2>
            <p className="muted">A vertical copy; the original stays as it is.</p>
          </div>
          <div className="short-group">
            <span className="short-label">Layout</span>
            <div className="short-layouts" role="radiogroup" aria-label="Layout">
              {LAYOUTS.map((l) => (
                <button key={l.id} role="radio" aria-checked={layout === l.id} className={`short-layout ${layout === l.id ? "on" : ""}`} onClick={() => pick(l.id)}>
                  <b>{l.label}</b>
                  <span>{l.sub}</span>
                </button>
              ))}
            </div>
          </div>
          {layout === "cam" && (
            <div className="short-group">
              <span className="short-label">Where your camera is in the clip</span>
              <canvas
                ref={source}
                className="short-source"
                style={{ width: 240 }}
                onPointerDown={onCamDown}
                onPointerMove={onCamMove}
                onPointerUp={() => (camDrag.current = null)}
                onPointerCancel={() => (camDrag.current = null)}
                aria-label="The whole picture: drag the box onto your camera"
              />
              <label className="short-size">
                Size
                <input type="range" min={0.08} max={0.6} step={0.01} value={cam.w} onChange={(e) => resizeCam(Number(e.target.value))} />
              </label>
              <small className="muted">Drag the box onto your camera. It starts where your camera is in Settings.</small>
            </div>
          )}
          <div className="short-group">
            <span className="short-label">Length</span>
            {trim ? (
              <div className="seg" role="radiogroup" aria-label="Length">
                <button role="radio" aria-checked={useTrim} className={useTrim ? "on" : ""} onClick={() => setUseTrim(true)}>
                  Your trim · {fmt(trim.len)}
                </button>
                <button role="radio" aria-checked={!useTrim} className={!useTrim ? "on" : ""} onClick={() => setUseTrim(false)}>
                  Whole clip · {fmt(wholeLen)}
                </button>
              </div>
            ) : (
              <span>{fmt(wholeLen)}</span>
            )}
            <small className={len <= 180 ? "muted" : "err-text"}>{lengthNote}</small>
          </div>
          <div className="short-group">
            <label className="check-row">
              <input type="checkbox" checked={titleOn} onChange={(e) => setTitleOn(e.target.checked)} />
              Title at the top
            </label>
            {titleOn && <input className="text-input" value={title} maxLength={80} onChange={(e) => setTitle(e.target.value)} aria-label="Title" autoFocus />}
          </div>
          <div className="short-foot">
            <small className="muted short-out">
              → {name} (Short).mp4 · 1080×1920
            </small>
            <div className="row">
              <button className="btn" onClick={onClose}>
                Cancel
              </button>
              <button
                className="btn primary"
                onClick={() => onSave({ layout, x, cam: layout === "cam" ? cam : null }, useTrim ? trim : null, titlePic)}
              >
                Save Short
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>,
    document.body,
  );
}
