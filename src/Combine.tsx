import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Combine as CombineIcon } from "lucide-react";
import { api, ClipFile, errText, fmtDuration } from "./api";
import { dropAt, movedTo, oldestFirst } from "./combineClips";
import { ConfirmDialog } from "./ConfirmUpdate";
import { useThumb } from "./hooks";
import { titleOf } from "./titles";

const nameOf = (c: ClipFile) => titleOf(c.path) || c.name;
const lengthOf = (c: ClipFile) => api.probe(c.path, String(c.modified)).then((p) => p.duration);

/** On a card that carries on from another clip: makes one clip of the two. Pointing at it
 *  outlines the other one and says what you'd get. */
export function CombineButton({ clip, prev, onCombine }: { clip: ClipFile; prev: ClipFile; onCombine: () => void }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [over, setOver] = useState(false);
  const [lens, setLens] = useState<number[] | null>(null);
  const [at, setAt] = useState<React.CSSProperties | null>(null);
  const before = useThumb(prev.path, prev.modified, over);
  const after = useThumb(clip.path, clip.modified, over);
  useLayoutEffect(() => {
    if (!over) return;
    const cards = [...document.querySelectorAll<HTMLElement>(".card")].filter((el) => el.dataset.path === prev.path);
    cards.forEach((el) => (el.dataset.partner = ""));
    const r = ref.current!.getBoundingClientRect();
    // Under the button, or over it in the lower half of the window.
    setAt({ left: Math.min(r.left, innerWidth - 340), ...(r.top > innerHeight / 2 ? { bottom: innerHeight - r.top + 8 } : { top: r.bottom + 8 }) });
    let alive = true;
    Promise.all([lengthOf(prev), lengthOf(clip)]).then((l) => alive && setLens(l)).catch(() => {});
    const off = () => setOver(false);
    window.addEventListener("scroll", off, true);
    return () => {
      alive = false;
      cards.forEach((el) => delete el.dataset.partner);
      window.removeEventListener("scroll", off, true);
    };
  }, [over, prev, clip]);
  const run = (e: React.SyntheticEvent) => {
    e.preventDefault();
    e.stopPropagation();
    setOver(false);
    onCombine();
  };
  return (
    <>
      <span
        ref={ref}
        className="combine-btn"
        role="button"
        tabIndex={0}
        aria-label={`Combine with ${nameOf(prev)}`}
        onClick={run}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") run(e);
        }}
        onKeyUp={(e) => e.stopPropagation()}
        onPointerEnter={() => setOver(true)}
        onPointerLeave={() => setOver(false)}
        onFocus={() => setOver(true)}
        onBlur={() => setOver(false)}
      >
        <CombineIcon size={13} strokeWidth={2} aria-hidden="true" />
        Combine
      </span>
      {over &&
        at &&
        createPortal(
          <div className="combine-tip" role="tooltip" style={at}>
            <div className="combine-split">
              {before && <img src={before} alt="" />}
              {after && <img src={after} alt="" />}
            </div>
            <b>Combine with “{nameOf(prev)}”</b>
            <span>
              This clip was saved right after it
              {lens ? `: ${fmtDuration(lens[0])} + ${fmtDuration(lens[1])} = ${fmtDuration(lens[0] + lens[1])}` : "."}
            </span>
          </div>,
          document.body,
        )}
    </>
  );
}

function Piece({ clip, secs, held, onGrab, onKey }: { clip: ClipFile; secs: number; held: boolean; onGrab: (e: React.PointerEvent<HTMLButtonElement>) => void; onKey: (e: React.KeyboardEvent) => void }) {
  const src = useThumb(clip.path, clip.modified);
  return (
    <button
      className={`combine-piece ${held ? "held" : ""}`}
      data-path={clip.path}
      style={{ flexGrow: Math.max(secs, 1) }}
      onPointerDown={onGrab}
      onKeyDown={onKey}
      aria-label={`${nameOf(clip)}, ${fmtDuration(secs)}. Left and right arrows move it.`}
    >
      {src && <img src={src} alt="" draggable={false} />}
      <span className="combine-name">{nameOf(clip)}</span>
      <span className="combine-len">{fmtDuration(secs)}</span>
    </button>
  );
}

/** Clips you selected, as one: their order (oldest first, drag to change), and what comes out. */
export function CombineDialog({ clips, onCombine, onClose }: { clips: ClipFile[]; onCombine: (paths: string[]) => void; onClose: () => void }) {
  const [order, setOrder] = useState(() => oldestFirst(clips));
  const [lens, setLens] = useState<Record<string, number>>({});
  /** Which can't go with the first; null while it's being checked */
  const [odd, setOdd] = useState<string[] | null>(null);
  const [failed, setFailed] = useState("");
  const [held, setHeld] = useState<string | null>(null);
  const strip = useRef<HTMLDivElement>(null);
  const [first] = useState(order[0]);
  useEffect(() => {
    let alive = true;
    const list = oldestFirst(clips);
    Promise.all([api.cantCombine(list.map((c) => c.path)), Promise.all(list.map(lengthOf))])
      .then(([o, l]) => {
        if (!alive) return;
        setLens(Object.fromEntries(list.map((c, i) => [c.path, l[i]])));
        setOdd(o);
      })
      .catch((e) => alive && setFailed(errText(e)));
    return () => {
      alive = false;
    };
    // The clips it was opened with.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    if (!held) return;
    const move = (e: PointerEvent) => {
      const boxes = [...strip.current!.children].map((el) => el.getBoundingClientRect());
      setOrder((o) => {
        const at = o.findIndex((c) => c.path === held);
        const to = dropAt(boxes, at, e.clientX);
        return to === at ? o : movedTo(o, at, to);
      });
    };
    const drop = () => setHeld(null);
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", drop);
    window.addEventListener("pointercancel", drop);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", drop);
      window.removeEventListener("pointercancel", drop);
    };
  }, [held]);
  const total = order.reduce((n, c) => n + (lens[c.path] ?? 0), 0);
  const names = (odd ?? []).map((p) => `“${nameOf(clips.find((c) => c.path === p)!)}”`);
  return (
    <ConfirmDialog
      title={`Combine ${clips.length} clips`}
      confirmLabel="Combine"
      disabled={!odd || odd.length > 0}
      onConfirm={() => onCombine(order.map((c) => c.path))}
      onCancel={onClose}
    >
      <p className="muted combine-how">Drag to change the order. The oldest is first.</p>
      <div className="combine-strip" ref={strip}>
        {order.map((c, i) => (
          <Piece
            key={c.path}
            clip={c}
            secs={lens[c.path] ?? 0}
            held={held === c.path}
            onGrab={(e) => {
              if (e.button === 0) setHeld(c.path);
            }}
            onKey={(e) => {
              if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
              e.preventDefault();
              setOrder(movedTo(order, i, i + (e.key === "ArrowLeft" ? -1 : 1)));
              // Moving it in the page can take the focus off it.
              const el = e.currentTarget as HTMLElement;
              requestAnimationFrame(() => el.focus());
            }}
          />
        ))}
      </div>
      {failed ? (
        <p role="alert">Couldn't read these clips: {failed}</p>
      ) : !odd ? (
        <p className="muted" role="status">
          Checking that they fit together…
        </p>
      ) : odd.length ? (
        <p role="alert">
          {names.slice(0, 3).join(", ")}
          {names.length > 3 ? ` and ${names.length - 3} more` : ""} can't be combined with “{nameOf(first)}”: they were recorded with different settings (size, frame rate, sound or file type).
        </p>
      ) : (
        <div>
          <p>One clip, {fmtDuration(total)} long, same quality</p>
          <p className="muted">
            It keeps their tags. The {clips.length} originals go to the Recycle Bin, or the NAS app's Trash for 30 days, and Undo brings them back.
          </p>
        </div>
      )}
    </ConfirmDialog>
  );
}
