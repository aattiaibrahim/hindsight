import { useEffect, useRef } from "react";

/** It stops by itself after this long (the mouse was left lying on a clip). */
const STOP_AFTER_MS = 60_000;

/**
 * A clip playing inside its small picture, muted and looping, from about a third in
 * (where the action usually is). Put over the thumbnail, it fades in with its first
 * frame. Nothing is made or stored: the graphics card plays the clip itself, and it's
 * let go of as soon as this is taken away.
 *
 * The frames are drawn here, not by a <video>: that squeezes 1080p into a card in one
 * go, skipping most of its pixels, which looks rough and shimmers. Halving it a few
 * times first keeps every pixel's share (about 0.1 ms a frame).
 */
export function CardVideo({ src, onStop }: { src: string; onStop: () => void }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const stop = useRef(onStop);
  stop.current = onStop;
  useEffect(() => {
    const canvas = ref.current;
    const g = canvas?.getContext("2d", { alpha: false });
    if (!canvas || !g) return;
    const v = document.createElement("video");
    v.muted = true;
    v.loop = true;
    v.playsInline = true;
    v.preload = "auto";
    let from = 0;
    let shown = false;
    let next = 0;
    let steps: CanvasRenderingContext2D[] = [];
    let part = { x: 0, y: 0, w: 0, h: 0 };

    /** The part of the video that fills the card, as its thumbnail does: without black
     *  bars the thumbnail was cut free of, and centred. */
    const fit = () => {
      const dpr = window.devicePixelRatio || 1;
      canvas.width = Math.max(1, Math.round(canvas.clientWidth * dpr));
      canvas.height = Math.max(1, Math.round(canvas.clientHeight * dpr));
      let [w, h] = [v.videoWidth, v.videoHeight];
      const img = canvas.parentElement?.querySelector("img");
      const shape = img?.naturalHeight ? img.naturalWidth / img.naturalHeight : w / h;
      if (shape < (w / h) * 0.98) w = h * shape;
      else if (shape > (w / h) * 1.02) h = w / shape;
      const card = canvas.width / canvas.height;
      if (w / h > card) w = h * card;
      else h = w / card;
      part = { x: (v.videoWidth - w) / 2, y: (v.videoHeight - h) / 2, w, h };
      steps = [];
      for (let k = 2; w / k >= canvas.width; k *= 2) {
        const c = document.createElement("canvas");
        c.width = Math.round(w / k);
        c.height = Math.round(h / k);
        const s = c.getContext("2d", { alpha: false });
        if (s) steps.push(s);
      }
      g.imageSmoothingQuality = "high";
    };

    const draw = (_: number, frame: VideoFrameCallbackMetadata) => {
      next = v.requestVideoFrameCallback(draw);
      // Not the clip's very first frame while it's still on its way to `from`.
      if (!shown && frame.mediaTime < from - 1) return;
      const [first, ...rest] = [...steps, g];
      first.drawImage(v, part.x, part.y, part.w, part.h, 0, 0, first.canvas.width, first.canvas.height);
      let last = first.canvas;
      for (const s of rest) {
        s.drawImage(last, 0, 0, s.canvas.width, s.canvas.height);
        last = s.canvas;
      }
      if (!shown) {
        shown = true;
        canvas.classList.add("on");
      }
    };

    v.onloadedmetadata = () => {
      // Sound only, or a codec this PC can't show: the thumbnail stays.
      if (!v.videoWidth) return stop.current();
      fit();
      if (isFinite(v.duration) && v.duration > 6) v.currentTime = from = v.duration / 3;
      next = v.requestVideoFrameCallback(draw);
      v.play().catch(() => {});
    };
    const end = () => stop.current();
    const hidden = () => document.hidden && end();
    // The mouse is over something else. The card hears of that itself, except when what was
    // over it went away (its menu, closed by a click elsewhere).
    const card = canvas.closest("button");
    const over = (e: PointerEvent) => card && !card.contains(e.target as Node) && end();
    v.onerror = end;
    v.src = src;
    const timer = window.setTimeout(end, STOP_AFTER_MS);
    // Another window (a game) came to the front.
    window.addEventListener("blur", end);
    window.addEventListener("pointerover", over, true);
    document.addEventListener("visibilitychange", hidden);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("blur", end);
      window.removeEventListener("pointerover", over, true);
      document.removeEventListener("visibilitychange", hidden);
      v.cancelVideoFrameCallback(next);
      v.onerror = v.onloadedmetadata = null;
      v.pause();
      // Lets go of the file and the decoder now, not whenever memory is next tidied.
      v.removeAttribute("src");
      v.load();
    };
  }, [src]);
  return <canvas ref={ref} className="card-video" aria-hidden="true" />;
}
