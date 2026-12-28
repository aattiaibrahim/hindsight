import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { asked, checksTotal, startChecks, stopChecks, useChecks } from "./checks";
import { dupeKey, keptTogether, lastDupes, lookForDupes, useDupesVersion } from "./dupes";
import { ClipPair } from "./ClipPair";
import { KeptSection } from "./Kept";
import { Overlaps } from "./Overlaps";
import { overlapPairs } from "./overlapPairs";
import { tagIdsOf, tagKey } from "./tags";
import { api, ChecksState, ClipFile, errText, fmtSize, Settings, DupeSet, GameSuggestion, forDesktop } from "./api";
import { GameIcon } from "./GameIcon";
import { ConfirmDialog } from "./ConfirmUpdate";
import { useThumb } from "./hooks";
import { Icon } from "./icons";
import { ProgressBar, useCountProgress, useEditProgress } from "./Progress";

const PAGE = 40;
/** Sizes to look for, in MB, biggest first; 0 is every clip. */
const SIZES = [500, 250, 100, 50, 0];
const NONE: string[][] = [];

function when(ms: number) {
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

function Row({
  clip,
  onOpen,
  onKeep,
  onShrink,
  onDelete,
  onFree,
}: {
  clip: ClipFile;
  onOpen: () => void;
  onKeep: () => Promise<void>;
  onShrink: () => Promise<void>;
  onDelete: () => Promise<boolean>;
  /** Remove this PC's copy (only for clips that are also on the NAS) */
  onFree: () => Promise<void>;
}) {
  const [ask, setAsk] = useState<"shrink" | "free" | null>(null);
  const thumb = useThumb(clip.path, clip.modified);
  const [busy, setBusy] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const nasOnly = clip.location === "nas";
  // Shrinking re-encodes the whole clip: show how far it's got.
  const pct = useEditProgress(clip.path, !!busy && busy.startsWith("Shrinking"));
  const run = (label: string, f: () => Promise<unknown>) => async () => {
    setBusy(label);
    setErr(null);
    try {
      await f();
    } catch (e) {
      setErr(errText(e));
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="clean-row" data-path={clip.path}>
      <button className="clean-thumb" onClick={onOpen} title="Open in Studio">
        {thumb && <img src={thumb} alt="" loading="lazy" />}
      </button>
      <div className="clean-main">
        <div className="card-title">{clip.name}</div>
        <div className="card-meta">
          {clip.folder} · {when(clip.modified)}
          {clip.location === "linked" && ` · ${clip.source}`}
          {nasOnly && " · only on the NAS"}
          {clip.onNas && " · also on the NAS"}
        </div>
        {(busy || err) && (
          <small className={err ? "err-text" : "muted"}>
            {err ?? (busy?.startsWith("Shrinking") ? `Shrinking… ${pct ?? 0}%` : busy)}
          </small>
        )}
        {busy?.startsWith("Shrinking") && !err && <ProgressBar pct={pct} />}
      </div>
      <div className="clean-size">{fmtSize(clip.size)}</div>
      <div className="row" style={{ flexWrap: "nowrap" }}>
        <button className="btn small" disabled={!!busy} onClick={run("Keeping…", onKeep)} title="Hide it from Cleanup (it's under Kept clips at the bottom)">
          Keep
        </button>
        {clip.onNas ? (
          // Already safe on the NAS: free the space here instead of lowering its quality everywhere.
          <button className="btn small" disabled={!!busy} onClick={() => setAsk("free")} title="It's on the NAS: remove only this PC's copy (checked identical first)">
            Remove from this PC
          </button>
        ) : (
          <button
            className="btn small"
            disabled={!!busy || nasOnly}
            onClick={() => setAsk("shrink")}
            title={nasOnly ? "It's only on the NAS: use Cleanup in the NAS app" : "Re-encode it smaller (lower quality); asks first"}
          >
            Shrink
          </button>
        )}
        <button
          className="btn small danger"
          disabled={!!busy || nasOnly}
          onClick={run("Deleting…", onDelete)}
          title={nasOnly ? "It's only on the NAS: use Cleanup in the NAS app (it has a 30-day trash)" : "Move it to the Recycle Bin"}
        >
          Delete
        </button>
      </div>
      {ask === "shrink" && (
        <ConfirmDialog
          title={`Shrink ${clip.name}?`}
          confirmLabel="Shrink it"
          onCancel={() => setAsk(null)}
          onConfirm={() => {
            setAsk(null);
            run("Shrinking", onShrink)();
          }}
        >
          <ul className="modal-list wrap">
            <li>It's re-encoded to about 40% of its size ({fmtSize(clip.size * 0.4)}), so it will look a little worse. This can't be undone on the new file.</li>
            <li>The original goes to the Recycle Bin, so you can still get it back from there.</li>
          </ul>
        </ConfirmDialog>
      )}
      {ask === "free" && (
        <ConfirmDialog
          title={`Remove ${clip.name} from this PC?`}
          confirmLabel="Remove from this PC"
          onCancel={() => setAsk(null)}
          onConfirm={() => {
            setAsk(null);
            run("Checking the NAS copy…", onFree)();
          }}
        >
          <ul className="modal-list wrap">
            <li>Hindsight first reads the NAS copy and checks it's identical, byte for byte. If it isn't, nothing is removed.</li>
            <li>This PC's copy goes to the Recycle Bin. The NAS copy is never touched, and you can still watch it in the library.</li>
          </ul>
        </ConfirmDialog>
      )}
    </div>
  );
}

/** Where a copy lives, in words. */
function placeOf(c: ClipFile) {
  if (c.location === "nas") return "NAS";
  if (c.location === "linked") return c.source || "Other recorder";
  return c.onNas ? "Hindsight (also on the NAS)" : "Hindsight";
}

/** Which copy to keep by default: Hindsight's own, then the NAS, then the oldest name.
 *  For a remux (the same recording as MKV and MP4), the MP4: it plays everywhere.
 *  For a smaller re-encode, the original (the biggest): it's the full quality. */
function bestCopy(set: ClipFile[], kind: DupeSet["kind"] = "copy") {
  if (kind === "smaller") return [...set].sort((a, b) => b.size - a.size)[0];
  // The same clip saved under another name: the biggest is the best quality; about the
  // same size (another copy of it), Hindsight's own.
  if (kind === "lookalike") {
    const big = Math.max(...set.map((c) => c.size));
    const near = set.filter((c) => c.size >= big * 0.97);
    if (near.length === 1) return near[0];
    set = near;
  }
  const rank = (c: ClipFile) => (c.location === "local" ? 0 : c.location === "nas" ? 1 : 2);
  const mp4 = (c: ClipFile) => (kind === "remux" && /\.mp4$/i.test(c.path) ? 0 : 1);
  return [...set].sort((a, b) => mp4(a) - mp4(b) || rank(a) - rank(b) || a.path.length - b.path.length)[0];
}

const extOf = (p: string) => (p.split(".").pop() ?? "").toUpperCase();

/** The kinds of duplicate, in the order they're shown, and what's kept by default. */
const DUPE_GROUPS: { kind: DupeSet["kind"]; title: string; keeps: string }[] = [
  { kind: "remux", title: "Same recording in two formats", keeps: "keeps the MP4, which plays everywhere" },
  { kind: "smaller", title: "Next to a smaller re-encode", keeps: "keeps the original, at full quality" },
  { kind: "copy", title: "Exact copies", keeps: "keeps Hindsight's own copy" },
  { kind: "lookalike", title: "Same clip under another name", keeps: "found by its pictures, keeps the best-quality copy" },
];

type Dupe = { id: string; kind: DupeSet["kind"]; clips: ClipFile[] };

/** A copy's label: its format for a remux, original or re-encode for a smaller copy, where it lives for an exact copy. */
function copyLabel(c: ClipFile, d: Dupe) {
  if (d.kind === "remux") return extOf(c.path);
  if (d.kind === "smaller") return c.size === Math.max(...d.clips.map((x) => x.size)) ? `Original ${extOf(c.path)}` : `Re-encode ${extOf(c.path)}`;
  // Another name: which folder (or recorder) each copy is in, and its format.
  if (d.kind === "lookalike") return `${c.location === "linked" ? c.source || "Other recorder" : c.folder} · ${extOf(c.path)}`;
  return placeOf(c);
}

function DupeThumb({ clip }: { clip: ClipFile }) {
  const src = useThumb(clip.path, clip.modified);
  return <div className={`dupe-thumb ${src ? "" : "loading"}`}>{src && <img src={src} alt="" />}</div>;
}

/** The same clip saved more than once. A summary with one button removes every
 *  extra copy (the better one of each is kept); each group opens to compare the
 *  copies by their pictures and change which one is kept, and "Review one by one" walks through them side by side. Nothing
 *  is removed until that one button is pressed (and confirmed). */
function Duplicates({
  clips,
  onDelete,
  onChanged,
  onOpen,
  dupesKept,
  onKeepBoth,
  active = true,
}: {
  clips: ClipFile[];
  onDelete: (paths: string[]) => Promise<boolean>;
  onChanged: () => void;
  onOpen: (path: string) => void;
  /** Sets you keep every copy of: they're under Kept clips instead */
  dupesKept: string[][];
  onKeepBoth: (paths: string[]) => void;
  /** Cleanup is on screen (it stays loaded behind other pages, and only searches when shown) */
  active?: boolean;
}) {
  // Searched again only when the clips really changed (the list is re-read whenever
  // the window gets focus). The result is shared (dupes.ts): the sidebar's Cleanup
  // number looks in the background too, and Run cleanup check adds to it.
  const version = useDupesVersion();
  const key = useMemo(() => dupeKey(clips), [clips]);
  // The last result shows at once (no "Looking for duplicates…" flash on every visit);
  // if the clips changed since, it's checked again quietly behind it.
  const [sets, setSets] = useState<DupeSet[] | null>(() => lastDupes()?.sets ?? null);
  const [waiting, setWaiting] = useState(false);
  const progress = useCountProgress("dupes-progress", sets === null && !waiting);
  const [keep, setKeep] = useState<Record<string, string>>({});
  const [open, setOpen] = useState<Set<DupeSet["kind"]>>(new Set());
  const [review, setReview] = useState<number | null>(null);
  const byPath = useMemo(() => new Map(clips.map((c) => [c.path, c])), [clips]);
  const together = useMemo(() => keptTogether(dupesKept), [dupesKept]);
  useEffect(() => {
    if (!active) return;
    let alive = true;
    let retry = 0;
    const known = lastDupes();
    // Same clips as last time: reuse that result.
    if (known?.key === key) {
      setSets(known.sets);
      return;
    }
    // Nothing to show yet: say it's looking. Otherwise the last result stays up
    // (clips that are gone drop out of it) while it checks.
    if (!known) {
      setSets(null);
      setReview(null);
    }
    const look = () =>
      lookForDupes(key)
        .then((s) => {
          if (!alive) return;
          setWaiting(false);
          setSets(s);
        })
        .catch((e) => {
          if (!alive) return;
          // A game is running: wait, and look once it's closed.
          if (String(e) === "game") {
            setWaiting(true);
            retry = window.setTimeout(look, 15_000);
          } else setSets((cur) => cur ?? []);
        });
    look();
    return () => {
      alive = false;
      clearTimeout(retry);
    };
  }, [key, version, active]);
  if (!sets && waiting) return <div className="job-progress muted">Looking for duplicates once your game is closed (it reads every clip, so it waits).</div>;
  if (!sets) {
    const pct = progress && progress[1] > 0 ? Math.round((progress[0] / progress[1]) * 100) : null;
    return (
      <div className="job-progress muted">
        {progress && progress[1] > 0 ? `Looking for duplicates… ${progress[0]} of ${progress[1]} clips checked (${pct}%)` : "Looking for duplicates…"}
        <ProgressBar pct={pct} />
      </div>
    );
  }
  const found: Dupe[] = sets
    .filter((s) => s.kind !== "overlap")
    .map((s) => ({ id: [...s.paths].sort().join("\n"), kind: s.kind, clips: s.paths.map((p) => byPath.get(p)).filter((c): c is ClipFile => !!c) }))
    .filter((s) => s.clips.length > 1 && !together(s.clips.map((c) => c.path)));
  if (!found.length) return null;
  const kept = (d: Dupe) => keep[d.id] ?? bestCopy(d.clips, d.kind).path;
  const extras = (d: Dupe) => d.clips.filter((c) => c.path !== kept(d));
  // The suggested copy on the left, and it stays there when another is picked.
  const suggestedFirst = (d: Dupe) => {
    const best = bestCopy(d.clips, d.kind);
    return [best, ...d.clips.filter((c) => c !== best)];
  };
  const freed = (d: Dupe) => extras(d).reduce((n, c) => n + c.size, 0);
  const gone = found.flatMap((d) => extras(d).map((c) => c.path));
  const total = found.reduce((n, d) => n + freed(d), 0);
  const keepAll = (d: Dupe) => onKeepBoth(d.clips.map((c) => c.path));
  const keepAllLabel = (d: Dupe) => (d.clips.length > 2 ? "Keep all" : "Keep both");
  const toggle = <T,>(s: Set<T>, v: T) => {
    const n = new Set(s);
    if (n.has(v)) n.delete(v);
    else n.add(v);
    return n;
  };
  const removeAll = async () => {
    if (gone.length && (await onDelete(gone))) onChanged();
  };

  const summary = (
    <div className="dupe-summary">
      <div>
        <h2>Duplicates</h2>
        <div className="dupe-total">
          {found.length} clip{found.length === 1 ? "" : "s"} saved more than once · {fmtSize(total)} extra
        </div>
        <p className="muted">
          The better copy of each is kept. The others go to the Recycle Bin, or the NAS app's Trash for 30 days if they're on the NAS.
        </p>
      </div>
      <div className="row dupe-actions">
        {review === null && (
          <button className="btn" onClick={() => setReview(0)}>
            Review one by one
          </button>
        )}
        <button className="btn primary" disabled={!gone.length} onClick={removeAll}>
          Remove {gone.length} cop{gone.length === 1 ? "y" : "ies"}
        </button>
      </div>
    </div>
  );

  if (review !== null) {
    const i = Math.min(review, found.length - 1);
    const d = found[i];
    const chosen = kept(d);
    const group = DUPE_GROUPS.find((g) => g.kind === d.kind);
    const next = () => setReview(i + 1 >= found.length ? null : i + 1);
    return (
      <section className="dupes">
        {summary}
        <div className="dupe-review">
          <div className="dupe-review-head">
            <span className="muted">
              {i + 1} of {found.length} · {group?.title.toLowerCase()}
            </span>
            <div className="row">
              <button className="btn small" disabled={i === 0} onClick={() => setReview(i - 1)}>
                Back
              </button>
              {/* It leaves the list, so the next one takes its place. */}
              <button className="btn small" onClick={() => keepAll(d)}>
                {keepAllLabel(d)}
              </button>
              <button className="btn small primary" onClick={next}>
                Keep {copyLabel(byPath.get(chosen) ?? d.clips[0], d)}
              </button>
              <button className="btn small" onClick={() => setReview(null)}>
                Done
              </button>
            </div>
          </div>
          <button className="link dupe-name" data-path={chosen} title="Open in Studio" onClick={() => onOpen(chosen)}>
            {d.clips[0].name}
          </button>
          <div className="dupe-cards">
            {d.clips.map((c) => {
              const on = c.path === chosen;
              return (
                <button key={c.path} className={`dupe-card ${on ? "on" : ""}`} onClick={() => setKeep((k) => ({ ...k, [d.id]: c.path }))}>
                  <DupeThumb clip={c} />
                  <span className="dupe-card-label">
                    {copyLabel(c, d)} <small className={on ? "accent" : "muted"}>{on ? "keep" : "remove"}</small>
                  </span>
                  <small className="muted">
                    {fmtSize(c.size)} · {when(c.modified)} · {placeOf(c)}
                  </small>
                  <small className="muted dupe-path" title={c.path}>
                    {c.path}
                  </small>
                </button>
              );
            })}
          </div>
          <p className="muted small">Click a copy to keep it instead. Nothing is removed until you press Remove.</p>
        </div>
      </section>
    );
  }

  return (
    <section className="dupes">
      {summary}
      <div className="dupe-groups">
        {DUPE_GROUPS.map((g) => {
          const items = found.filter((d) => d.kind === g.kind);
          if (!items.length) return null;
          const isOpen = open.has(g.kind);
          const size = items.reduce((n, d) => n + freed(d), 0);
          return (
            <div key={g.kind} className="dupe-group">
              <button className="dupe-group-head" aria-expanded={isOpen} onClick={() => setOpen((s) => toggle(s, g.kind))}>
                <Icon name="chevron" size={16} className={`dupe-chev ${isOpen ? "open" : ""}`} />
                <span>{g.title}</span>
                <span className="muted">
                  {items.length} · {g.keeps}
                </span>
                <span className="dupe-size">{fmtSize(size)}</span>
              </button>
              {isOpen &&
                items.map((d) => (
                  <ClipPair
                    key={d.id}
                    clips={suggestedFirst(d)}
                    keep={kept(d)}
                    label={(c) => copyLabel(c, d)}
                    sizes={d.kind === "lookalike"}
                    onPick={(p) => setKeep((k) => ({ ...k, [d.id]: p }))}
                    onOpen={onOpen}
                  >
                    <span className="muted pair-frees">frees {fmtSize(freed(d))}</span>
                    <button className="btn small" onClick={() => keepAll(d)} title="Not offered again (it's under Kept clips at the bottom)">
                      {keepAllLabel(d)}
                    </button>
                  </ClipPair>
                ))}
            </div>
          );
        })}
      </div>
    </section>
  );
}

/** Full-length originals you already trimmed into a separate, shorter file (another
 *  app's "Edits", or a trim saved as a new file), checked by their pictures. Removing
 *  them keeps the cut; each can be kept instead. Nothing goes until Remove is pressed
 *  (and confirmed), and then only to the Recycle Bin or the NAS app's 30-day Trash. */
function AlreadyTrimmed({
  pairs,
  kept,
  onKeep,
  onOpen,
  onDelete,
  onChanged,
}: {
  pairs: { original: ClipFile; into: ClipFile }[];
  kept: Record<string, number>;
  onKeep: (c: ClipFile) => void;
  onOpen: (path: string) => void;
  onDelete: (paths: string[]) => Promise<boolean>;
  onChanged: () => void;
}) {
  const [open, setOpen] = useState(false);
  const list = pairs.filter((p) => kept[p.original.path] !== p.original.size);
  if (!list.length) return null;
  const total = list.reduce((n, p) => n + p.original.size, 0);
  return (
    <section className="dupes">
      <div className="dupe-summary">
        <div>
          <h2>Already trimmed</h2>
          <div className="dupe-total">
            {list.length} full-length clip{list.length === 1 ? "" : "s"} you already trimmed into a shorter copy · {fmtSize(total)}
          </div>
          <p className="muted">
            The trimmed copy is kept. The full-length originals go to the Recycle Bin, or the NAS app's Trash for 30 days if they're on the NAS.
          </p>
        </div>
        <div className="row dupe-actions">
          <button className="btn" onClick={() => setOpen((o) => !o)}>
            {open ? "Hide list" : "See the list"}
          </button>
          <button
            className="btn primary"
            onClick={async () => {
              if (await onDelete(list.map((p) => p.original.path))) onChanged();
            }}
          >
            Remove {list.length} original{list.length === 1 ? "" : "s"}
          </button>
        </div>
      </div>
      {open && (
        <div className="dupe-groups">
          {list.map((p) => (
            <ClipPair key={p.original.path} clips={[p.into, p.original]} keep={p.into.path} trim label={(c) => (c === p.into ? "Your trim" : "Full length")} onOpen={onOpen}>
              <span className="muted pair-frees">frees {fmtSize(p.original.size)}</span>
              <button className="btn small" onClick={() => onKeep(p.original)} title="Keep the full-length original too (it's under Kept clips at the bottom)">
                Keep both
              </button>
            </ClipPair>
          ))}
        </div>
      )}
    </section>
  );
}

/** Unsorted clips the game finder matched to a game: a summary with Review, which
 *  opens the same check-before-it-moves list as the notification. */
function GameSorting({ list, onReview }: { list: GameSuggestion[]; onReview: () => void }) {
  if (!list.length) return null;
  const desk = list.filter(forDesktop).length;
  const sure = list.filter((s) => s.sure).length;
  const close = list.length - sure - desk;
  const games = [...new Set(list.filter((s) => !forDesktop(s)).map((s) => s.game))];
  return (
    <section className="dupes">
      <div className="dupe-summary">
        <div>
          <h2>Sort into game folders</h2>
          <div className="dupe-total">
            {sure > 0 && `${sure} clip${sure === 1 ? "" : "s"} matched to a game`}
            {sure > 0 && close > 0 && " · "}
            {close > 0 && `${close} to check`}
            {(sure > 0 || close > 0) && desk > 0 && " · "}
            {desk > 0 && `${desk} that look like the desktop or an app, for Desktop`}
          </div>
          <div className="sort-games">
            {games.slice(0, 6).map((g) => (
              <span key={g} className="sort-game" title={g}>
                <GameIcon name={g} size={18} />
                <span>{g}</span>
              </span>
            ))}
            {games.length > 6 && <span className="muted">+{games.length - 6} more</span>}
          </div>
          <p className="muted">Found from what's on screen in unsorted clips. Nothing moves until you check them and press Move, and a move can be undone.</p>
        </div>
        <div className="row dupe-actions">
          <button className="btn primary" onClick={onReview}>
            Review
          </button>
        </div>
      </div>
    </section>
  );
}

/** How far the checks that read every clip are: running because you asked (with Stop),
 *  or what's left for when the PC isn't used. Nothing once everything's checked. */
function CheckStatus({ s }: { s: ChecksState }) {
  const total = checksTotal(s);
  const n = (x: number) => x.toLocaleString();
  if (!asked(s)) {
    const left = total ? total[1] - total[0] : 0;
    if (left <= 0) return null;
    return (
      <div className="scan-bar">
        <Icon name="search" size={16} />
        <span className="scan-text">
          {s.paused
            ? "Some clips haven't been checked yet. Hindsight waits while you play or record."
            : s.away
              ? "Checking the rest of your clips while you're not using the PC."
              : "Some clips haven't been checked yet. Hindsight does it after 5 minutes without you using the PC, or run the check now."}
        </span>
      </div>
    );
  }
  const h = s.healthAt;
  const parts = [
    s.health && (h.started && h.total ? `Damage: ${n(h.checked)} of ${n(h.total)} clips` : "Damage: starting"),
    s.trims && (s.trimsAt?.[1] ? `Already trimmed: ${n(s.trimsAt[0])} of ${n(s.trimsAt[1])}` : "Already trimmed: starting"),
    s.alike && (s.alikeAt?.[1] ? `Same or overlapping clips: ${n(s.alikeAt[0])} of ${n(s.alikeAt[1])}` : "Same or overlapping clips: starting"),
  ].filter(Boolean);
  return (
    <div className="scan-bar">
      <Icon name="search" size={16} />
      <div className="scan-text job-progress">
        <span>{s.paused ? "Waiting until you're not playing or recording" : parts.join(" · ")}</span>
        <ProgressBar pct={total ? Math.floor((total[0] / total[1]) * 100) : null} />
      </div>
      <button className="btn small" onClick={() => stopChecks().catch(() => {})} title="What's checked so far is kept. The rest is done while you're not using the PC.">
        Stop
      </button>
    </div>
  );
}

/**
 * Cleanup: the big clips (over 500 MB, or a smaller size you pick), so you can free up space. Delete (Recycle Bin), Shrink
 * (re-encode smaller, original to the Recycle Bin) or Keep (hidden from here, listed under
 * Kept, from where it can be sent back).
 */
export function Cleanup({
  clips,
  settings,
  update,
  onOpen,
  onDelete,
  onRemove,
  onToast,
  onChanged,
  sortList = [],
  onSortReview,
  alreadyTrimmed = [],
  active = true,
}: {
  /** On screen. It stays loaded while you're in Studio, so Back finds it as you left it. */
  active?: boolean;
  clips: ClipFile[] | null;
  /** Full-length originals and the shorter file each was trimmed into */
  alreadyTrimmed?: { original: ClipFile; into: ClipFile }[];
  sortList?: GameSuggestion[];
  onSortReview?: () => void;
  settings: Settings;
  update: (p: Partial<Settings>) => void;
  onOpen: (path: string) => void;
  onDelete: (paths: string[]) => Promise<boolean>;
  /** Deletes without asking, with Undo */
  onRemove: (paths: string[]) => void;
  onToast: (t: string, err?: boolean, sub?: string, action?: { label: string; run: () => void }) => void;
  onChanged: () => void;
}) {
  const kept = settings.cleanupKept ?? {};
  const all = clips ?? [];
  const total = all.reduce((n, c) => n + c.size, 0);
  const [over, setOver] = useState(SIZES[0]);
  const [most, setMost] = useState(PAGE);
  const sized = useMemo(() => (clips ?? []).filter((c) => kept[c.path] !== c.size).sort((a, b) => b.size - a.size), [clips, kept]);
  const big = sized.filter((c) => c.size > over * 1024 ** 2);
  const biggest = big.slice(0, most);
  const here = all.filter((c) => c.location !== "nas").reduce((n, c) => n + c.size, 0);
  // Undo works on the list as it is by then, not as it was when the toast came up.
  const now = useRef(settings);
  now.current = settings;
  const keepBoth = (paths: string[]) => {
    update({ dupesKept: [...(settings.dupesKept ?? []), paths] });
    onToast(paths.length > 2 ? "Keeping all of them" : "Keeping both", false, "They're under Kept clips, at the bottom of Cleanup.", {
      label: "Undo",
      run: () => update({ dupesKept: (now.current.dupesKept ?? []).filter((s) => s.join("\n") !== paths.join("\n")) }),
    });
  };
  const dupes = useDupesVersion();
  const overlaps = useMemo(
    () => overlapPairs(lastDupes()?.sets ?? [], clips ?? [], keptTogether(settings.dupesKept), alreadyTrimmed.map((p) => p.original.path)),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [clips, settings.dupesKept, alreadyTrimmed, dupes],
  );
  const joined = (made: string, from: string[]) => {
    const s = now.current;
    const tags = [...new Set(from.flatMap(tagIdsOf))];
    const title = from.map((p) => s.clipTitles?.[tagKey(p)]).find(Boolean);
    update({
      ...(tags.length ? { clipTags: { ...s.clipTags, [tagKey(made)]: tags } } : {}),
      ...(title ? { clipTitles: { ...s.clipTitles, [tagKey(made)]: title } } : {}),
    });
  };
  const checks = useChecks();
  const checking = asked(checks);
  // Where you'd scrolled to, put back when you come back (from Studio, say).
  const pageRef = useRef<HTMLDivElement>(null);
  const scrollAt = useRef(0);
  useLayoutEffect(() => {
    if (active && pageRef.current) pageRef.current.scrollTop = scrollAt.current;
  }, [active]);

  return (
    <div
      className="page cleanup-page"
      hidden={!active}
      ref={pageRef}
      onScroll={(e) => {
        if (active) scrollAt.current = e.currentTarget.scrollTop;
      }}
    >
      <div className="toolbar">
        <h1 style={{ flex: 1 }}>Cleanup</h1>
        <button
          className="btn primary"
          disabled={checking}
          onClick={() => startChecks().catch((e) => onToast("Couldn't start the check", true, errText(e)))}
          title="Check every clip now for damage, trims, duplicates and overlaps, instead of when you're not using the PC (clips you kept stay kept)"
        >
          {checking ? "Checking…" : "Run cleanup check"}
        </button>
      </div>
      <p className="muted" style={{ margin: 0, maxWidth: 760, lineHeight: 1.5 }}>
        Your clips use <strong>{fmtSize(total)}</strong>
        {here !== total && <> ({fmtSize(here)} on this PC)</>}.{" "}
        Delete sends a clip to the Recycle Bin (never for clips that are only on the NAS), Shrink re-encodes it to about 40%
        of the size after asking, Remove from this PC frees a clip that's safely on the NAS, and Keep hides it from Cleanup for good
        (it's under Kept clips at the bottom, where you can send it back). Nothing is deleted if it couldn't really go to the Recycle Bin.
      </p>
      {checks && <CheckStatus s={checks} />}
      {onSortReview && <GameSorting list={sortList} onReview={onSortReview} />}
      <AlreadyTrimmed
        pairs={alreadyTrimmed}
        kept={kept}
        onKeep={(c) => update({ cleanupKept: { ...kept, [c.path]: c.size } })}
        onOpen={onOpen}
        onDelete={onDelete}
        onChanged={onChanged}
      />
      <Duplicates clips={all} onDelete={onDelete} onChanged={onChanged} onOpen={onOpen} dupesKept={settings.dupesKept ?? NONE} onKeepBoth={keepBoth} active={active} />
      <Overlaps
        pairs={overlaps}
        onOpen={onOpen}
        onDelete={onDelete}
        onRemove={onRemove}
        onKeepBoth={keepBoth}
        onJoined={joined}
        onToast={onToast}
        onChanged={onChanged}
      />
      {sized.length > 0 && (
        <div className="clean-sizes">
          <h2>Big clips</h2>
          <div className="chips" role="group" aria-label="Show clips over this size">
            {SIZES.map((mb) => (
              <button
                key={mb}
                className={`chip ${over === mb ? "on" : ""}`}
                aria-pressed={over === mb}
                onClick={() => {
                  setOver(mb);
                  setMost(PAGE);
                }}
              >
                {mb ? `Over ${mb} MB` : "Any size"}
              </button>
            ))}
          </div>
          <span className="muted" role="status">
            {big.length ? `${big.length} clip${big.length === 1 ? "" : "s"} · ${fmtSize(big.reduce((n, c) => n + c.size, 0))}` : `No clips over ${over} MB. Pick a smaller size to see more.`}
          </span>
        </div>
      )}
      <div className="clean-list">
        {biggest.map((c) => (
          <Row
            key={c.path}
            clip={c}
            onOpen={() => onOpen(c.path)}
            onKeep={async () => update({ cleanupKept: { ...kept, [c.path]: c.size } })}
            onShrink={async () => {
              const before = c.size;
              await api.shrinkClip(c.path);
              onToast(`Shrank ${c.name} (it was ${fmtSize(before)})`);
              onChanged();
            }}
            onFree={async () => {
              await api.freeLocalCopy(c.path);
              onToast(`Removed ${c.name} from this PC`, false);
              onChanged();
            }}
            onDelete={async () => {
              const done = await onDelete([c.path]);
              if (done) onChanged();
              return done;
            }}
          />
        ))}
      </div>
      {big.length > most && (
        <button className="btn small" style={{ alignSelf: "center" }} onClick={() => setMost(most + PAGE)}>
          Show {Math.min(PAGE, big.length - most)} more
        </button>
      )}
      <KeptSection clips={clips} settings={settings} update={update} onOpen={onOpen} onToast={onToast} />
    </div>
  );
}
