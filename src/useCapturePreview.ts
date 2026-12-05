import { useCallback, useEffect, useRef, useState } from "react";
import { api, errText } from "./api";

const FRAME_MS = 1000 / 60;

/** One frame in flight. Capture and drawing count toward the frame budget.
 *  While a game is open the preview pauses (`paused`: the game's name, "" for "the game
 *  in front"); `showAnyway` shows it regardless until the page closes. */
export function useCapturePreview(name = "", id = "", live = false, sourceKey = "") {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [shape, setShape] = useState<{ width: number; height: number }>();
  const [error, setError] = useState("");
  const [paused, setPaused] = useState<string>();
  const [force, setForce] = useState(false);
  const [fps, setFps] = useState(0);

  useEffect(() => {
    let stopped = false;
    let timer = 0;
    let sampleAt = performance.now();
    let due = sampleAt;
    let animation = 0;
    let pending: ArrayBuffer | undefined;
    let frames = 0;
    let key = "";
    const context = canvas.current?.getContext("2d");
    setShape(undefined);
    setError("");
    setPaused(undefined);
    setFps(0);
    const paint = (now: number) => {
      if (stopped) return;
      if (!document.hidden && pending && context && now >= due - 4) {
        const buffer = pending;
        pending = undefined;
        due += FRAME_MS;
        if (due < now - FRAME_MS) due = now;
        const header = new DataView(buffer);
        const width = header.getUint32(0, true);
        const height = header.getUint32(4, true);
        const dimensions = width + "x" + height;
        if (dimensions !== key) {
          context.canvas.width = width;
          context.canvas.height = height;
          key = dimensions;
          setShape({ width, height });
        }
        context.putImageData(new ImageData(new Uint8ClampedArray(buffer, 8), width, height), 0, 0);
        frames++;
      }
      if (now - sampleAt >= 1000) {
        setFps(Math.round(frames * 1000 / (now - sampleAt)));
        frames = 0;
        sampleAt = now;
      }
      animation = requestAnimationFrame(paint);
    };
    const tick = async () => {
      if (stopped) return;
      if (document.hidden) {
        frames = 0;
        sampleAt = performance.now();
        due = sampleAt;
        timer = window.setTimeout(tick, 250);
        return;
      }
      const requestedAt = performance.now();
      let delay = 8;
      try {
        const buffer = await api.screenFrame(name, id, live, force);
        if (stopped) return;
        if (buffer.byteLength) pending = buffer;
        setError("");
        setPaused(undefined);
      } catch (e) {
        if (stopped) return;
        pending = undefined;
        const reason = errText(e);
        if (reason.startsWith("game:")) {
          const game = reason.slice(5);
          setPaused(game === "foreground" ? "" : game);
          setError("");
        } else {
          setPaused(undefined);
          setError(reason);
        }
        setFps(0);
        delay = 1000;
      }
      timer = window.setTimeout(tick, Math.max(0, delay - (performance.now() - requestedAt)));
    };
    animation = requestAnimationFrame(paint);
    void tick();
    return () => { stopped = true; clearTimeout(timer); cancelAnimationFrame(animation); };
  }, [name, id, live, sourceKey, force]);

  const showAnyway = useCallback(() => setForce(true), []);
  return { canvas, shape, error, paused, showAnyway, fps };
}
