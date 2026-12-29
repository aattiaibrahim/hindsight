import { GameIcon } from "./GameIcon";
import { CSSProperties, useLayoutEffect, useRef, useState } from "react";
import { ClipFile, ClipSize, clipSizeOf, fmtSize } from "./api";
import { useThumb } from "./hooks";
import { CARD_GAP } from "./Library";
import { isMarked } from "./spoiler";
import { titleOf } from "./titles";

/** What the clip lists' cards have to share, out of the page's width: its padding, and the date rail. */
const AROUND = 98;
const CARDS = 6;

/** Your newest clips (never a spoiler) as big as the clip lists show them at this size. */
export function ClipSizePreview({ size, clips }: { size: ClipSize; clips: ClipFile[] | null }) {
  const row = useRef<HTMLDivElement>(null);
  const [page, setPage] = useState(0);
  useLayoutEffect(() => {
    const main = row.current?.closest("main");
    if (!main) return;
    const read = () => setPage(main.clientWidth);
    read();
    const ro = new ResizeObserver(read);
    ro.observe(main);
    return () => ro.disconnect();
  }, []);
  // As the lists' grid works it out: as many as fit, sharing what's left over.
  const { min } = clipSizeOf(size);
  const width = Math.max(min, page - AROUND);
  const cols = Math.max(1, Math.floor((width + CARD_GAP) / (min + CARD_GAP)));
  const card = (width - CARD_GAP * (cols - 1)) / cols;
  const shown = (clips ?? []).filter((c) => !isMarked(c.path)).slice(0, CARDS);
  return (
    <div className="size-preview" ref={row} style={{ "--card": `${card}px`, gap: CARD_GAP } as CSSProperties} aria-hidden="true">
      {Array.from({ length: CARDS }, (_, i) => <Sample key={i} clip={shown[i]} />)}
    </div>
  );
}

function Sample({ clip }: { clip?: ClipFile }) {
  const src = useThumb(clip?.path ?? "", clip?.modified);
  return (
    <div className="size-sample">
      <span className="size-pic">{src && <img src={src} alt="" draggable={false} />}</span>
      <span className="card-under">
        <span className="card-title">{clip ? titleOf(clip.path) || clip.name : "Clip"}</span>
        <span className="card-meta">{clip?.folder && <GameIcon name={clip.folder} size={14} />}{clip ? `${clip.folder ? `${clip.folder} · ` : ""}${fmtSize(clip.size)}` : "Game"}</span>
      </span>
    </div>
  );
}
