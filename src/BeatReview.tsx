import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { fmtTime } from "./api";

/** After Make one for me with a song: the montage fitted to the beat, before it's used. */
export type BeatResult = { moments: number; length: number; joins: number; joinsOn: number; peaksOn: number; bpm: number };

export function BeatReview({ r, song, onUse, onKeep }: { r: BeatResult; song: string; onUse: () => void; onKeep: () => void }) {
  const dialog = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Escape keeps the cuts as they were (closes only the dialog on top).
    const key = (e: KeyboardEvent) => {
      const all = document.querySelectorAll(".modal-backdrop");
      if (e.key === "Escape" && all[all.length - 1]?.contains(dialog.current)) onKeep();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onKeep]);
  return createPortal(
    <div className="modal-backdrop">
      <div ref={dialog} className="modal beat-review" role="dialog" aria-modal="true" aria-labelledby="beat-review-title">
        <h2 id="beat-review-title">Your montage is ready</h2>
        <small className="muted">
          {r.moments} moment{r.moments === 1 ? "" : "s"} · {fmtTime(r.length).replace(/\.\d+$/, "")} · cut to {song}
        </small>
        <div className="beat-review-stats">
          <div>
            <small className="muted">Cuts on the beat</small>
            <strong>{r.joinsOn} of {r.joins}</strong>
          </div>
          <div>
            <small className="muted">Big moments on a beat</small>
            <strong>{r.peaksOn} of {r.moments}</strong>
          </div>
        </div>
        <small className="muted">
          The beat ({Math.round(r.bpm)} BPM) is Hindsight's guess. Listen through once, and nudge the BPM above the timeline if the cuts feel early or late.
        </small>
        <div className="row beat-review-actions">
          <button className="btn" onClick={onKeep}>
            Keep the cuts as they were
          </button>
          <button className="btn primary" onClick={onUse} autoFocus>
            Use it
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
