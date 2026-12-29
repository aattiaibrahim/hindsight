import { GameIcon } from "./GameIcon";
import { useMemo, useRef, useState } from "react";
import { ClipFile, fmtSize, Settings } from "./api";
import { clipTail as tail } from "./dupes";
import { useThumb } from "./hooks";
import { Icon } from "./icons";
import { titleOf, useTitles } from "./titles";

function when(ms: number) {
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

function KeptRow({ clip, why, onOpen, action, onAction }: { clip: ClipFile; why: string; onOpen: () => void; action: string; onAction: () => void }) {
  const thumb = useThumb(clip.path, clip.modified);
  return (
    <div className="clean-row" data-path={clip.path}>
      <button className="clean-thumb" onClick={onOpen} title="Open in Studio">
        {thumb && <img src={thumb} alt="" loading="lazy" />}
      </button>
      <div className="clean-main">
        <div className="card-title">{titleOf(clip.path) || clip.name}</div>
        <div className="card-meta">
          <GameIcon name={clip.folder} size={14} />
          {why} · {clip.folder} · {when(clip.modified)}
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

/**
 * Kept clips, folded at the bottom of Cleanup: the ones you chose to leave as they are
 * ("Keep whole" on To trim, Keep in Cleanup, Keep both on duplicates). They stay off
 * those lists, also through a new cleanup check, until sent back from here.
 */
export function KeptSection({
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
  useTitles();
  const [open, setOpen] = useState(false);
  const { keepWhole, cleanupKept, dupesKept } = settings;
  const { whole, cleanup, both } = useMemo(() => {
    const all = [...(clips ?? [])].sort((a, b) => b.modified - a.modified);
    const keep = new Set((keepWhole ?? []).map(tail));
    const sets = (dupesKept ?? []).map((paths) => {
      const tails = new Set(paths.map(tail));
      return { paths, clips: all.filter((c) => tails.has(tail(c.path))) };
    });
    return {
      whole: all.filter((c) => keep.has(tail(c.path))),
      cleanup: all.filter((c) => cleanupKept?.[c.path] === c.size),
      both: sets.filter((s) => s.clips.length > 1),
    };
  }, [clips, keepWhole, cleanupKept, dupesKept]);
  // Undo works on the lists as they are by then.
  const now = useRef(settings);
  now.current = settings;

  const backToTrim = (c: ClipFile) => {
    const mine = (keepWhole ?? []).filter((p) => tail(p) === tail(c.path));
    update({ keepWhole: (keepWhole ?? []).filter((p) => tail(p) !== tail(c.path)) });
    onToast("Back on To trim", false, c.name, { label: "Undo", run: () => update({ keepWhole: [...(now.current.keepWhole ?? []), ...mine] }) });
  };
  const backToCleanup = (c: ClipFile) => {
    const next = { ...(cleanupKept ?? {}) };
    delete next[c.path];
    update({ cleanupKept: next });
    onToast("Back in Cleanup", false, c.name, { label: "Undo", run: () => update({ cleanupKept: { ...(now.current.cleanupKept ?? {}), [c.path]: c.size } }) });
  };
  const backToDupes = (paths: string[], c: ClipFile) => {
    const same = (s: string[]) => s.join("\n") === paths.join("\n");
    update({ dupesKept: (dupesKept ?? []).filter((s) => !same(s)) });
    onToast("Back in Cleanup", false, c.name, { label: "Undo", run: () => update({ dupesKept: [...(now.current.dupesKept ?? []).filter((s) => !same(s)), paths] }) });
  };

  const count = whole.length + cleanup.length + both.length;
  if (!count) return null;
  return (
    <section className="dupes kept-fold">
      <div className="dupe-groups">
        <button className="dupe-group-head" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
          <Icon name="chevron" size={16} className={`dupe-chev ${open ? "open" : ""}`} />
          <span>Kept clips</span>
          <span className="muted">You chose to leave these as they are</span>
          <span className="dupe-size">{count}</span>
        </button>
      </div>
      {open && (
        <div className="clean-list">
          {both.map((s) => (
            <KeptRow
              key={"b" + s.paths.join("\n")}
              clip={s.clips[0]}
              why={s.clips.length > 2 ? `All ${s.clips.length} kept` : `Kept with ${s.clips[1].name}`}
              onOpen={() => onOpen(s.clips[0].path)}
              action="Back to Cleanup"
              onAction={() => backToDupes(s.paths, s.clips[0])}
            />
          ))}
          {cleanup.map((c) => (
            <KeptRow key={"c" + c.path} clip={c} why="Kept in Cleanup" onOpen={() => onOpen(c.path)} action="Back to Cleanup" onAction={() => backToCleanup(c)} />
          ))}
          {whole.map((c) => (
            <KeptRow key={"w" + c.path} clip={c} why="Kept whole" onOpen={() => onOpen(c.path)} action="Back to To trim" onAction={() => backToTrim(c)} />
          ))}
        </div>
      )}
    </section>
  );
}
