import { useEffect, useState } from "react";
import { CropRect, Monitor, Settings } from "./api";
import { CameraBox } from "./CameraSettings";
import { CropBox, cropPixels, fitRatio, isWhole, WHOLE } from "./CropBox";

import { useCapturePreview } from "./useCapturePreview";
import { PreviewPaused } from "./PreviewPaused";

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
  const { canvas, shape, error, paused, showAnyway, fps } = useCapturePreview(screen?.name, screen?.id);
  const off = !!error || paused !== undefined;
  const [draft, setDraft] = useState<CropRect>(area ?? WHOLE);
  const [ratio, setRatio] = useState<number | null>(null);

  // A saved change elsewhere (or a reset) shows up in the box.
  useEffect(() => setDraft(area ?? WHOLE), [area?.x, area?.y, area?.w, area?.h]); // eslint-disable-line react-hooks/exhaustive-deps

  const sw = screen?.width || 1920;
  const sh = screen?.height || 1080;
  const ar = sw / sh;
  const [pw, ph] = cropPixels(draft, sw, sh);
  const changed = JSON.stringify(isWhole(draft) ? null : draft) !== JSON.stringify(isWhole(area) ? null : area);

  return (
    <div className="rec-area">
      <div className="rec-area-top">
        <small>
          Drag the box, then press Use this area.
          {isWhole(area) ? "" : " Clips are the size of the area."}
        </small>
        {!off && fps > 0 && (
          <span className="rec-area-live">
            <i aria-hidden="true" />
            Live preview · {fps} FPS
          </span>
        )}
      </div>
      <div className="rec-area-view" style={{ aspectRatio: `${sw} / ${sh}` }}>
        <canvas ref={canvas} className="rec-area-canvas" style={{ visibility: shape && !off ? "visible" : "hidden" }} />
        {!shape && <div className="rec-area-blank" />}
        <CropBox value={draft} onChange={setDraft} ratio={ratio} videoAr={ar} editing label={isWhole(draft) ? "Whole screen" : `${pw} × ${ph}`} />
        {camera && <CameraBox s={camera.s} set={camera.set} area={area ?? WHOLE} tools={camTools} />}
        {error && <div className="rec-area-paused">{error}</div>}
        {paused !== undefined && <PreviewPaused game={paused} onShow={showAnyway} compact />}
      </div>
      {camera && <div className="row rec-area-tools cam-tools" ref={setCamTools} />}
      <div className="row rec-area-tools rec-area-bottom">
        <div className="seg" role="radiogroup" aria-label="Area shape">
          {SHAPES.map(([name, r]) => (
            <button
              key={name}
              type="button"
              role="radio"
              aria-checked={ratio === r}
              className={ratio === r ? "on" : ""}
              onClick={() => {
                setRatio(r);
                if (r) setDraft(fitRatio(r, ar));
              }}
            >
              {name}
            </button>
          ))}
        </div>
        <span style={{ flex: 1 }} />
        {/* Only there when there's something to do. */}
        {!(isWhole(draft) && isWhole(area)) && (
          <button
            className="btn"
            onClick={() => {
              setDraft(WHOLE);
              setRatio(null);
              onSave(null);
            }}
          >
            Whole screen
          </button>
        )}
        {changed && !isWhole(draft) && (
          <button className="btn primary" onClick={() => onSave(draft)}>
            Use this area
          </button>
        )}
      </div>
    </div>
  );
}
