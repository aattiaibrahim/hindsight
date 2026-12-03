import { useMemo } from "react";
import { ClipFile, fmtSize, Settings } from "./api";
import { useThumb } from "./hooks";

/** "<game folder>\<file>", lower case: how To trim's "Keep whole" list is matched (it survives freeing a clip to the NAS). */
const tail = (p: string) => p.replace(/\//g, "\\").toLowerCase().split("\\").slice(-2).join("\\");

function when(ms: number) {
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

function KeptRow({ clip, onOpen, action, onAction }: { clip: ClipFile; onOpen: () => void; action: string; onAction: () => void }) {
  const thumb = useThumb(clip.path, clip.modified);
  return (
    <div className="clean-row" data-path={clip.path}>
      <button className="clean-thumb" onClick={onOpen} title="Open in Studio">
        {thumb && <img src={thumb} alt="" loading="lazy" />}
      </button>
      <div className="clean-main">
        <div className="card-title">{clip.name}</div>
        <div className="card-meta">
          {clip.folder} · {when(clip.modified)}
          {clip.location === "nas" && " · on the NAS"}
        </div>
      </div>
      <div className="clean-size">{fmtSize(clip.size)}</div>
      <button className="btn small" onClick={onAction}>
        {action}
      </button>
    </div>
  );
}

/** The kept clips: in both of the lists below. For the sidebar's count. */
export function keptClips(clips: ClipFile[] | null, settings: Settings | null) {
  if (!clips || !settings) return { whole: [] as ClipFile[], cleanup: [] as ClipFile[] };
  const keep = new Set((settings.keepWhole ?? []).map(tail));
  const kept = settings.cleanupKept ?? {};
  return {
    whole: clips.filter((c) => keep.has(tail(c.path))),
    cleanup: clips.filter((c) => kept[c.path] === c.size),
  };
}

/**
 * Kept: the clips you chose to leave as they are. "Keep whole" on To trim, and Keep in
 * Cleanup. They stay off those lists (also through a new cleanup check) until sent back
 * from here.
 */
export function KeptView({
  clips,
  settings,
  update,
  onOpen,
  onToast,
}: {
  clips: ClipFile[] | null;
  settings: Settings;
  update: (p: Partial<Settings>) => void;
  onOpen: (path: string) => void;
  onToast: (text: string, err?: boolean, sub?: string, action?: { label: string; run: () => void }) => void;
}) {
  const { whole, cleanup } = useMemo(() => keptClips(clips, settings), [clips, settings]);
  const byNew = (a: ClipFile, b: ClipFile) => b.modified - a.modified;

  const backToTrim = (c: ClipFile) => {
    const before = settings.keepWhole ?? [];
    update({ keepWhole: before.filter((p) => tail(p) !== tail(c.path)) });
    onToast("Back on To trim", false, c.name, { label: "Undo", run: () => update({ keepWhole: before }) });
  };
  const backToCleanup = (c: ClipFile) => {
    const before = settings.cleanupKept ?? {};
    const next = { ...before };
    delete next[c.path];
    update({ cleanupKept: next });
    onToast("Back in Cleanup", false, c.name, { label: "Undo", run: () => update({ cleanupKept: before }) });
  };

  return (
    <div className="page kept-page">
      <div className="toolbar">
        <h1 style={{ flex: 1 }}>Kept</h1>
      </div>
      <p className="muted" style={{ margin: 0, maxWidth: 760, lineHeight: 1.5 }}>
        Clips you chose to keep as they are. They stay off To trim and Cleanup, even when you run the cleanup check again, until you send them back from here.
      </p>
      {!whole.length && !cleanup.length && <p className="muted">Nothing kept yet. "Keep whole" on To trim and Keep in Cleanup put clips here.</p>}
      {whole.length > 0 && (
        <>
          <h2 style={{ marginBottom: 0 }}>Kept whole (not trimmed) · {whole.length}</h2>
          <div className="clean-list">
            {[...whole].sort(byNew).map((c) => (
              <KeptRow key={c.path} clip={c} onOpen={() => onOpen(c.path)} action="Back to To trim" onAction={() => backToTrim(c)} />
            ))}
          </div>
        </>
      )}
      {cleanup.length > 0 && (
        <>
          <h2 style={{ marginBottom: 0 }}>Kept in Cleanup · {cleanup.length}</h2>
          <div className="clean-list">
            {[...cleanup].sort(byNew).map((c) => (
              <KeptRow key={c.path} clip={c} onOpen={() => onOpen(c.path)} action="Back to Cleanup" onAction={() => backToCleanup(c)} />
            ))}
          </div>
        </>
      )}
    </div>
  );
}
