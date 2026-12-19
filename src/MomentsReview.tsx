import { Fragment, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ClipFile, fmtTime } from "./api";
import { GameIcon } from "./GameIcon";
import { useThumb } from "./hooks";
import { Found, REASON_LABEL, Reason } from "./montageMoments";

/** Chip colours: the sound ones warm, your own (saves, marks) blue, voices purple. */
const TONE: Record<Reason, string> = { kill: "kill", gunfire: "warm", explosion: "warm", saved: "own", marked: "own", mic: "voice", friends: "voice", screen: "screen" };

function Row({ f, on, toggle }: { f: Found<ClipFile>; on: boolean; toggle: () => void }) {
  const thumb = useThumb(f.clip.path, f.clip.modified);
  const m = f.moment;
  const date = new Date(f.clip.modified).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  return (
    <label className={`moment-row ${on ? "" : "off"}`}>
      <input type="checkbox" checked={on} onChange={toggle} />
      <span className="moment-thumb" style={{ backgroundImage: thumb ? `url("${thumb}")` : undefined }}>
        {/* Where in the clip: the bar is the whole clip, the light part the moment. */}
        <span className="moment-where" aria-hidden="true">
          <span style={{ left: `${(m.start / f.length) * 100}%`, width: `${Math.max(3, ((m.end - m.start) / f.length) * 100)}%` }} />
        </span>
      </span>
      <span className="moment-text">
        <span className="moment-name">
          <GameIcon name={f.clip.folder} size={14} />
          {f.clip.folder} · {date}
        </span>
        <small className="muted">
          {fmtTime(m.start)} to {fmtTime(m.end)}
          {m.evidence ? ` · ${m.evidence}` : ""}
        </small>
      </span>
      <span className="moment-chips">
        {m.reasons.map((r) => (
          <span key={r} className={`moment-chip ${TONE[r]}`}>
            {REASON_LABEL[r]}
          </span>
        ))}
      </span>
    </label>
  );
}

/** What Find highlights found: tick the ones to keep, preview them, use them. */
export function MomentsReview({
  found,
  skipped = [],
  summary,
  onUse,
  onPreview,
  onClose,
}: {
  found: Found<ClipFile>[];
  /** Shown unticked under the picks (Make one for me: loud, but nothing real). */
  skipped?: Found<ClipFile>[];
  /** Replaces the heading line: how they were found, and a note. */
  summary?: { title: string; steps: string[]; note: string };
  onUse: (picked: Found<ClipFile>[]) => void;
  onPreview?: (picked: Found<ClipFile>[]) => void;
  onClose: () => void;
}) {
  const all = [...found, ...skipped];
  const [on, setOn] = useState<boolean[]>(() => all.map((_, i) => i < found.length));
  const dialog = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Escape closes only the dialog on top (the preview opens over this one).
    const key = (e: KeyboardEvent) => {
      const all = document.querySelectorAll(".modal-backdrop");
      if (e.key === "Escape" && all[all.length - 1]?.contains(dialog.current)) onClose();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onClose]);
  const picked = all.filter((_, i) => on[i]);
  const clips = new Set(found.map((f) => f.clip.path)).size;
  const secs = picked.reduce((n, f) => n + f.moment.end - f.moment.start, 0);
  return createPortal(
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={dialog} className="modal moments-review" role="dialog" aria-modal="true" aria-labelledby="moments-title">
        <div className="moments-head">
          <h2 id="moments-title">
            {summary?.title ?? `${found.length} moment${found.length === 1 ? "" : "s"} in ${clips} clip${clips === 1 ? "" : "s"}`}
          </h2>
          <span className="muted">Tick the ones to keep</span>
        </div>
        {summary && (
          <div className="moments-steps">
            {summary.steps.map((s) => (
              <span key={s}>{s}</span>
            ))}
          </div>
        )}
        <div className="moments-list">
          {all.map((f, i) => (
            <Fragment key={`${f.clip.path}#${f.moment.start}`}>
              {i === found.length && <div className="moments-sub muted">Skipped: loud, but no kill, save or mark</div>}
              <Row f={f} on={on[i]} toggle={() => setOn((o) => o.map((v, j) => (j === i ? !v : v)))} />
            </Fragment>
          ))}
        </div>
        {summary?.note && <div className="moments-note">{summary.note}</div>}
        <div className="row moments-actions">
          <small className="muted">{fmtTime(secs)} in all. Your montage is unchanged until you use them.</small>
          <button className="btn" onClick={onClose}>
            Cancel
          </button>
          {onPreview && (
            <button className="btn" disabled={!picked.length} onClick={() => onPreview(picked)}>
              Preview
            </button>
          )}
          <button className="btn primary" disabled={!picked.length} onClick={() => onUse(picked)} autoFocus>
            Use {picked.length} moment{picked.length === 1 ? "" : "s"}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
