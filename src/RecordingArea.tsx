import { useEffect, useRef, useState } from "react";
import { api, CropRect, Monitor, Settings } from "./api";
import { CameraBox } from "./CameraSettings";
import { CropBox, cropPixels, fitRatio, isWhole, WHOLE } from "./CropBox";

/** The gap between preview frames (it's raw pixels drawn on a canvas: about 25-30 a second). */
const EVERY_MS = 15;

const SHAPES: [string, number | null][] = [
  ["Free", null],
  ["16:9", 16 / 9],
  ["4:3", 4 / 3],
  ["1:1", 1],
  ["9:16", 9 / 16],
];

/**
 * Pick the part of the screen to record, on a live preview of it (like OBS).
 * The preview only runs while this is open and the window is showing, and the
 * app refuses it while a game is running, so it never costs in-game FPS.
 */
export function RecordingArea({
  area,
  screen,
  onSave,
  camera,
}: {
  area: CropRect | null;
  screen: Monitor | undefined;
  onSave: (a: CropRect | null) => void;
  /** The camera box to place on the preview, when the camera is on */
  camera?: { s: Settings; set: (p: Partial<Settings>) => void };
}) {
  const [camTools, setCamTools] = useState<HTMLDivElement | null>(null);
  const [frame, setFrame] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [paused, setPaused] = useState<string>(""); // "", "error" or "game:<name>"
  const [draft, setDraft] = useState<CropRect>(area ?? WHOLE);
  const [ratio, setRatio] = useState<number | null>(null);

  // A saved change elsewhere (or a reset) shows up in the box.
  useEffect(() => setDraft(area ?? WHOLE), [area?.x, area?.y, area?.w, area?.h]); // eslint-disable-line react-hooks/exhaustive-deps

  // The screen picked in Settings: a new pick shows at once (it doesn't wait for the save).
  const screenName = screen?.name ?? "";
  const screenId = screen?.id ?? "";
  useEffect(() => {
    let stop = false;
    let timer = 0;
    const tick = async () => {
      if (stop) return;
      if (document.hidden) {
        timer = window.setTimeout(tick, 1000);
        return;
      }
      try {
        const buf = await api.screenFrame(screenName, screenId);
        if (stop) return;
        const dv = new DataView(buf);
        const w = dv.getUint32(0, true);
        const h = dv.getUint32(4, true);
        const c = canvas.current;
        if (c && w && h) {
          if (c.width !== w || c.height !== h) {
            c.width = w;
            c.height = h;
          }
          c.getContext("2d")?.putImageData(new ImageData(new Uint8ClampedArray(buf, 8, w * h * 4), w, h), 0, 0);
          setFrame(true);
        }
        setPaused("");
        timer = window.setTimeout(tick, EVERY_MS);
      } catch (e) {
        if (stop) return;
        // A game started: stop grabbing the screen, check again now and then.
        const why = String(e);
        setPaused(why.startsWith("game") ? why : "error");
        timer = window.setTimeout(tick, 3000);
      }
    };
    tick();
    return () => {
      stop = true;
      clearTimeout(timer);
    };
  }, [screenName, screenId]);

  const sw = screen?.width || 1920;
  const sh = screen?.height || 1080;
  const ar = sw / sh;
  const [pw, ph] = cropPixels(draft, sw, sh);
  const changed = JSON.stringify(isWhole(draft) ? null : draft) !== JSON.stringify(isWhole(area) ? null : area);

  return (
    <div className="rec-area">
      <div className="rec-area-view" style={{ aspectRatio: `${sw} / ${sh}` }}>
        <canvas ref={canvas} className="rec-area-canvas" style={{ visibility: frame ? "visible" : "hidden" }} />
        {!frame && <div className="rec-area-blank" />}
        <CropBox value={draft} onChange={setDraft} ratio={ratio} videoAr={ar} editing label={isWhole(draft) ? "Whole screen" : `${pw} × ${ph}`} />
        {camera && <CameraBox s={camera.s} set={camera.set} area={area ?? WHOLE} tools={camTools} />}
        {paused && (
          <div className="rec-area-paused">
            {paused.startsWith("game")
              ? `Preview paused while ${paused.slice(5) || "a game"} is running, so it doesn't cost FPS. It comes back 10 minutes after you leave the game.`
              : "Couldn't show the screen right now."}
          </div>
        )}
      </div>
      {camera && <div className="row rec-area-tools cam-tools" ref={setCamTools} />}
      <div className="row rec-area-tools">
        <span className="transport-pill crop-tools" role="group" aria-label="Area shape">
          {SHAPES.map(([name, r]) => (
            <button
              key={name}
              className={`btn pill ${ratio === r ? "on" : ""}`}
              aria-pressed={ratio === r}
              onClick={() => {
                setRatio(r);
                if (r) setDraft(fitRatio(r, ar));
              }}
            >
              {name}
            </button>
          ))}
        </span>
        <span style={{ flex: 1 }} />
        <button
          className="btn"
          disabled={isWhole(draft) && isWhole(area)}
          onClick={() => {
            setDraft(WHOLE);
            setRatio(null);
            onSave(null);
          }}
        >
          Whole screen
        </button>
        <button className="btn primary" disabled={!changed} onClick={() => onSave(isWhole(draft) ? null : draft)}>
          Use this area
        </button>
      </div>
    </div>
  );
}
