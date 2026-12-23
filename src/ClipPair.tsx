import { ReactNode, useEffect, useState } from "react";
import { api, ClipFile, fmtDuration, fmtSize, Probe } from "./api";
import { useNearView, useThumbStatus } from "./hooks";
import { Play } from "lucide-react";
import { titleOf, useTitles } from "./titles";

const extOf = (p: string) => (p.split(".").pop() ?? "").toUpperCase();

/** Which facts are the best of the set, per copy: the picture's size, then frames a
 *  second, then (same picture, codec and format) the bigger file. Nothing when they're equal. */
export function betterFacts(clips: ClipFile[], info: (Probe | null | undefined)[], sizes: boolean) {
  const none = clips.map(() => ({ quality: false, size: false }));
  const p = info.filter((i): i is Probe => !!i && i.height > 0);
  if (p.length !== clips.length) return none;
  const score = p.map((i) => i.width * i.height * 1000 + Math.round(i.fps));
  const best = Math.max(...score);
  if (score.some((s) => s !== best)) return score.map((s) => ({ quality: s === best, size: false }));
  const alike = p.every((i) => i.codec === p[0].codec) && clips.every((c) => extOf(c.path) === extOf(clips[0].path));
  const big = Math.max(...clips.map((c) => c.size));
  if (!sizes || !alike || clips.every((c) => c.size >= big * 0.97)) return none;
  return clips.map((c) => ({ quality: false, size: c.size === big }));
}

function Copy({
  clip,
  info,
  better,
  stays,
  label,
  near,
  onPick,
  onOpen,
}: {
  clip: ClipFile;
  info: Probe | null | undefined;
  better: { quality: boolean; size: boolean };
  /** Undefined: nothing's removed */
  stays: boolean | undefined;
  label: string;
  near: boolean;
  /** Click to keep this copy instead; without it, the card isn't a choice */
  onPick?: () => void;
  onOpen: () => void;
}) {
  const { src, loading } = useThumbStatus(clip.path, clip.modified, near);
  const name = titleOf(clip.path) || clip.name;
  const facts = (
    <>
      <span className="pair-top">
        {stays !== undefined && <span className={`pair-badge ${stays ? "stays" : "goes"}`}>{stays ? "Keep" : "Remove"}</span>}
        <small className="muted">{label}</small>
      </span>
      <span className="pair-name">{name}</span>
      <small className="muted">
        {info && info.height > 0 && (
          <>
            <span className={better.quality ? "pair-better" : ""}>
              {info.height}p{Math.round(info.fps) || ""}
            </span>
            {" · "}
          </>
        )}
        <span className={better.size ? "pair-better" : ""}>{fmtSize(clip.size)}</span> · {extOf(clip.path)}
      </small>
      <small className="muted">{new Date(clip.modified).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" })}</small>
    </>
  );
  return (
    <div className={`pair-copy ${stays ? "on" : ""} ${onPick ? "pick" : ""}`} data-path={clip.path}>
      <button className={`pair-thumb ${!src && loading ? "loading" : ""}`} onClick={onOpen} title="Open in Studio" aria-label={`Open ${name} in Studio`}>
        {src && <img src={src} alt="" />}
        <span className="pair-play" aria-hidden="true">
          <Play size={16} fill="currentColor" strokeWidth={0} />
        </span>
        {info && info.duration > 0 && <span className="pair-len">{fmtDuration(info.duration)}</span>}
      </button>
      {onPick ? (
        <button className="pair-facts" aria-pressed={stays} onClick={onPick} title={`${clip.path}\n${stays ? "This copy stays" : "Click to keep this one instead"}`}>
          {facts}
        </button>
      ) : (
        <div className="pair-facts" title={clip.path}>
          {facts}
        </div>
      )}
    </div>
  );
}

/** Copies of a clip next to each other, with their pictures and what's different, for
 *  Cleanup's lists. Pictures and details are only read once the pair is near the screen. */
export function ClipPair({
  clips,
  keep,
  label,
  sizes = false,
  trim = false,
  onPick,
  onOpen,
  foot,
  children,
}: {
  clips: ClipFile[];
  /** The copy that stays; undefined: both do */
  keep?: string;
  label: (c: ClipFile) => string;
  /** A bigger file is a better one here (the same clip saved twice) */
  sizes?: boolean;
  /** clips = [the trim, its full-length original]: shows which part the trim is */
  trim?: boolean;
  onPick?: (path: string) => void;
  onOpen: (path: string) => void;
  /** Under the copies, on the left */
  foot?: ReactNode;
  /** Buttons on the right */
  children?: ReactNode;
}) {
  useTitles();
  const [ref, near] = useNearView<HTMLDivElement>(".cleanup-page", "500px 0px");
  const [info, setInfo] = useState<Record<string, Probe | null>>({});
  const key = clips.map((c) => `${c.path}|${c.modified}`).join("\n");
  useEffect(() => {
    if (!near) return;
    let alive = true;
    for (const c of clips)
      api
        .probe(c.path, String(c.modified))
        .catch(() => null)
        .then((p) => alive && setInfo((cur) => ({ ...cur, [c.path]: p })));
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [near, key]);
  // Where the trim starts in the original. Not known yet: the first time it's read from
  // both files (never while a game runs), so the bar can come a little later.
  const [start, setStart] = useState<number | null>(null);
  const [cut, whole] = clips;
  useEffect(() => {
    if (!near || !trim) return;
    let alive = true;
    api
      .trimStart(whole.path, cut.path)
      .then((s) => alive && setStart(s))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [near, trim, whole.path, cut.path]);
  const better = betterFacts(
    clips,
    clips.map((c) => info[c.path]),
    sizes,
  );
  const len = trim ? (info[cut.path]?.duration ?? 0) : 0;
  const full = trim ? (info[whole.path]?.duration ?? 0) : 0;
  const from = start === null ? 0 : Math.min(start, Math.max(0, full - len));
  return (
    <div ref={ref} className="pair">
      <div className="pair-copies">
        {clips.map((c, i) => (
          <Copy
            key={c.path}
            clip={c}
            info={info[c.path]}
            better={better[i]}
            stays={keep === undefined ? undefined : c.path === keep}
            label={label(c)}
            near={near}
            onPick={onPick && (() => onPick(c.path))}
            onOpen={() => onOpen(c.path)}
          />
        ))}
      </div>
      <div className="pair-foot">
        {trim && start !== null && len > 0 && full > len ? (
          <div className="pair-cut">
            <div className="pair-cut-bar" aria-hidden="true">
              <i style={{ left: `${(from / full) * 100}%`, width: `${(len / full) * 100}%` }} />
            </div>
            <small className="muted">
              Your trim is {fmtDuration(from)} to {fmtDuration(from + len)} of the original
            </small>
          </div>
        ) : (
          (foot ?? <span />)
        )}
        {children}
      </div>
    </div>
  );
}
