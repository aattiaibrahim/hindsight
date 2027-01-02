import { Select } from "./Select";
import { flashClip } from "./flash";
import { StageWave } from "./StageWave";
import { open } from "@tauri-apps/plugin-dialog";
import { useSpoiler } from "./spoiler";
import { listen } from "@tauri-apps/api/event";
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, ClipFile, ClipSize, CLIP_SIZES, clipSizeOf, codecLabel, errText, fmtDuration, fmtSize, forDesktop, GameSuggestion, Health, mediaSrc, Probe, Upload, UploadProgress, NOT_NEEDED, VIDEO_EXTENSIONS, want, Waveform, logUi } from "./api";
import { activityOf, ghost, LEAVE_MS, moving, slide, snapshot, useActivity, useJob } from "./activity";
import { flushSync } from "react-dom";
import { RETRY_MS, useAudioSaves, useNearView, useOnScreen, useSettings, useSharpThumb, useThumb, useThumbStatus } from "./hooks";
import { MoveToDialog } from "./MoveTo";
import { NewGameDialog } from "./NewGame";
import { FolderCheckDialog } from "./FolderCheck";
import { liveLink, progressText, ShareRequest, timeLeft } from "./Share";
import { Timeline } from "./Timeline";
import { DamagedStatus, damagedText } from "./Health";
import { DeletePreview } from "./DeletePreview";
import { GameIcon } from "./GameIcon";
import { GamePicker } from "./GamePicker";
import { OnThisDay } from "./OnThisDay";
import { HealReview } from "./HealReview";
import { NasBadge, nasStatus, useNasState } from "./NasProgress";
import { SlidingPill } from "./SlidingPill";
import { useStreamerBadges } from "./Streamers";
import { Icon } from "./icons";
import { LookTabs } from "./LookTabs";
import { useSmoothPct } from "./smoothPct";

/** A thumbnail fades in once its picture has loaded (not before, which looked like a pop). */
const fadeIn = (e: React.SyntheticEvent<HTMLImageElement>) => e.currentTarget.classList.add("in");
import { AudioLines, Check, Combine, Layers, Minus, Pause, Play, Plus, Scissors, Twitch, Eye, EyeOff, FileMusic, FileVideo, FolderOpen, Music, Share2, SlidersHorizontal, Tag as TagIcon, Trash2 } from "lucide-react";
import { menuPoint, openTagMenu, tagIdsOf, useTags } from "./tags";
import { ClipName } from "./ClipName";
import { CardMenu } from "./CardMenu";
import { CardVideo } from "./CardVideo";
import { titleOf, useTitles } from "./titles";
import { blockRange } from "./blockRange";
import { CombineButton, CombineDialog } from "./Combine";
import { useContinues, useFollows } from "./continues";
import { ContinuesTip } from "./ContinuesTip";

/** Where each list (all clips, damaged clips) was scrolled to, kept while you're in Studio (the page itself unmounts). */
const memories: Record<string, { scroll: number; folder: string; query: string; filters?: Filters }> = {};

type ViewMode = "gallery" | "folders" | "list";
type Sort = "new" | "old" | "big";
/** where: "" any, "pc" on this PC, "nas" on the NAS; sources: "Hindsight", "Medal"…; from/to: YYYY-MM-DD; minMb: 0 = any;
 *  streamers: only clips with someone found streaming in them */
type Filters = { where: "" | "pc" | "nas"; sources: string[]; from: string; to: string; minMb: number; tags: string[]; streamers?: boolean };
const NO_FILTERS: Filters = { where: "", sources: [], from: "", to: "", minMb: 0, tags: [], streamers: false };
/** Cards built straight away (a couple of screens), then this many more at a time. */
const FIRST_CARDS = 40;
/** Where you were before switching game, filter or sort (see keepSpot). */
type Spot = {
  day: string;
  ts: number;
  /** How far below the top of the page you can see the day (or the row) was. */
  off: number;
  rects: Map<string, DOMRect>;
  /** Copies of the cards on screen, so the ones that leave can shrink away. */
  cards: Map<string, { el: HTMLElement; r: DOMRect }>;
  at: number;
  list: boolean;
  placed: boolean;
};
const MORE_CARDS = 80;
/** Gallery: rows per block, how far past the screen blocks are built, and the sizes used to guess heights. */
const BLOCK_ROWS = 5;
export const CARD_GAP = 6;
/** Under each picture (every size): the name and details, and a wider gap to the next row (App.css .card-under, .grid.named). */
const UNDER_H = 42;
const ROW_GAP = 12;
/** Cards wider than this (screen pixels) get the sharper thumbnail: a little over the usual 480. */
const SHARP_PX = 520;
const DAY_HEAD = 32;
const PAGE_GAP = 22;

const TITLES: Record<string, string> = { totrim: "To trim", clips: "Clips", local: "Local clips", synced: "NAS clips", damaged: "Damaged clips" };

/**
 * A card's NAS badge in this view. Everything in Local clips is on this PC and everything in
 * NAS clips is on the NAS, so there a card only shows what's still on its way (not copied, copying).
 */
function badgeIn(view: string | undefined, status: ReturnType<typeof nasStatus>) {
  if (view === "local" && status === "synced") return null;
  if (view === "synced" && (status === "synced" || status === "nas-only")) return null;
  return status;
}

export const remembered = <T extends string>(k: string, d: T): T => {
  try {
    return (localStorage.getItem(`rewind.${k}`) as T) || d;
  } catch {
    return d;
  }
};
export const remember = (k: string, v: string) => {
  try {
    localStorage.setItem(`rewind.${k}`, v);
  } catch {
    /* only a convenience */
  }
};
const sourceOf = (c: ClipFile) => (c.location === "linked" ? c.source : c.location === "nas" ? "Other PCs" : "Hindsight");
const ymd = (ms: number) => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

/** A game's folder in Folders view: its newest clip as the cover, with count and size. */
function FolderTile({ name, items, onOpen }: { name: string; items: ClipFile[]; onOpen: () => void }) {
  const cover = items[0];
  const thumb = useThumb(cover.path, cover.modified);
  const bytes = items.reduce((n, c) => n + c.size, 0);
  return (
    <button className="folder-tile" onClick={onOpen} title={`Open ${name}`}>
      <div className="folder-cover">
        <div className="folder-back" />
        <div className="thumb">{thumb && <img src={thumb} alt="" loading="lazy" className="fade" onLoad={fadeIn} />}</div>
      </div>
      <div className="card-title folder-title">
        <GameIcon name={name} size={18} />
        {name}
      </div>
      <div className="card-meta">
        {items.length} clip{items.length === 1 ? "" : "s"} · {fmtSize(bytes)} · newest {dayLabel(cover.modified)}
      </div>
    </button>
  );
}

/** One clip in List view. */
function ClipRow({
  clip,
  selected,
  onClick,
  damage,
  nasOn,
  copying,
  view,
}: {
  clip: ClipFile;
  selected: boolean;
  onClick: (e: React.MouseEvent) => void;
  damage?: Health;
  nasOn: boolean;
  copying?: string | null;
  view?: string;
}) {
  const [rowRef, near] = useNearView<HTMLButtonElement>();
  useOnScreen(rowRef, ["t:" + clip.path + String(clip.modified), "p:" + clip.path + String(clip.modified)]);
  const { src: thumb, loading } = useThumbStatus(clip.path, clip.modified, near);
  const time = new Date(clip.modified).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  const act = useActivity(clip.path) ?? (copying === clip.path ? "busy" : null);
  return (
    <button ref={rowRef} className={`clip-row ${selected ? "selected" : ""} ${act ? `act-${act}` : ""}`} onClick={onClick} data-path={clip.path}>
      <div className={`clip-row-thumb ${loading ? "loading" : ""}`}>{thumb && <img src={thumb} alt="" decoding="async" className="fade" onLoad={fadeIn} />}</div>
      <div className="clip-row-main">
        <ClipName clip={clip} />
        <div className="card-meta">
          <GameIcon name={clip.folder} size={14} />
          {clip.folder} · {time}
          {damage && (damage.state === "damaged" || damage.state === "unreadable") && <span className="src-tag bad with-icon"><Icon name="warn" size={12} />Damaged</span>}
          {damage?.state === "novideo" && <span className="src-tag" title="This file has sound but no picture">Sound only</span>}
          {clip.location === "linked" && <span className="src-tag">{clip.source}</span>}
          <NasBadge status={badgeIn(view, nasStatus(clip, nasOn, copying))} />
        </div>
      </div>
      <div className="clip-row-size">{fmtSize(clip.size)}</div>
    </button>
  );
}

const dayNames = new Map<string, string>();

function dayLabel(ms: number) {
  const d = new Date(ms);
  const today = new Date();
  const y = new Date();
  y.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "Today";
  if (d.toDateString() === y.toDateString()) return "Yesterday";
  // Immich-style: "Mon, Nov 3", with the year when it isn't this year.
  // Written once per day, not once per clip: Windows takes a while over each, and with
  // thousands of clips that froze the window whenever the list changed.
  const key = `${d.getFullYear()}-${d.getMonth()}-${d.getDate()} ${new Date().getFullYear()}`;
  let label = dayNames.get(key);
  if (!label) {
    label = d.toLocaleDateString(undefined, {
      weekday: "short",
      month: "short",
      day: "numeric",
      year: d.getFullYear() === today.getFullYear() ? undefined : "numeric",
    });
    dayNames.set(key, label);
  }
  return label;
}

function containerLabel(path: string) {
  const ext = path.split(".").pop()?.toUpperCase() ?? "";
  return ext === "M4V" ? "MP4" : ext;
}

function ClipCard({
  clip,
  selected,
  onClick,
  onToggle,
  onDelete,
  onToast,
  upload,
  link,
  onShare,
  onConvert,
  damage,
  deleteCount = 1,
  nasOn,
  onKeepWhole,
  onSpoiler,
  onTags,
  follows,
  onCombine,
  onCollect,
  copying,
  view,
  sharp = false,
  streamers,
  showSize,
}: {
  /** Sorted by size: say it */
  showSize?: boolean;
  /** Streamers found in its match (Settings → Streamers) */
  streamers?: string[];
  /** Big enough on screen to want the sharper thumbnail */
  sharp?: boolean;
  /** Mark or unmark it (and the rest of the selection) as a spoiler */
  onSpoiler?: (on: boolean) => void;
  /** Open the tag menu for it (and the rest of the selection) */
  onTags?: (at: { x: number; y: number }) => void;
  /** The clip this one carries on from, if it's still here */
  follows?: ClipFile;
  /** Make one clip of the two */
  onCombine?: () => void;
  /** Add it (and the rest of the selection) to a collection */
  onCollect?: () => void;
  /** Which list it's in (its NAS badge depends on it) */
  view?: string;
  /** The file the NAS sync is copying right now */
  copying?: string | null;
  /** To trim: take it off the list */
  onKeepWhole?: () => void;
  /** NAS syncing is on (clips not copied yet get a "waiting" mark) */
  nasOn: boolean;
  /** How many clips its Delete removes (all selected ones when it's part of a selection) */
  deleteCount?: number;
  upload?: UploadProgress;
  /** Its newest link that still works */
  link: Upload | null;
  /** With true, only its sound */
  onShare: (sound?: boolean) => void;
  /** Save a copy as an MP3 (its sound), or as an MP4 (asks which kind) */
  onConvert?: (to: "mp3" | "mp4", codec: string) => void;
  damage?: Health;
  clip: ClipFile;
  selected: boolean;
  onClick: (e: React.MouseEvent) => void;
  onToggle: (e: React.MouseEvent) => void;
  onDelete: () => void;
  onToast: (t: string, err?: boolean) => void;
}) {
  // Only clips near the screen ask the drive for anything: with hundreds of
  // clips (or a slow hard drive) the ones you're looking at come first.
  const [cardRef, near] = useNearView<HTMLButtonElement>();
  useOnScreen(cardRef, ["t:" + clip.path + String(clip.modified), "p:" + clip.path + String(clip.modified)]);
  const { src: thumb, loading } = useThumbStatus(clip.path, clip.modified, near);
  const [info, setInfo] = useState<Probe | null>(null);
  useEffect(() => {
    if (!near) return;
    let alive = true;
    const k = "p:" + clip.path + String(clip.modified);
    want(k, 1);
    let retry = 0;
    // Same as thumbnails (hooks.ts useThumb): asked again while the card is still here.
    const load = (tries: number) =>
      api
        .probe(clip.path, String(clip.modified), false, true)
        .then((p) => alive && setInfo(p))
        .catch((e) => {
          if (!alive) return;
          if (String(e).includes(NOT_NEEDED)) retry = window.setTimeout(() => load(tries), 50);
          else if (tries < RETRY_MS.length) retry = window.setTimeout(() => load(tries + 1), RETRY_MS[tries]);
        });
    load(0);
    return () => {
      alive = false;
      clearTimeout(retry);
      want(k, -1);
    };
  }, [near, clip.path, clip.modified]);

  const time = new Date(clip.modified).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const nasState = badgeIn(view, nasStatus(clip, nasOn, copying));
  // Being saved, moved or copied to the NAS: a shimmer. Just changed: a glow. Deleted: it leaves.
  const act = useActivity(clip.path) ?? (copying === clip.path ? "busy" : null);
  const job = useJob(clip.path);
  const jobPct = useSmoothPct(job?.pct);
  const uploadPct = useSmoothPct(upload?.stage === "uploading" && upload.total ? (upload.sent / upload.total) * 100 : null);
  // Sound but no picture: its details say there's no video stream.
  const soundOnly = !!info && info.width === 0 && info.height === 0 && info.duration > 0;
  // Marked as a spoiler: blurred (useThumbStatus) until clicked; that first click only shows it.
  const spoiler = useSpoiler(clip.path);
  // A big card: the sharper picture, laid over the usual one once it's made (no flash).
  const sharpThumb = useSharpThumb(clip.path, clip.modified, sharp && near && !!thumb && !spoiler.hidden);
  // Its tags, as coloured dots on the picture (names on hover).
  const tags = useTags().of(clip.path);
  useTitles();
  const title = titleOf(clip.path);
  // Saved soon after another clip: only what's new, so say which one it follows.
  const continues = useContinues()(clip.path);
  // The hover buttons are only built once the card is
  // pointed at or focused: a fast scroll builds dozens of cards a second, and these parts
  // (hidden until hover) were a third of the work of drawing each one.
  const [live, setLive] = useState(false);
  const wake = live ? undefined : () => setLive(true);
  // The mouse rests on it: it plays in its picture (CardVideo), unless a game is in front
  // or that's turned off. A short wait, so sweeping across the clips doesn't start them all.
  const [playing, setPlaying] = useState(false);
  const rest = useRef(0);
  const still = () => {
    clearTimeout(rest.current);
    rest.current = 0;
    setPlaying(false);
  };
  useEffect(() => () => clearTimeout(rest.current), []);

  return (
    <button
      ref={cardRef}
      onPointerEnter={(e) => {
        wake?.();
        if (e.pointerType !== "mouse") return;
        clearTimeout(rest.current);
        const mine = (rest.current = window.setTimeout(() => {
          void api.hoverPlay().then((ok) => ok && rest.current === mine && setPlaying(true)).catch(() => {});
        }, 250));
      }}
      onPointerLeave={() => {
        still();
        // A spoiler shown by a click hides again once the pointer leaves it.
        if (spoiler.marked) spoiler.hide();
      }}
      onFocus={wake}
      className={`card ${selected ? "selected" : ""} ${act ? `act-${act}` : ""} ${spoiler.hidden ? "spoiler-hidden" : ""}`}
      aria-busy={act === "busy" || undefined}
      onClick={(e) => {
        if (spoiler.hidden && !e.ctrlKey && !e.metaKey && !e.shiftKey) spoiler.reveal();
        else {
          // Opening in Studio (not just selecting): it plays there.
          if (!e.ctrlKey && !e.metaKey && !e.shiftKey) still();
          onClick(e);
        }
      }}
      data-path={clip.path}
    >
      <div className={`thumb ${nasState ? "has-nas" : ""} ${loading && !soundOnly ? "loading" : ""} ${soundOnly ? "sound-only" : ""}`}>
        {thumb && <img src={thumb} alt="" decoding="async" className="fade" onLoad={fadeIn} />}
        {thumb && sharpThumb && !spoiler.hidden && <img src={sharpThumb} alt="" decoding="async" className="fade sharp" onLoad={fadeIn} />}
        {playing && thumb && !spoiler.hidden && !soundOnly && <CardVideo src={mediaSrc(clip.path, clip.modified) ?? ""} onStop={still} />}
        {/* A file with sound but no picture (an audio recording): nothing to show, so say so. */}
        {soundOnly && !thumb && (
          <span className="sound-only-art" aria-hidden="true">
            <AudioLines size={34} strokeWidth={1.5} />
          </span>
        )}
        <span
          className={`check ${selected ? "on" : ""}`}
          role="checkbox"
          aria-checked={selected}
          aria-label={`Select ${clip.name}`}
          tabIndex={0}
          onClick={(e) => {
            e.stopPropagation();
            onToggle(e);
          }}
        >
          {selected && <Icon name="check" size={15} strokeWidth={2.5} />}
        </span>
        {info && <span className="badge br">{fmtDuration(info.duration)}</span>}
        {!!info?.joins?.length && !spoiler.hidden && !spoiler.marked && (
          <span className="badge tl clips-tag" title="Combined from several clips">
            {info.joins.length + 1} clips
          </span>
        )}
        {!!streamers?.length && !spoiler.hidden && !spoiler.marked && (
          <span className="badge streamer-at streamer-badge" title={`Streamer${streamers.length === 1 ? "" : "s"} in this match: ${streamers.join(", ")}. Open the clip to see their view.`}>
            <Twitch size={11} aria-hidden="true" />
            {streamers.length === 1 ? streamers[0] : `${streamers.length} streamers`}
          </span>
        )}
        {spoiler.hidden ? (
          <span className="spoiler-cover" aria-label="Spoiler: click to show it">
            <EyeOff size={20} strokeWidth={2} aria-hidden="true" />
            <b>Spoiler</b>
            <span>Click to show</span>
          </span>
        ) : (
          spoiler.marked && (
            <span className="badge tl spoiler-tag" title="Marked as a spoiler">
              Spoiler
            </span>
          )
        )}
        {tags.length > 0 && !spoiler.hidden && (
          <span className="tag-dots" title={tags.map((t) => t.name).join(", ")} aria-label={`Tags: ${tags.map((t) => t.name).join(", ")}`}>
            {tags.map((t) => (
              <span key={t.id} style={{ background: t.color }} />
            ))}
          </span>
        )}
        {live && (
        <CardMenu
          of={title || clip.name}
          actions={[
            {
              key: "explorer",
              name: "Show in Explorer",
              label: "Show in Explorer",
              icon: <FolderOpen size={15} strokeWidth={2} aria-hidden="true" />,
              run: () => void api.reveal(clip.path).catch((err) => onToast(errText(err), true)),
            },
            {
              key: "share",
              name: "Share",
              label: "Share: upload and copy a link that plays inside Discord",
              icon: <Share2 size={15} strokeWidth={2} aria-hidden="true" />,
              run: () => onShare(),
            },
            ...(info?.audioTracks === 0
              ? []
              : [
                  {
                    key: "sound" as const,
                    name: "Share sound only",
                    label: "Share sound only: upload an MP3 without the video, and copy its link",
                    icon: <Music size={15} strokeWidth={2} aria-hidden="true" />,
                    run: () => onShare(true),
                  },
                ]),
            ...(onConvert && info?.audioTracks !== 0
              ? [
                  {
                    key: "mp3" as const,
                    name: "Save as MP3",
                    label: "Save as MP3: just its sound, as a new file next to it",
                    icon: <FileMusic size={15} strokeWidth={2} aria-hidden="true" />,
                    run: () => onConvert("mp3", ""),
                  },
                ]
              : []),
            // Not for one that's already an MP4 that plays everywhere, or has no picture.
            ...(onConvert && !soundOnly && !(info?.codec === "h264" && /\.mp4$/i.test(clip.path))
              ? [
                  {
                    key: "mp4" as const,
                    name: "Save as MP4…",
                    label: "Save as MP4: asks which kind first",
                    icon: <FileVideo size={15} strokeWidth={2} aria-hidden="true" />,
                    run: () => onConvert("mp4", info ? codecLabel(info.codec) : "this video"),
                  },
                ]
              : []),
            ...(onSpoiler
              ? [
                  {
                    key: "spoiler" as const,
                    name: spoiler.marked ? "Not a spoiler" : "Mark as spoiler",
                    label: spoiler.marked ? "Not a spoiler: show it normally again" : "Spoiler: blur it everywhere until clicked, and post it to Discord as a spoiler",
                    icon: spoiler.marked ? <Eye size={15} strokeWidth={2} aria-hidden="true" /> : <EyeOff size={15} strokeWidth={2} aria-hidden="true" />,
                    run: () => onSpoiler(!spoiler.marked),
                  },
                ]
              : []),
            ...(onTags
              ? [
                  {
                    key: "tags" as const,
                    name: "Tags…",
                    label: "Tags: tag it (Aim, Good shot…) to find it again",
                    icon: <TagIcon size={15} strokeWidth={2} aria-hidden="true" />,
                    run: (e: React.MouseEvent) => onTags(menuPoint(e)),
                  },
                ]
              : []),
            ...(onCollect
              ? [
                  {
                    key: "collect" as const,
                    name: "Add to collection…",
                    label: "Add to a collection: grouped with other clips, nothing copied",
                    icon: <Layers size={15} strokeWidth={2} aria-hidden="true" />,
                    run: () => onCollect(),
                  },
                ]
              : []),
            ...(onKeepWhole
              ? [
                  {
                    key: "keep" as const,
                    name: "Keep whole",
                    label: "Keep whole: it's fine as it is, take it off this list",
                    icon: <Check size={15} strokeWidth={2.25} aria-hidden="true" />,
                    run: onKeepWhole,
                  },
                ]
              : []),
            // The NAS has no Recycle Bin, so clips only there are deleted on the NAS itself.
            ...(clip.location !== "nas"
              ? [
                  {
                    key: "delete" as const,
                    name: deleteCount > 1 ? `Delete ${deleteCount} clips` : "Delete",
                    label: deleteCount > 1 ? `Delete: move the ${deleteCount} selected clips to the Recycle Bin` : "Delete: move to the Recycle Bin",
                    icon: <Trash2 size={15} strokeWidth={2} aria-hidden="true" />,
                    danger: true,
                    run: onDelete,
                  },
                ]
              : []),
          ]}
        />
        )}
        {/* Being trimmed (or compressed…) in Studio: what, and how far, over the picture. */}
        {job && (
          <>
            <span className="card-job" title={job.label}>
              {job.label === "Combining" ? <Combine size={12} strokeWidth={2} aria-hidden="true" /> : <Icon name="totrim" size={12} />}
              {job.label}
              {jobPct != null ? ` ${jobPct}%` : "…"}
            </span>
            <span className="card-job-bar" aria-hidden="true">
              <span style={{ width: `${jobPct ?? 0}%` }} className={jobPct == null ? "unknown" : ""} />
            </span>
          </>
        )}
        {/* Status that matters at a glance stays visible; the rest is under the picture. */}
        <div className="card-tags">
          {follows && onCombine && !spoiler.hidden ? (
            <CombineButton clip={clip} prev={follows} onCombine={onCombine} />
          ) : continues && (
            <span className="src-tag continues-tag" title={`Saved soon after "${continues}": this clip starts where that one ended`}>
              Continues {continues}
            </span>
          )}
          {(damage?.state === "novideo" || soundOnly) && (
            <span className="src-tag" title="This file has sound but no picture (some recorders save a clip as audio only). Nothing to repair.">
              Sound only
            </span>
          )}
          {damage && (damage.state === "damaged" || damage.state === "unreadable") && (
            <span className="src-tag bad with-icon" title={damagedText(damage)}>
              <Icon name="warn" size={12} />
              Damaged
            </span>
          )}
          {upload && (
            <span className={`src-tag ${upload.stage === "error" ? "bad" : "ok"}`} title={upload.error ?? undefined}>
              {progressText(upload, uploadPct)}
            </span>
          )}
          {!upload && link && (
            <span className="src-tag ok with-icon" title={`Shared on ${link.host}: the link is in Studio`}>
              <Icon name="link" size={12} />
              {timeLeft(link, Date.now(), true) ? `${timeLeft(link, Date.now(), true)} left` : "Shared"}
            </span>
          )}
          {clip.location === "linked" && <span className="src-tag">{clip.source}</span>}
        </div>
        {/* Stays put on hover: at a glance, which clips are safely on the NAS. */}
        {nasState && (
          <span className="card-nas">
            <NasBadge status={nasState} />
          </span>
        )}
      </div>
      {/* Always one line each, so every row is the same height (the list's height is worked out from it).
          A clip with a title shows its file name at the end of the details. */}
      <div className="card-under">
        <div className="card-title">{title || clip.name}</div>
        <div className="card-meta" title={[clip.name, fmtSize(clip.size), info && `${codecLabel(info.codec)} ${containerLabel(clip.path)}`].filter(Boolean).join(" · ")}>
          {clip.folder && <GameIcon name={clip.folder} size={14} />}
          {clip.folder && `${clip.folder} · `}
          {time}
          {showSize && ` · ${fmtSize(clip.size)}`}
        </div>
      </div>
    </button>
  );
}

/** The MP3 card playing now: starting another, or leaving the page, stops it. */
let playingCard: { audio: HTMLAudioElement; stop: () => void } | null = null;
function stopAudioCards() {
  playingCard?.stop();
  playingCard = null;
}

/** The clip an MP3 was saved from: same folder, and its name is the clip's plus " (…)". */
function parentsOf(audio: ClipFile[], clips: ClipFile[] | null) {
  const out = new Map<string, ClipFile>();
  if (!audio.length || !clips) return out;
  const dir = (p: string) => p.slice(0, p.lastIndexOf("\\")).toLowerCase();
  const byDir = new Map<string, ClipFile[]>();
  for (const c of clips) {
    const d = dir(c.path);
    if (!byDir.has(d)) byDir.set(d, []);
    byDir.get(d)!.push(c);
  }
  for (const a of audio) {
    const name = a.name.toLowerCase();
    let best: ClipFile | null = null;
    for (const c of byDir.get(dir(a.path)) ?? []) {
      if (name.startsWith(c.name.toLowerCase() + " (") && (!best || c.name.length > best.name.length)) best = c;
    }
    if (best) out.set(a.path, best);
  }
  return out;
}

/** An MP3 saved from Studio: plays right on the card (click again to pause). */
function AudioCard({ clip, from, onDelete, onEdit, onToast }: { clip: ClipFile; from?: string; onDelete: () => void; onEdit: () => void; onToast: (t: string, err?: boolean) => void }) {
  const [cardRef, near] = useNearView<HTMLButtonElement>();
  const act = useActivity(clip.path);
  const [length, setLength] = useState<number | null>(null);
  const [wave, setWave] = useState<Waveform>();
  const [state, setState] = useState<"idle" | "playing" | "paused">("idle");
  const [pct, setPct] = useState(0);
  const audio = useRef<HTMLAudioElement | null>(null);
  useEffect(() => {
    if (!near) return;
    let alive = true;
    api
      .probe(clip.path, String(clip.modified))
      .then((p) => alive && p.duration > 0 && setLength(p.duration))
      .catch(() => {});
    api
      .clipWaveforms(clip.path)
      .then((w) => alive && setWave(w[0]))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [near, clip.path, clip.modified]);
  // Gone from the page (deleted, filtered out): stop playing.
  useEffect(
    () => () => {
      const a = audio.current;
      if (!a) return;
      a.pause();
      if (playingCard?.audio === a) playingCard = null;
    },
    [],
  );
  const toggle = () => {
    let a = audio.current;
    if (!a) {
      const src = mediaSrc(clip.path, clip.modified);
      if (!src) return onToast("The player is still starting. Try again in a moment.", true);
      a = new Audio(src);
      const el = a;
      el.ontimeupdate = () => el.duration && setPct((el.currentTime / el.duration) * 100);
      el.onended = () => {
        setState("idle");
        setPct(0);
        if (playingCard?.audio === el) playingCard = null;
      };
      el.onerror = () => {
        setState("idle");
        setPct(0);
        if (playingCard?.audio === el) playingCard = null;
        audio.current = null;
        onToast(`Couldn't play ${clip.name}.mp3`, true);
      };
      audio.current = el;
    }
    const el = a;
    if (el.paused) {
      if (playingCard && playingCard.audio !== el) playingCard.stop();
      playingCard = {
        audio: el,
        stop: () => {
          el.pause();
          setState("paused");
        },
      };
      setState("playing");
      el.play().catch(() => {
        // The error handler says why; a play() cut short by a pause says nothing.
        if (el.paused) setState(el.currentTime > 0 ? "paused" : "idle");
      });
    } else {
      el.pause();
      setState("paused");
      if (playingCard?.audio === el) playingCard = null;
    }
  };
  const time = new Date(clip.modified).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  return (
    <button
      ref={cardRef}
      className={`card audio-card ${state} ${act ? `act-${act}` : ""}`}
      aria-busy={act === "busy" || undefined}
      onClick={toggle}
      aria-label={`${state === "playing" ? "Pause" : "Play"} ${clip.name} (MP3)`}
      data-path={clip.path}
    >
      <div className={`thumb sound-only`}>
        <StageWave wave={wave} time={pct} duration={100} count={56} />
        <span className="badge tl audio-tag">MP3</span>
        <span className="audio-play" aria-hidden="true">
          {state === "playing" ? <Pause size={18} fill="currentColor" strokeWidth={0} /> : <Play size={18} fill="currentColor" strokeWidth={0} />}
        </span>
        {length != null && <span className="badge br">{fmtDuration(length)}</span>}
        <CardMenu
          of={clip.name}
          actions={[
            {
              key: "explorer",
              name: "Show in Explorer",
              label: "Show in Explorer",
              icon: <FolderOpen size={15} strokeWidth={2} aria-hidden="true" />,
              run: () => void api.reveal(clip.path).catch((err) => onToast(errText(err), true)),
            },
            {
              // Trim, split, fades and volume, saved as an MP3 (a press on the card plays it).
              key: "edit",
              name: "Edit in Studio",
              label: "Edit in Studio",
              icon: <Scissors size={15} strokeWidth={2} aria-hidden="true" />,
              run: () => {
                audio.current?.pause();
                onEdit();
              },
            },
            clip.external
              ? {
                  // An MP3 you opened from elsewhere: off the list, the file stays where it is.
                  key: "remove",
                  name: "Remove from Clips",
                  label: "Remove from Clips (the file stays where it is)",
                  icon: <Trash2 size={15} strokeWidth={2} aria-hidden="true" />,
                  run: () => {
                    audio.current?.pause();
                    api.removeExternal(clip.path).catch((err) => onToast(errText(err), true));
                  },
                }
              : {
                  key: "delete",
                  name: "Delete",
                  label: "Delete: move to the Recycle Bin",
                  icon: <Trash2 size={15} strokeWidth={2} aria-hidden="true" />,
                  danger: true,
                  run: () => {
                    audio.current?.pause();
                    onDelete();
                  },
                },
          ]}
        />
      </div>
      <div className="card-under">
        <div className="card-title">{clip.name}</div>
        <div className="card-meta">
          {time}
          {from ? ` · From ${from}` : " · Audio"}
        </div>
      </div>
    </button>
  );
}

/** "Counter-Strike 2" and "counter strike 2" are the same game. */
function gameKey(folder: string) {
  return folder.toLowerCase().replace(/[^a-z0-9]+/g, "");
}

/**
 * The clip lists. Redrawn only when something it shows changes (memo): the app
 * gets a status update every second, and redrawing 500+ cards on each one kept
 * the window busy.
 */
type CardProps = Parameters<typeof ClipCard>[0];
const CARD_FNS = ["onClick", "onToggle", "onDelete", "onToast", "onShare", "onConvert", "onKeepWhole", "onSpoiler", "onTags", "onCombine"] as const;
/** Redraws only when something it shows changed. Its handlers are compared by being there
 *  or not: StableCard hands it ones that never change and call the newest. */
const MemoCard = memo(ClipCard, (a, b) => {
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)]) as Set<keyof CardProps>) {
    if (typeof a[k] === "function" || typeof b[k] === "function") {
      if (typeof a[k] !== typeof b[k]) return false;
    } else if (a[k] !== b[k]) return false;
  }
  return true;
});
/** A clip card that isn't redrawn each time the list is (as you scroll, a big library
 *  redraws the list many times a second, and every card on screen with it). */
function StableCard(p: CardProps) {
  const latest = useRef(p);
  latest.current = p;
  const fns = useMemo(
    () =>
      Object.fromEntries(
        CARD_FNS.map((k) => [k, (...args: unknown[]) => (latest.current[k] as ((...a: unknown[]) => unknown) | undefined)?.(...args)]),
      ) as Pick<CardProps, (typeof CARD_FNS)[number]>,
    [],
  );
  const props = { ...p } as CardProps;
  for (const k of CARD_FNS) if (p[k]) (props as Record<string, unknown>)[k] = fns[k];
  return <MemoCard {...props} />;
}

export const Library = memo(LibraryView);

function LibraryView({
  clips,
  onOpen,
  onToast,
  onDelete,
  hotkey,
  uploads,
  links,
  focusPath,
  onShare,
  onConvert,
  health,
  mode = "clips",
  active = true,
  onKeepWhole,
  onSpoiler,
  onCollect,
  onCombine,
  onMoveTo,
  sortList = [],
  onSortReview,
  onReviewList,
  onSettings,
}: {
  /** Show the Settings page */
  onSettings: () => void;
  /** Open the move review with a given list (a folder check's finds) */
  onReviewList?: (list: GameSuggestion[], heading: string) => void;
  /** Move the selected clips into a folder; resolves true once moved. */
  onMoveTo?: (paths: string[], folder: string) => Promise<boolean>;
  /** The game finder's suggestions (for a folder's "N clips to sort") */
  sortList?: GameSuggestion[];
  onSortReview?: () => void;
  /** "damaged": the Damaged section (only the damaged clips); "local" / "synced": this PC's or the NAS's; "totrim": not trimmed yet. */
  mode?: "clips" | "damaged" | "local" | "synced" | "totrim";
  /** False while Studio covers it (it stays loaded, so coming back is instant) */
  active?: boolean;
  /** To trim: "Keep whole" takes clips off the list */
  onKeepWhole?: (paths: string[]) => Promise<boolean>;
  /** Mark (true) or unmark clips as spoilers */
  onSpoiler?: (paths: string[], on: boolean) => void;
  /** Add clips to a collection (opens the picker) */
  onCollect?: (paths: string[]) => void;
  /** Make one clip of these, in this order; true once made */
  onCombine?: (paths: string[]) => Promise<boolean>;
  health?: Record<string, Health>;
  onShare?: (r: ShareRequest) => void;
  /** Save a clip's sound as an MP3, or make an MP4 of it */
  onConvert?: (clip: ClipFile, to: "mp3" | "mp4", codec: string) => void;
  /** The clip last opened in Studio: scrolled back to and highlighted */
  focusPath?: string | null;
  uploads?: Record<string, UploadProgress>;
  links?: Record<string, Upload[]>;
  clips: ClipFile[] | null;
  onOpen: (path: string, list?: string[]) => void;
  onToast: (t: string, err?: boolean) => void;
  onChanged: () => void;
  /** Asks for confirmation, then deletes. Resolves true if deleted. */
  onDelete: (paths: string[]) => Promise<boolean>;
  hotkey: string;
}) {
  const memory = (memories[mode] ??= { scroll: 0, folder: "All", query: "" });
  // Clip size: one for every list (Settings → Look, or the slider in the toolbar).
  const [settings, updateSettings] = useSettings();
  const size = clipSizeOf(settings?.clipSize);
  const CARD_MIN = size.min;
  const followed = useFollows(clips);
  const [combining, setCombining] = useState<ClipFile[] | null>(null);
  // Streamers found in each Valorant clip's match (Settings → Streamers).
  const streamerBadges = useStreamerBadges(clips, !!settings?.streamers);
  // MP3s saved from Studio: cards in the Clips page's grid, next to the clip they came from.
  const audioSaves = useAudioSaves(mode === "clips");
  const audioPaths = useMemo(() => new Set(audioSaves.map((a) => a.path)), [audioSaves]);
  const parentOf = useMemo(() => parentsOf(audioSaves, clips), [audioSaves, clips]);
  // Leaving the page for Studio or another list stops an MP3 that's playing.
  useEffect(() => {
    if (!active) stopAudioCards();
  }, [active]);
  const damagedMode = mode === "damaged";
  const trimMode = mode === "totrim";
  const nas = useNasState();
  const nasOn = !!nas?.enabled;
  // Filter and search survive a trip to Studio too.
  const [folder, setFolderState] = useState(memory.folder);
  const [query, setQueryState] = useState(memory.query);
  const setFolder = (f: string) => {
    memory.folder = f;
    setFolderState(f);
  };
  const setQuery = (q: string) => {
    memory.query = q;
    setQueryState(q);
  };
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const anchor = useRef<string | null>(null);
  // Switching game, filter or sort keeps you on the date you were at (set further down,
  // where the page and its days are known; a ref so the setters above can call it).
  const spot = useRef<Spot | null>(null);
  const keepSpot = useRef<() => void>(() => {});
  const [spotNote, setSpotNote] = useState("");
  const pickGame = (f: string) => {
    keepSpot.current();
    setFolder(f);
  };
  // Gallery / Folders / List, the sort, and filters (the sort is remembered; the view starts as Gallery every time).
  const [viewMode, setViewModeState] = useState<ViewMode>("gallery");
  useEffect(() => {
    logUi(`navigation: ${mode} view rendered: ${viewMode}`);
  }, [mode, viewMode]);
  const [sort, setSortState] = useState<Sort>(() => remembered<Sort>("sort", "new"));
  const [filters, setFiltersState] = useState<Filters>(memory.filters ?? NO_FILTERS);
  const [showFilters, setShowFilters] = useState(false);
  const filterPanel = useRef<HTMLDivElement>(null);
  /** The filters unfold from the bar, and fold back into it. */
  const foldFilters = (open: boolean) => {
    const el = filterPanel.current;
    if (!el || !moving()) return null;
    const gap = parseFloat(getComputedStyle(el.parentElement!).rowGap) || 0;
    const shut = { height: "0px", paddingBlock: "0px", marginBottom: `${-gap}px`, opacity: 0, overflow: "hidden" };
    const full = { height: `${el.offsetHeight}px`, overflow: "hidden" };
    return el.animate(open ? [shut, full] : [full, shut], { duration: open ? 220 : 160, easing: "cubic-bezier(0.2, 0.7, 0.2, 1)", fill: open ? "none" : "forwards" });
  };
  useLayoutEffect(() => void (showFilters && foldFilters(true)), [showFilters]);
  const toggleFilters = () => {
    const fold = showFilters ? foldFilters(false) : null;
    if (fold) fold.onfinish = () => setShowFilters(false);
    else setShowFilters((s) => !s);
  };
  const setViewMode = (v: ViewMode) => {
    logUi(`navigation: ${mode} view clicked: ${v}`);
    setViewModeState(v);
    // A game opened from Folders belongs to that view: Gallery or List shows every clip again.
    if (v === "folders" || viewMode === "folders") setFolder("All");
  };
  const setSort = (v: Sort) => {
    keepSpot.current();
    remember("sort", v);
    setSortState(v);
  };
  const setFilters = (p: Partial<Filters>) => {
    keepSpot.current();
    const next = { ...filters, ...p };
    memory.filters = next;
    setFiltersState(next);
  };
  const activeFilters = (filters.where ? 1 : 0) + filters.sources.length + (filters.from || filters.to ? 1 : 0) + (filters.minMb ? 1 : 0) + (filters.tags?.length ?? 0) + (filters.streamers ? 1 : 0);
  // Tags: a chip each over the list; clips with any of the picked tags are shown.
  const tagState = useTags();
  const titleState = useTitles();
  // How many clips have each tag: counted when the clips or tags change (it walks the
  // whole library, so not on every redraw while you scroll).
  // (useTags() hands back a new object each redraw, so this goes by its version.)
  const hasTags = tagState.defs.length > 0;
  const tagVersion = tagState.version;
  const tagCounts = useMemo(() => {
    const n = new Map<string, number>();
    if (hasTags) for (const c of clips ?? []) for (const id of tagIdsOf(c.path)) n.set(id, (n.get(id) ?? 0) + 1);
    void tagVersion;
    return n;
  }, [clips, hasTags, tagVersion]);
  const pickedTags = (filters.tags ?? []).filter((id) => tagState.defs.some((t) => t.id === id));
  const sources = useMemo(() => {
    const m = new Map<string, number>();
    for (const c of clips ?? []) m.set(sourceOf(c), (m.get(sourceOf(c)) ?? 0) + 1);
    return [...m].sort((a, b) => b[1] - a[1]);
  }, [clips]);

  // One chip per game, even when recorders spell it differently ("VALORANT" / "Valorant").
  // Hindsight's own folder name wins as the label.
  const folders = useMemo(() => {
    const label = new Map<string, string>();
    for (const c of clips ?? []) {
      const k = gameKey(c.folder);
      if (!label.has(k) || c.location === "local") label.set(k, c.folder);
    }
    const names = [...label.values()];
    return ["All", ...names.sort((a, b) => (a === "Imported" ? 1 : b === "Imported" ? -1 : a.localeCompare(b)))];
  }, [clips]);

  /** Search and filters (not the game chip: Folders view groups by game itself). */
  // A clip that leaves this list (saved over in To trim, moved out of Edits, synced
  // away…) stays drawn for a moment as a "ghost" that shrinks and fades, then the rest
  // slide into its place, instead of everything jumping at once. Only for a few at a
  // time: switching folders, searching or filtering doesn't go through here.
  const [ghosts, setGhosts] = useState<{ c: ClipFile; at: number }[]>([]);
  const prevClips = useRef<ClipFile[] | null>(null);
  useLayoutEffect(() => {
    const prev = prevClips.current;
    prevClips.current = clips;
    if (!clips) return;
    const now = new Set(clips.map((c) => c.path));
    // One that came back (an undo) isn't a ghost any more.
    setGhosts((g) => (g.some((x) => now.has(x.c.path)) ? g.filter((x) => !now.has(x.c.path)) : g));
    if (!prev || !active || !moving()) return;
    // Deleted ones animate already (App's delete); these are the others. The list can
    // change again a moment later (a setting saved, then read back): a ghost carries
    // on through that, on its own timer.
    const gone = prev.flatMap((c, at) => (!now.has(c.path) && activityOf(c.path) !== "leaving" ? [{ c, at }] : []));
    if (!gone.length || gone.length > 12) return;
    const paths = gone.map((g) => g.c.path);
    ghost(paths, true);
    setGhosts((g) => [...g, ...gone]);
    window.setTimeout(() => {
      const before = snapshot();
      flushSync(() => setGhosts((g) => g.filter((x) => !paths.includes(x.c.path))));
      slide(before);
      ghost(paths, false);
    }, LEAVE_MS);
  }, [clips]); // eslint-disable-line react-hooks/exhaustive-deps
  /** The list with any leaving clips still in their places. */
  const shownClips = useMemo(() => {
    if (!clips || !ghosts.length) return clips;
    const out = [...clips];
    for (const g of ghosts) if (!out.some((c) => c.path === g.c.path)) out.splice(Math.min(g.at, out.length), 0, g.c);
    return out;
  }, [clips, ghosts]);

  const merged = useMemo(() => {
    const q = query.trim().toLowerCase();
    const keep = (c: ClipFile) => {
      if (q && !`${titleOf(c.path)} ${c.name} ${c.folder} ${c.source}`.toLowerCase().includes(q)) return false;
      if (filters.where === "pc" && c.location === "nas") return false;
      if (filters.where === "nas" && !(c.onNas || c.location === "nas")) return false;
      if (filters.sources.length && !filters.sources.includes(sourceOf(c))) return false;
      const day = ymd(c.modified);
      if (filters.from && day < filters.from) return false;
      if (filters.to && day > filters.to) return false;
      if (filters.minMb && c.size < filters.minMb * 1_048_576) return false;
      if (filters.streamers && !streamerBadges[c.path]?.length) return false;
      if (pickedTags.length && !tagIdsOf(c.path).some((id) => pickedTags.includes(id))) return false;
      return true;
    };
    const list = (shownClips ?? []).filter(keep);
    if (sort === "old") list.reverse();
    if (sort === "big") list.sort((a, b) => b.size - a.size);
    /** The day an MP3 is shown under: its clip's, when it sits next to it. */
    const dayOf = new Map<string, number>();
    const audio = audioSaves.filter(keep);
    if (!audio.length) return { list, dayOf };
    if (sort === "big") return { list: [...list, ...audio].sort((a, b) => b.size - a.size), dayOf };
    // Each MP3 right after the clip it came from; the rest by their own date.
    const shown = new Set(list.map((c) => c.path));
    const after = new Map<string, ClipFile[]>();
    const loose: ClipFile[] = [];
    for (const a of audio) {
      const p = parentOf.get(a.path);
      if (p && shown.has(p.path)) {
        if (!after.has(p.path)) after.set(p.path, []);
        after.get(p.path)!.push(a);
        dayOf.set(a.path, p.modified);
      } else loose.push(a);
    }
    const first = sort === "old" ? (a: ClipFile, b: ClipFile) => a.modified - b.modified : (a: ClipFile, b: ClipFile) => b.modified - a.modified;
    loose.sort(first);
    const out: ClipFile[] = [];
    let i = 0;
    for (const c of list) {
      while (i < loose.length && first(loose[i], c) < 0) out.push(loose[i++]);
      out.push(c);
      const mine = after.get(c.path);
      if (mine) out.push(...mine.sort((a, b) => a.name.localeCompare(b.name)));
    }
    out.push(...loose.slice(i));
    return { list: out, dayOf };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shownClips, query, filters, sort, tagState.version, titleState.version, audioSaves, parentOf, streamerBadges]);
  const matching = merged.list;

  const groups = useMemo(() => {
    const want = gameKey(folder);
    const list = matching.filter((c) => folder === "All" || gameKey(c.folder) === want);
    if (sort === "big") return list.length ? [{ day: "Biggest first", ts: 0, items: list }] : [];
    const out: { day: string; ts: number; items: ClipFile[] }[] = [];
    for (const c of list) {
      const at = merged.dayOf.get(c.path) ?? c.modified;
      const day = dayLabel(at);
      if (out[out.length - 1]?.day !== day) out.push({ day, ts: at, items: [] });
      out[out.length - 1].items.push(c);
    }
    return out;
  }, [matching, folder, sort, merged.dayOf]);

  // List view: build the first rows straight away and the rest in small
  // batches, so it shows at once even with hundreds of clips. (The gallery is
  // built only near the screen, below.)
  const total = useMemo(() => groups.reduce((n, g) => n + g.items.length, 0), [groups]);
  /** The day to land on after a switch: the same date, or the nearest one that has clips. */
  const spotGroup = (s: Spot) => {
    const same = groups.find((g) => g.day === s.day);
    if (same || !groups.length) return same;
    return groups.reduce((a, b) => (Math.abs(b.ts - s.ts) < Math.abs(a.ts - s.ts) ? b : a));
  };
  const [limit, setLimit] = useState(() => (memory.scroll > 0 ? Infinity : FIRST_CARDS));
  const listKey = `${folder}|${query}|${sort}|${viewMode}|${JSON.stringify(filters)}`;
  const lastKey = useRef(listKey);
  useEffect(() => {
    if (lastKey.current === listKey) return;
    lastKey.current = listKey;
    const s = spot.current;
    if (s) {
      const g = spotGroup(s);
      let before = 0;
      for (const x of groups) {
        if (x === g) break;
        before += x.items.length;
      }
      setLimit(g ? before + FIRST_CARDS : FIRST_CARDS);
    } else setLimit(FIRST_CARDS);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [listKey]);
  useEffect(() => {
    if (limit >= total) return;
    const t = window.setTimeout(() => setLimit((l) => l + MORE_CARDS), 0);
    return () => window.clearTimeout(t);
  }, [limit, total]);
  /** The days built so far: each with its whole group (for counts and "Select day") and the cards built. */
  const shownGroups = useMemo(() => {
    let left = limit;
    const out: { g: (typeof groups)[number]; items: ClipFile[] }[] = [];
    for (const g of groups) {
      if (left <= 0) break;
      const items = g.items.length <= left ? g.items : g.items.slice(0, left);
      left -= items.length;
      out.push({ g, items });
    }
    return out;
  }, [groups, limit]);

  // Gallery: only the days near the screen are built. The others are empty
  // placeholders of the right height, so the scrollbar, the date timeline and
  // coming back to a spot halfway down all still work, but leaving and
  // returning to the list (or switching lists) never builds 500+ cards at once.
  // Big days (and "Biggest first") are cut into blocks of BLOCK cards.
  const scroller = useRef<HTMLDivElement>(null);
  const daysTop = useRef<HTMLDivElement>(null);
  const [gridWidth, setGridWidth] = useState(0);
  const measured = useRef(new Map<string, number>());
  const [measureTick, setMeasureTick] = useState(0);
  // How many cards fit in a row: blocks hold whole rows, so a cut never leaves a short row.
  const cols = Math.max(1, Math.floor(((gridWidth || 1200) + CARD_GAP) / (CARD_MIN + CARD_GAP)));
  // A card wider on screen than the usual 480 px thumbnail fills sharply (allowing
  // for Windows' display scaling) gets the sharper one too.
  const sharp = !!gridWidth && ((gridWidth - CARD_GAP * (cols - 1)) / cols) * (window.devicePixelRatio || 1) > SHARP_PX;
  const blocks = useMemo(() => {
    const size = cols * BLOCK_ROWS;
    const out: { key: string; g: (typeof groups)[number]; items: ClipFile[]; first: boolean }[] = [];
    for (const g of groups) {
      for (let i = 0; i < g.items.length; i += size) {
        out.push({ key: `${g.day}#${size}#${i / size}`, g, items: g.items.slice(i, i + size), first: i === 0 });
      }
    }
    return out;
  }, [groups, cols]);
  /** Each block's top and height, from its measured height or an estimate from the grid's width. */
  const layout = useMemo(() => {
    const W = gridWidth || 1200;
    const cardH = ((W - CARD_GAP * (cols - 1)) / cols) * (9 / 16) + UNDER_H;
    let y = 0;
    return blocks.map((b, i) => {
      const rows = Math.ceil(b.items.length / cols);
      const guess = (b.first ? DAY_HEAD : 0) + rows * cardH + (rows - 1) * ROW_GAP;
      const h = measured.current.get(`${b.key}|${b.items.length}|${Math.round(W)}`) ?? guess;
      // The rest of a day sits a row gap below; the next day a page gap.
      if (i > 0) y += b.first ? PAGE_GAP : ROW_GAP;
      const top = y;
      y += h;
      return { top, h };
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [blocks, gridWidth, cols, measureTick]);
  /** Which blocks are built: those within a couple of screens of where you are (blockRange.ts). */
  const [range, setRange] = useState<readonly [number, number]>(() => [0, 0]);
  const updateRange = useCallback(() => {
    const sc = scroller.current;
    const top = sc && sc.clientHeight ? sc.scrollTop : memory.scroll;
    const start = daysTop.current && sc ? daysTop.current.getBoundingClientRect().top - sc.getBoundingClientRect().top + sc.scrollTop : 400;
    setRange((was) => blockRange(layout, top - start, sc?.clientHeight || 900, was));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [layout]);
  useLayoutEffect(() => updateRange(), [updateRange]);
  // The grid's width sets how many cards fit in a row.
  // It runs after every redraw but only starts watching when the grid itself is new (it
  // comes and goes with the view): setting up and reading it each time, many times a
  // second while scrolling, measured the whole page each time.
  const watchedGrid = useRef<{ el: HTMLDivElement; ro: ResizeObserver } | null>(null);
  useEffect(() => {
    const el = daysTop.current;
    if (watchedGrid.current?.el === el) return;
    watchedGrid.current?.ro.disconnect();
    watchedGrid.current = null;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => setGridWidth((w) => (Math.abs(w - el.clientWidth) > 1 ? el.clientWidth : w)));
    ro.observe(el);
    watchedGrid.current = { el, ro };
    setGridWidth(el.clientWidth);
  });
  useEffect(
    () => () => {
      watchedGrid.current?.ro.disconnect();
      watchedGrid.current = null;
    },
    [],
  );

  /** Folders view: one per game (same game, any spelling), biggest collections first. */
  const gameFolders = useMemo(() => {
    const by = new Map<string, { name: string; items: ClipFile[] }>();
    for (const c of matching) {
      if (audioPaths.has(c.path)) continue; // MP3s show inside a game, not as one
      const k = gameKey(c.folder);
      if (!by.has(k)) by.set(k, { name: c.folder, items: [] });
      const f = by.get(k)!;
      if (c.location === "local") f.name = c.folder;
      f.items.push(c);
    }
    return [...by.values()].sort((a, b) => b.items.length - a.items.length || a.name.localeCompare(b.name));
  }, [matching, audioPaths]);
  const atFolderRoot = viewMode === "folders" && folder === "All";

  // What can be selected (Ctrl+A, Shift+click, Select day): the clips, not the MP3s.
  const visible = useMemo(() => groups.flatMap((g) => g.items.filter((c) => !audioPaths.has(c.path)).map((c) => c.path)), [groups, audioPaths]);

  // Coming back from Studio: same scroll position, and the clip you opened flickers
  // for a moment (scrolled into view if the list moved, e.g. a new clip arrived).
  const restored = useRef(false);
  useLayoutEffect(() => {
    const sc = scroller.current;
    if (!active) {
      restored.current = false;
      return;
    }
    if (!sc || restored.current || !clips?.length) return;
    restored.current = true;
    sc.scrollTop = memory.scroll;
    if (focusPath) {
      const card = sc.querySelector<HTMLElement>(`[data-path="${CSS.escape(focusPath)}"]`);
      if (card) {
        const r = card.getBoundingClientRect();
        const v = sc.getBoundingClientRect();
        if (r.top < v.top + 80 || r.bottom > v.bottom) card.scrollIntoView({ block: "center" });
        flashClip(sc, focusPath);
      }
    }
  }, [clips, focusPath, active]);
  // "Back" again while already on the clips (mouse back button, Alt+←, Esc, or the
  // Clips tab): forget the old spot and go to the top.
  useEffect(() => {
    if (!active) return;
    const top = () => {
      memory.scroll = 0;
      scroller.current?.scrollTo({ top: 0, behavior: "smooth" });
    };
    window.addEventListener("rewind-top", top);
    return () => window.removeEventListener("rewind-top", top);
  }, [active]);
  // The bar at the top stays as you scroll, slimmer once the page has moved (set on the
  // element, not through React: no redraw per scroll), and the game row pins under it.
  const bar = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const sc = scroller.current;
    const b = bar.current;
    if (!sc || !b) return;
    const ro = new ResizeObserver(() => sc.style.setProperty("--lib-bar", `${b.offsetHeight}px`));
    ro.observe(b);
    sc.classList.toggle("stuck", sc.scrollTop > 24);
    return () => ro.disconnect();
  }, []);
  // Scrolling does its work once a frame, not once per scroll event (a fast wheel or a
  // dragged scrollbar sends several a frame, and each one read the page's position).
  const scrollFrame = useRef(0);
  const stuck = useRef<boolean | null>(null);
  const activeRef = useRef(active);
  const updateRangeRef = useRef(updateRange);
  useLayoutEffect(() => {
    activeRef.current = active;
    updateRangeRef.current = updateRange;
  });
  useEffect(() => () => cancelAnimationFrame(scrollFrame.current), []);

  /** The top of the part of the page you can see: under the bar and the game row, which stay. */
  const visibleTop = () => {
    const sc = scroller.current;
    if (!sc) return 0;
    let top = sc.getBoundingClientRect().top;
    for (const el of [bar.current, sc.querySelector<HTMLElement>(":scope > .game-row")]) {
      if (el) top = Math.max(top, el.getBoundingClientRect().bottom);
    }
    return top;
  };
  keepSpot.current = () => {
    const sc = scroller.current;
    spot.current = null;
    // Nothing to keep at the top, in Folders, or by size (no dates).
    if (!sc || !active || sc.scrollTop < 40 || viewMode === "folders" || sort === "big") return;
    const top = visibleTop();
    // Still at the start of the list (On this day is above it): the page stays as it is.
    if (daysTop.current && daysTop.current.getBoundingClientRect().top >= top - 8) return;
    let day = "";
    let at: HTMLElement | null = null;
    if (viewMode === "list") {
      for (const row of sc.querySelectorAll<HTMLElement>(".clip-row[data-path]")) {
        if (row.getBoundingClientRect().bottom > top + 8) {
          at = row;
          const c = clips?.find((x) => x.path === row.dataset.path);
          if (c) day = dayLabel(merged.dayOf.get(c.path) ?? c.modified);
          break;
        }
      }
    } else {
      // The day on screen at the top: the last day heading at or above the first block you can see.
      let current: HTMLElement | null = null;
      for (const sec of sc.querySelectorAll<HTMLElement>("section.day")) {
        if (sec.dataset.day) current = sec;
        if (sec.getBoundingClientRect().bottom > top + 8) break;
      }
      at = current;
      day = current?.dataset.day ?? "";
    }
    const g = groups.find((x) => x.day === day);
    if (!at || !g) return;
    const view = sc.getBoundingClientRect();
    const cards = new Map<string, { el: HTMLElement; r: DOMRect }>();
    if (moving()) {
      for (const el of sc.querySelectorAll<HTMLElement>(".card[data-path], .clip-row[data-path]")) {
        const r = el.getBoundingClientRect();
        if (r.bottom > top && r.top < view.bottom && r.width > 0) cards.set(el.dataset.path ?? "", { el: el.cloneNode(true) as HTMLElement, r });
      }
    }
    spot.current = {
      day,
      ts: g.ts,
      // A heading above the top (deep in a long day) lands at the top.
      off: Math.max(0, at.getBoundingClientRect().top - top),
      rects: moving() ? snapshot() : new Map(),
      cards,
      at: performance.now(),
      list: viewMode === "list",
      placed: false,
    };
  };
  const noteTimer = useRef(0);
  useEffect(() => () => window.clearTimeout(noteTimer.current), []);
  // After the switch: put the date back where it was, then move the cards. Runs after
  // each redraw until it's done, since the days near the screen are built a redraw later.
  // (No dependency list on purpose; it does nothing unless a switch just happened.)
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    const s = spot.current;
    const sc = scroller.current;
    if (!s || !sc) return;
    if (performance.now() - s.at > 1500 || !groups.length) {
      spot.current = null;
      return;
    }
    const g = spotGroup(s);
    if (!g) return;
    const first = g.items.find((c) => !audioPaths.has(c.path));
    const el = s.list
      ? first && sc.querySelector<HTMLElement>(`.clip-row[data-path="${CSS.escape(first.path)}"]`)
      : sc.querySelector<HTMLElement>(`section[data-day="${CSS.escape(g.day)}"]`);
    if (!el) return; // not built yet: the next redraw
    const shift = el.getBoundingClientRect().top - visibleTop() - s.off;
    if (Math.abs(shift) > 0.5) sc.scrollTop += shift;
    memory.scroll = sc.scrollTop;
    if (!s.placed) {
      s.placed = true;
      if (g.day !== s.day) {
        setSpotNote(`Nothing on ${s.day} · nearest: ${g.day}`);
        window.clearTimeout(noteTimer.current);
        noteTimer.current = window.setTimeout(() => setSpotNote(""), 2600);
      } else setSpotNote("");
      // The gallery builds the days near the new spot; land again once they're there.
      if (!s.list && el.classList.contains("day-ph")) {
        updateRange();
        return;
      }
    }
    spot.current = null;
    if (!s.list) {
      const head = el.querySelector<HTMLElement>(".day-head h3");
      if (head) {
        head.classList.add("spot-glow");
        window.setTimeout(() => head.classList.remove("spot-glow"), 700);
      }
    }
    if (!moving()) return;
    // Cards in both lists slide to their new places; new ones grow in; the ones that left shrink away.
    slide(s.rects);
    const view = sc.getBoundingClientRect();
    const here = new Set<string>();
    for (const card of sc.querySelectorAll<HTMLElement>(".card[data-path], .clip-row[data-path]")) {
      const p = card.dataset.path ?? "";
      here.add(p);
      if (s.rects.has(p)) continue;
      const r = card.getBoundingClientRect();
      if (r.bottom < view.top || r.top > view.bottom) continue;
      card.animate([{ opacity: 0, transform: "scale(0.85)" }, { opacity: 1, transform: "none" }], { duration: 220, easing: "ease-out" });
    }
    for (const [p, { el: ghostEl, r }] of s.cards) {
      if (here.has(p)) continue;
      ghostEl.classList.add("spot-ghost");
      ghostEl.setAttribute("aria-hidden", "true");
      Object.assign(ghostEl.style, {
        left: `${r.left - view.left + sc.scrollLeft}px`,
        top: `${r.top - view.top + sc.scrollTop}px`,
        width: `${r.width}px`,
        height: `${r.height}px`,
      });
      sc.appendChild(ghostEl);
      const a = ghostEl.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(0.8)" }], { duration: 200, easing: "ease-in", fill: "forwards" });
      a.onfinish = a.oncancel = () => ghostEl.remove();
      // Also when the window isn't drawing (minimized, hidden): never leave one behind.
      window.setTimeout(() => ghostEl.remove(), 400);
    }
  });
  const onScroll = () => {
    if (scrollFrame.current) return;
    scrollFrame.current = requestAnimationFrame(() => {
      scrollFrame.current = 0;
      const sc = scroller.current;
      if (!sc) return;
      const top = sc.scrollTop;
      if (stuck.current !== top > 24) {
        stuck.current = top > 24;
        sc.classList.toggle("stuck", stuck.current);
      }
      if (activeRef.current) memory.scroll = top;
      updateRangeRef.current();
    });
  };
  // Built blocks remember their real height, so placeholders match them next time.
  // A ResizeObserver reports each block when it's built and whenever it changes size
  // (thumbnails, tags), without making the browser lay the page out again after every
  // redraw. When the grid's width changes, the blocks on screen are read once for it.
  const widthNow = useRef(gridWidth);
  const rememberHeights = useCallback((els: Iterable<{ el: HTMLElement; h: number }>) => {
    const w = Math.round(widthNow.current);
    if (!w) return;
    let changed = false;
    for (const { el, h } of els) {
      const k = `${el.dataset.block}|${w}`;
      if (h && Math.abs((measured.current.get(k) ?? 0) - h) > 1) {
        measured.current.set(k, h);
        changed = true;
      }
    }
    if (changed) setMeasureTick((t) => t + 1);
  }, []);
  const blockSizes = useMemo(
    () =>
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver((entries) =>
            rememberHeights(entries.map((e) => ({ el: e.target as HTMLElement, h: e.borderBoxSize?.[0]?.blockSize ?? (e.target as HTMLElement).offsetHeight }))),
          ),
    [rememberHeights],
  );
  useEffect(() => () => blockSizes?.disconnect(), [blockSizes]);
  const watchBlock = useCallback(
    (el: HTMLElement | null) => {
      if (!el || !blockSizes) return;
      blockSizes.observe(el);
      return () => blockSizes.unobserve(el);
    },
    [blockSizes],
  );
  useLayoutEffect(() => {
    widthNow.current = gridWidth;
    const page = scroller.current;
    if (!page || !gridWidth) return;
    rememberHeights([...page.querySelectorAll<HTMLElement>("[data-block]")].map((el) => ({ el, h: el.offsetHeight })));
  }, [gridWidth, rememberHeights]);
  // The date timeline only makes sense for the gallery in date order.
  const days = useMemo(
    () => (viewMode === "list" || atFolderRoot || sort === "big" ? [] : groups.map((g) => ({ key: g.day, ts: g.ts, count: g.items.length }))),
    [groups, viewMode, atFolderRoot, sort],
  );

  // Drop selections that disappeared (deleted, filtered out).
  useEffect(() => {
    setSelected((s) => {
      const keep = new Set([...s].filter((p) => visible.includes(p)));
      return keep.size === s.size ? s : keep;
    });
  }, [visible]);

  // "+ New game": the game's name, while you pick the clips that go in it.
  const [picking, setPicking] = useState<string | null>(null);
  const [naming, setNaming] = useState(false);
  const [pickBusy, setPickBusy] = useState(false);
  const selecting = selected.size > 0 || !!picking;
  const moveInto = async (name: string, paths: string[]) => {
    if (!onMoveTo || !paths.length) return;
    setPickBusy(true);
    const done = await onMoveTo(paths, name);
    setPickBusy(false);
    if (done) {
      setPicking(null);
      setSelected(new Set());
      setFolder(name); // show the new game's folder
    }
  };
  const [previewing, setPreviewing] = useState(false);
  const [movingTo, setMovingTo] = useState<"ask" | "busy" | null>(null);
  // Every folder in the library, one per spelling (for Move to…).
  const allFolders = useMemo(() => {
    const by = new Map<string, string>();
    for (const c of clips ?? []) if (c.folder && !by.has(folderKey(c.folder))) by.set(folderKey(c.folder), c.folder);
    return [...by.values()];
  }, [clips]);
  const [healing, setHealing] = useState(false);
  // In the order they appear on the page.
  const selectedClips = useMemo(
    () => (clips ?? []).filter((c) => selected.has(c.path) && visible.includes(c.path)),
    [clips, selected, visible],
  );

  const toggle = useCallback((path: string) => {
    setSelected((s) => {
      const n = new Set(s);
      if (n.has(path)) n.delete(path);
      else n.add(path);
      return n;
    });
    anchor.current = path;
  }, []);

  const selectRange = useCallback(
    (path: string) => {
      const from = anchor.current ? visible.indexOf(anchor.current) : -1;
      const to = visible.indexOf(path);
      if (from < 0 || to < 0) return toggle(path);
      const [a, b] = from < to ? [from, to] : [to, from];
      setSelected((s) => new Set([...s, ...visible.slice(a, b + 1)]));
    },
    [visible, toggle],
  );

  const clickCard = (path: string) => (e: React.MouseEvent) => {
    if (e.shiftKey) selectRange(path);
    else if (e.ctrlKey || e.metaKey || selecting) toggle(path);
    else onOpen(path, visible);
  };

  const deleteSelected = useCallback(async () => {
    if (!selected.size) return;
    if (await onDelete([...selected])) setSelected(new Set());
  }, [selected, onDelete]);

  // Delete removes the selection, Ctrl+A selects everything shown, Esc clears.
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") return;
      if (document.querySelector(".modal-backdrop")) return;
      if (e.key === "Delete" && selected.size) {
        e.preventDefault();
        deleteSelected();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a" && visible.length) {
        e.preventDefault();
        setSelected(new Set(visible));
      } else if (e.key === "Escape" && (selected.size || picking)) {
        setSelected(new Set());
        setPicking(null);
      } else if (e.key === "Escape") {
        window.dispatchEvent(new Event("rewind-top"));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, visible, deleteSelected, active, picking]);

  // A new clip size: the cards on screen glide from where they were to their new size and
  // place, and the clip at the top of the view stays there.
  const zoomFrom = useRef<{ rects: Map<string, DOMRect>; anchor: { path: string; top: number } | null } | null>(null);
  const resize = useCallback(
    (id: ClipSize) => {
      if (id === size.id) return;
      if (moving() && scroller.current) {
        const rects = snapshot();
        const top = scroller.current.getBoundingClientRect().top;
        let anchor: { path: string; top: number } | null = null;
        for (const [path, r] of rects) {
          if (r.bottom > top + 1 && scroller.current.contains(document.querySelector(`.card[data-path="${CSS.escape(path)}"]`))) {
            anchor = { path, top: r.top };
            break;
          }
        }
        zoomFrom.current = { rects, anchor };
      }
      updateSettings({ clipSize: id });
    },
    [size.id, updateSettings],
  );
  useLayoutEffect(() => {
    const z = zoomFrom.current;
    const sc = scroller.current;
    zoomFrom.current = null;
    if (!z || !sc) return;
    const find = (p: string) => sc.querySelector<HTMLElement>(`.card[data-path="${CSS.escape(p)}"]`);
    const a = z.anchor && find(z.anchor.path);
    if (a && z.anchor) sc.scrollTop += a.getBoundingClientRect().top - z.anchor.top;
    const h = window.innerHeight;
    sc.querySelectorAll<HTMLElement>(".card[data-path]").forEach((el) => {
      const now = el.getBoundingClientRect();
      if (now.bottom < 0 || now.top > h || now.width === 0) return;
      const was = z.rects.get(el.dataset.path ?? "");
      if (was) {
        const k = was.width / now.width;
        el.animate(
          [
            { transformOrigin: "0 0", transform: `translate(${was.left - now.left}px, ${was.top - now.top}px) scale(${k})` },
            { transformOrigin: "0 0", transform: "none" },
          ],
          { duration: 240, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
        );
      } else {
        el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 200, easing: "ease-out" });
      }
    });
  }, [size.id]);

  // Ctrl + and Ctrl − make clips bigger and smaller, like zooming; Ctrl 0 goes back to Medium.
  const sizeShown = viewMode !== "list" && !atFolderRoot;
  useEffect(() => {
    if (!active || !sizeShown) return;
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const el = e.target as HTMLInputElement;
      if ((el.tagName === "INPUT" && el.type !== "range") || el.tagName === "SELECT" || el.tagName === "TEXTAREA" || el.isContentEditable) return;
      if (document.querySelector(".modal-backdrop")) return;
      const step = e.key === "=" || e.key === "+" || e.code === "NumpadAdd" ? 1 : e.key === "-" || e.code === "NumpadSubtract" ? -1 : e.key === "0" || e.code === "Numpad0" ? 0 : null;
      if (step === null) return;
      e.preventDefault();
      const at = CLIP_SIZES.indexOf(size);
      const next = step === 0 ? clipSizeOf(undefined) : CLIP_SIZES[Math.min(CLIP_SIZES.length - 1, Math.max(0, at + step))];
      resize(next.id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active, sizeShown, size, resize]);

  const openAny = async () => {
    const picked = await open({
      multiple: true,
      title: "Open videos or MP3s from anywhere",
      filters: [{ name: "Videos and MP3s", extensions: [...VIDEO_EXTENSIONS, "mp3"] }],
    });
    if (!picked) return;
    const paths = Array.isArray(picked) ? picked : [picked];
    try {
      await api.addExternal(paths);
      // One file opens in the Studio (an MP3 too); several are added to Clips.
      if (paths.length === 1) onOpen(paths[0]);
      else onToast(`Added to Clips (${paths.length}).`);
    } catch (e) {
      onToast(errText(e), true);
    }
  };

  const selectedBytes = (clips ?? []).filter((c) => selected.has(c.path)).reduce((n, c) => n + c.size, 0);

  // The cards themselves, built again only when something they show changes:
  // showing or hiding the list (Settings and back) doesn't rebuild 500+ cards.
  const cards = useMemo(
    () => (
clips === null ? null : clips.length === 0 && trimMode ? (
        <div className="empty">
          <strong>Nothing left to trim</strong>
          <span>Every saved clip has been trimmed, or marked “Keep whole”. New clips show up here until you trim them.</span>
        </div>
      ) : clips.length === 0 && damagedMode ? (
        <div className="empty">
          <strong>No damaged clips</strong>
          <span>Every clip checked so far plays properly. Anything that doesn't will show up here.</span>
        </div>
      ) : clips.length === 0 ? (
        <div className="empty">
          <strong>No clips yet</strong>
          <span>
            Play something and {hotkey ? <>press <span className="kbd">{hotkey}</span></> : <>click Ready in the side menu, then Save</>} to save the last moments. Or open a video or MP3 from
            anywhere on your PC to edit it.
          </span>
          <button className="btn" onClick={openAny} title="Open any video or MP3 from your PC">
            Open file…
          </button>
        </div>
      ) : (atFolderRoot ? gameFolders.length === 0 : groups.length === 0) ? (
        <div className="empty">
          <strong>Nothing matches</strong>
          {activeFilters > 0 && (
            <button className="btn" onClick={() => setFilters(NO_FILTERS)}>
              Clear filters
            </button>
          )}
        </div>
      ) : atFolderRoot ? (
        <div className="folder-grid">
          {gameFolders.map((f) => (
            <FolderTile key={f.name} name={f.name} items={f.items} onOpen={() => setFolder(f.name)} />
          ))}
        </div>
      ) : viewMode === "list" ? (
        <div className="clip-rows">
          {shownGroups.flatMap((s) => s.items).filter((c) => !audioPaths.has(c.path)).map((c) => (
            <ClipRow key={c.path} clip={c} selected={selected.has(c.path)} onClick={clickCard(c.path)} damage={health?.[c.path]} nasOn={nasOn} copying={nas?.copying} view={mode} />
          ))}
        </div>
      ) : (
        <>
          <div ref={daysTop} className="days-top" aria-hidden="true" />
          {blocks.map((blk, i) => {
            const { g, items: built, first } = blk;
            if (i < range[0] || i > range[1]) {
              return <section key={blk.key} data-day={first ? g.day : undefined} className={`day day-ph ${first ? "" : "day-more"} named`} style={{ height: layout[i]?.h }} aria-hidden="true" />;
            }
            const dayClips = g.items.filter((c) => !audioPaths.has(c.path));
            const dayAudio = g.items.length - dayClips.length;
            const allInDay = dayClips.length > 0 && dayClips.every((c) => selected.has(c.path));
            return (
              <section key={blk.key} ref={watchBlock} data-day={first ? g.day : undefined} data-block={`${blk.key}|${built.length}`} className={`day ${first ? "" : "day-more"} named`}>
                {first && (
                  <div className="day-head">
                    <h3>{g.day}</h3>
                    <span className="muted">
                      {dayClips.length > 0 && `${dayClips.length} clip${dayClips.length === 1 ? "" : "s"}`}
                      {dayClips.length > 0 && dayAudio > 0 && " · "}
                      {dayAudio > 0 && `${dayAudio} audio`}
                    </span>
                    {selecting && dayClips.length > 0 && (
                      <button
                        className="btn small"
                        onClick={() =>
                          setSelected((s) => {
                            const n = new Set(s);
                            dayClips.forEach((c) => (allInDay ? n.delete(c.path) : n.add(c.path)));
                            return n;
                          })
                        }
                      >
                        {allInDay ? "Unselect day" : "Select day"}
                      </button>
                    )}
                  </div>
                )}
                <div className={`grid size-${size.id} named`} style={{ gridTemplateColumns: `repeat(auto-fill, minmax(min(${CARD_MIN}px, 100%), 1fr))` }}>
                  {built.map((c) =>
                    audioPaths.has(c.path) ? (
                      <AudioCard key={c.path} clip={c} from={parentOf.get(c.path)?.name} onDelete={() => onDelete([c.path])} onEdit={() => onOpen(c.path)} onToast={onToast} />
                    ) : (
                    <StableCard
                      streamers={streamerBadges[c.path]}
                      showSize={sort === "big"}
                      sharp={sharp}
                      view={mode}
                      nasOn={nasOn}
                      copying={nas?.copying}
                      key={c.path}
                      clip={c}
                      selected={selected.has(c.path)}
                      onClick={clickCard(c.path)}
                      onToggle={(e) => (e.shiftKey ? selectRange(c.path) : toggle(c.path))}
                      onDelete={() => onDelete(selected.has(c.path) ? [...selected] : [c.path])}
                      deleteCount={selected.has(c.path) ? selected.size : 1}
                      onToast={onToast}
                      upload={uploads?.[c.path]}
                      link={liveLink(links?.[c.path])}
                      damage={health?.[c.path]}
                      onShare={(sound) => onShare?.(sound ? { path: c.path, sound } : { path: c.path, size: c.size })}
                      onConvert={onConvert && ((to, codec) => onConvert(c, to, codec))}
                      onKeepWhole={onKeepWhole ? () => { void onKeepWhole([c.path]); } : undefined}
                      onSpoiler={onSpoiler ? (on) => onSpoiler(selected.has(c.path) ? [...selected] : [c.path], on) : undefined}
                      follows={followed.get(c.path)}
                      onCombine={onCombine && followed.has(c.path) ? () => void onCombine([followed.get(c.path)!.path, c.path]) : undefined}
                      onTags={(at) => openTagMenu(selected.has(c.path) ? [...selected] : [c.path], at)}
                      onCollect={onCollect ? () => onCollect(selected.has(c.path) ? [...selected] : [c.path]) : undefined}
                    />
                    ),
                  )}
                </div>
              </section>
            );
          })}
        </>
      )
    ),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [clips, trimMode, damagedMode, hotkey, atFolderRoot, gameFolders, groups.length, activeFilters, viewMode, shownGroups, blocks, layout, range, selected, selecting, health, nasOn, nas?.copying, uploads, links, onKeepWhole, onSpoiler, onDelete, onToast, onShare, onConvert, onOpen, selectRange, toggle, sharp, size.id, streamerBadges, audioPaths, parentOf, followed, onCombine],
  );

  return (
    <div className={`lib ${active ? "" : "inactive"}`} aria-hidden={!active || undefined} inert={!active || undefined}>
      {previewing && selecting && (
        <DeletePreview
          clips={selectedClips}
          onKeep={(p) =>
            setSelected((s) => {
              const n = new Set(s);
              n.delete(p);
              return n;
            })
          }
          onClose={() => setPreviewing(false)}
          onDelete={async () => {
            setPreviewing(false);
            await deleteSelected();
          }}
        />
      )}
    <div className={`page lib-page ${selecting ? "selecting" : ""}`} ref={scroller} onScroll={onScroll}>
      <div className="toolbar lib-bar" ref={bar}>
        {/* Room for the title before it shrinks: the controls beside it wrap to a second line instead. */}
        {(trimMode || damagedMode) && folder === "All" ? <LookTabs id={trimMode ? "totrim" : "damaged"} /> : (
        <h1 className="lib-title" style={{ flex: folder !== "All" ? "1 1 380px" : "1 1 200px", display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
          {folder !== "All" && <GameIcon name={folder} size={26} />}
          <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
            {viewMode === "folders" && folder !== "All" ? folder : TITLES[mode] ?? "Clips"}
          </span>
          {folder !== "All" && <LogoButton game={folder} onToast={onToast} />}
          {folder !== "All" && <FolderScan place="title" folder={folder} sortList={sortList} onSortReview={onSortReview} onReviewList={onReviewList} onToast={onToast} />}
        </h1>
        )}
        <label className="search">
          <Icon name="search" size={15} />
          <input placeholder="Search" aria-label="Search clips and games" value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
        <Select className="select" value={sort} onChange={(e) => setSort(e.target.value as Sort)} aria-label="Sort">
          <option value="new">Newest first</option>
          <option value="old">Oldest first</option>
          <option value="big">Biggest first</option>
        </Select>
        <button className={`btn view-btn ${showFilters ? "on" : ""}`} onClick={toggleFilters} aria-expanded={showFilters} aria-label="View and filters" title="View and filters">
          <SlidersHorizontal size={16} aria-hidden="true" />
          {activeFilters > 0 && <span className="count">{activeFilters}</span>}
        </button>
        {damagedMode && !!clips?.length && (
          <button className="btn primary" onClick={() => setHealing(true)} title="Go through them one by one: watch what's kept, then cut the damage out or skip each">
            Review and cut ({clips.length})…
          </button>
        )}
      </div>
      {folder !== "All" && <FolderScan place="bar" folder={folder} sortList={sortList} onSortReview={onSortReview} onToast={onToast} />}
      {damagedMode && !!clips?.length && <RepairAll clips={clips} onToast={onToast} />}
      {healing && clips && health && <HealReview clips={clips} health={health} onClose={() => setHealing(false)} onToast={onToast} />}
      {naming && (
        <NewGameDialog
          folders={allFolders}
          selected={selected.size}
          onCancel={() => setNaming(false)}
          onPick={(name) => {
            setNaming(false);
            if (selected.size) moveInto(name, [...selected]);
            else setPicking(name);
          }}
        />
      )}
      {movingTo && onMoveTo && selectedClips.length > 0 && (
        <MoveToDialog
          count={selectedClips.length}
          folders={allFolders}
          current={selectedClips.every((c) => folderKey(c.folder) === folderKey(selectedClips[0].folder)) ? selectedClips[0].folder : null}
          busy={movingTo === "busy"}
          onCancel={() => setMovingTo(null)}
          onMove={async (to) => {
            setMovingTo("busy");
            const done = await onMoveTo(selectedClips.map((c) => c.path), to);
            setMovingTo(null);
            if (done) setSelected(new Set());
          }}
        />
      )}
      {showFilters && (
        <div className="lib-filters" ref={filterPanel}>
          <div className="fgroup">
            <span className="label">View</span>
            <div className="seg" role="group" aria-label="View">
              <SlidingPill />
              {(["gallery", "folders"] as ViewMode[]).map((v) => (
                <button key={v} className={viewMode === v ? "on" : ""} onClick={() => setViewMode(v)}>
                  {v === "gallery" ? "Gallery" : v === "folders" ? "Folders" : "List"}
                </button>
              ))}
            </div>
            {sizeShown ? (
              <div className="clip-size" role="group" aria-label="Clip size" title="Clip size (Ctrl + and Ctrl − too)">
                <button
                  aria-label="Smaller clips"
                  disabled={CLIP_SIZES.indexOf(size) === 0}
                  onClick={() => resize(CLIP_SIZES[Math.max(0, CLIP_SIZES.indexOf(size) - 1)].id)}
                >
                  <Minus size={14} aria-hidden />
                </button>
                <span className="clip-size-name" aria-live="polite">
                  {size.label}
                </span>
                <button
                  aria-label="Bigger clips"
                  disabled={CLIP_SIZES.indexOf(size) === CLIP_SIZES.length - 1}
                  onClick={() => resize(CLIP_SIZES[Math.min(CLIP_SIZES.length - 1, CLIP_SIZES.indexOf(size) + 1)].id)}
                >
                  <Plus size={14} aria-hidden />
                </button>
              </div>
            ) : null}
            {mode === "clips" && (
              <button className="btn small open-file" onClick={openAny} title="Open any video or MP3 from your PC">
                Open file…
              </button>
            )}
          </div>
          {mode === "clips" && (
            <div className="fgroup">
              <span className="label">Where</span>
              <SlidingPill />
              {(
                [
                  ["", "Anywhere"],
                  ["pc", "This PC"],
                  ["nas", "NAS"],
                ] as [Filters["where"], string][]
              ).map(([v, l]) => (
                <button key={v} className={`chip small ${filters.where === v ? "on" : ""}`} onClick={() => setFilters({ where: v })}>
                  {l}
                </button>
              ))}
            </div>
          )}
          {sources.length > 1 && (
            <div className="fgroup">
              <span className="label">Made with</span>
              {sources.map(([s, n]) => (
                <button
                  key={s}
                  className={`chip small ${filters.sources.includes(s) ? "on" : ""}`}
                  onClick={() => setFilters({ sources: filters.sources.includes(s) ? filters.sources.filter((x) => x !== s) : [...filters.sources, s] })}
                >
                  {s} <small className="muted">{n}</small>
                </button>
              ))}
            </div>
          )}
          {tagState.defs.length > 0 && (
            <div className="fgroup" role="group" aria-label="Show clips with these tags">
              <span className="label">Tags</span>
              {tagState.defs.map((t) => {
                const on = pickedTags.includes(t.id);
                const n = tagCounts.get(t.id) ?? 0;
                return (
                  <button
                    key={t.id}
                    className={`tag-chip ${on ? "on" : ""}`}
                    style={{ "--tag": t.color } as React.CSSProperties}
                    aria-pressed={on}
                    onClick={() => setFilters({ tags: on ? pickedTags.filter((x) => x !== t.id) : [...pickedTags, t.id] })}
                    title={on ? `Showing clips tagged ${t.name}: click to stop` : `Show only clips tagged ${t.name}`}
                  >
                    <span className="tag-dot" aria-hidden="true" />
                    {t.name}
                    <small>{n}</small>
                  </button>
                );
              })}
            </div>
          )}
          {!!settings?.streamers && (
            <div className="fgroup">
              <span className="label">Streamers</span>
              <SlidingPill />
              <button className={`chip small ${!filters.streamers ? "on" : ""}`} onClick={() => setFilters({ streamers: false })}>
                Any
              </button>
              <button className={`chip small ${filters.streamers ? "on" : ""}`} onClick={() => setFilters({ streamers: true })} title="Only clips where someone in the match was streaming">
                Someone streaming
              </button>
            </div>
          )}
          <div className="fgroup">
            <span className="label">Date</span>
            <input type="date" className="text-input date" value={filters.from} onChange={(e) => setFilters({ from: e.target.value })} aria-label="From" />
            <span className="muted">to</span>
            <input type="date" className="text-input date" value={filters.to} onChange={(e) => setFilters({ to: e.target.value })} aria-label="To" />
          </div>
          <div className="fgroup">
            <span className="label">Size</span>
            <SlidingPill />
            {[0, 100, 500, 1024].map((mb) => (
              <button key={mb} className={`chip small ${filters.minMb === mb ? "on" : ""}`} onClick={() => setFilters({ minMb: mb })}>
                {mb === 0 ? "Any" : mb >= 1024 ? "Over 1 GB" : `Over ${mb} MB`}
              </button>
            ))}
            {activeFilters > 0 && (
              <button className="btn small" style={{ marginLeft: "auto" }} onClick={() => setFilters(NO_FILTERS)}>
                Clear filters
              </button>
            )}
          </div>
        </div>
      )}
      {!showFilters && pickedTags.length > 0 && (
        <div className="tag-filter" role="group" aria-label="Tags you're filtering by">
          {tagState.defs
            .filter((t) => pickedTags.includes(t.id))
            .map((t) => (
              <button
                key={t.id}
                className="tag-chip on"
                style={{ "--tag": t.color } as React.CSSProperties}
                onClick={() => setFilters({ tags: pickedTags.filter((x) => x !== t.id) })}
                title={`Showing clips tagged ${t.name}: click to stop`}
                aria-label={`Stop showing only clips tagged ${t.name}`}
              >
                <span className="tag-dot" aria-hidden="true" />
                {t.name}
                <Icon name="close" size={11} />
              </button>
            ))}
        </div>
      )}
      {damagedMode && <DamagedStatus count={clips?.length ?? 0} />}
      {trimMode && (
        <p className="check-note page-note">
          <strong>Check before you trim.</strong> Hindsight can't tell whether a clip is already the right length, so watch it first.
        </p>
      )}
      {trimMode && !!clips?.length && <TrimStatus clips={clips} />}
      {/* It stays while a game is picked or clips are selected, or the page under it would jump up. */}
      {mode === "clips" && viewMode === "gallery" && !query && activeFilters === 0 && clips && (
        <OnThisDay clips={clips} onOpenClip={onOpen} />
      )}

      {picking ? (
        <div className="select-bar pick-bar" role="toolbar" aria-label={`Pick clips for ${picking}`}>
          <GameIcon name={picking} size={20} />
          <span className="pick-text">
            <strong>Pick the clips for “{picking}”</strong>
            <span className="muted"> Click them to select (Shift+click for a range).</span>
          </span>
          <span style={{ flex: 1 }} />
          <button className="btn small" disabled={pickBusy} onClick={() => setPicking(null)}>
            Cancel
          </button>
          <button className="btn small primary" disabled={pickBusy || !selected.size} onClick={() => moveInto(picking, [...selected])}>
            {pickBusy ? "Moving…" : selected.size ? `Move ${selected.size} clip${selected.size === 1 ? "" : "s"} here` : "Move here"}
          </button>
        </div>
      ) : selecting ? (
        <div className="select-bar" role="toolbar" aria-label="Selected clips">
          <strong style={{ fontSize: 13, padding: "0 6px" }}>
            {selected.size} selected <span className="muted">· {fmtSize(selectedBytes)}</span>
          </strong>
          <span style={{ flex: 1 }} />
          <button className="btn small" onClick={() => setSelected(new Set(visible))}>
            Select all ({visible.length})
          </button>
          <button className="btn small" onClick={() => setSelected(new Set())}>
            Clear
          </button>
          {onKeepWhole && (
            <button
              className="btn small"
              onClick={async () => {
                if (await onKeepWhole([...selected])) setSelected(new Set());
              }}
              title="They're fine as they are: take them off this list"
            >
              Keep whole
            </button>
          )}
          {onSpoiler && (
            <button
              className="btn small"
              onClick={() => {
                onSpoiler([...selected], true);
                setSelected(new Set());
              }}
              title="Blur them everywhere until clicked, and post them to Discord as spoilers"
            >
              Mark as spoiler
            </button>
          )}
          {onCollect && (
            <button className="btn small" onClick={() => onCollect([...selected])} title="Add the selected clips to a collection (nothing is copied)">
              Add to collection…
            </button>
          )}
          <button className="btn small" onClick={(e) => openTagMenu([...selected], menuPoint(e))} title="Tag the selected clips">
            Tags…
          </button>
          {onMoveTo && (
            <button className="btn small" onClick={() => setMovingTo("ask")} title="Move the selected clips into a folder, on this PC and the NAS">
              Move to…
            </button>
          )}
          {onCombine && selected.size > 1 && (
            <button className="btn small" onClick={() => setCombining(selectedClips)} title="Make one clip of the selected clips">
              Combine
            </button>
          )}
          <button className="btn small" onClick={() => setPreviewing(true)} title="Look through the selected clips before deleting them">
            Preview
          </button>
          <button className="btn small danger" onClick={deleteSelected} title="Move the selected clips to the Recycle Bin (Delete)">
            Delete {selected.size} clip{selected.size === 1 ? "" : "s"}
          </button>
        </div>
      ) : (
        (folders.length > 1 || (onMoveTo && !!clips?.length)) &&
        !atFolderRoot && (
          <div className="row game-row">
            <GamePicker clips={clips ?? []} folder={folder} setFolder={pickGame} onNewGame={onMoveTo ? () => setNaming(true) : undefined} />
            {spotNote && (
              <span className="spot-note" role="status">
                {spotNote}
              </span>
            )}
          </div>
        )
      )}

      <div className="lib-view-content" key={viewMode}>
        {cards}
        <ContinuesTip page={scroller} layout={layout} active={active} onSettings={onSettings} />
      </div>
    </div>
    {combining && onCombine && (
      <CombineDialog
        clips={combining}
        onClose={() => setCombining(null)}
        onCombine={(paths) => {
          setCombining(null);
          setSelected(new Set());
          void onCombine(paths);
        }}
      />
    )}
    <Timeline scroller={scroller} days={days} />
    </div>
  );
}

// Clip lengths, kept between visits to To trim (keyed by path and date), so the
// estimate is there at once instead of probing every clip again each time.
const trimLens = new Map<string, number>();
const lenKey = (c: ClipFile) => `${c.path}|${c.modified}`;

/**
 * To trim: how much these clips take, and about how much trimming each to its
 * best 30 seconds would free (from their lengths, worked out in the background).
 * Can be hidden until the number of clips to trim changes.
 */
function TrimStatus({ clips }: { clips: ClipFile[] }) {
  const [, setTick] = useState(0);
  // Looking for clips already trimmed into a separate file (another app's "Edits"…).
  const [matching, setMatching] = useState<[number, number] | null>(null);
  useEffect(() => {
    const un = listen<[number, number]>("trim-match-progress", (e) => setMatching(e.payload[0] < e.payload[1] ? e.payload : null));
    return () => {
      un.then((f) => f());
    };
  }, []);
  // Hidden until the number of clips to trim changes.
  const [hiddenAt, setHiddenAt] = useState(() => {
    try {
      return Number(localStorage.getItem("rewind.trimStatusHidden") ?? "-1");
    } catch {
      return -1;
    }
  });
  useEffect(() => {
    let alive = true;
    const todo = clips.filter((c) => !trimLens.has(lenKey(c)));
    if (!todo.length) return;
    const t = setTimeout(async () => {
      // Most lengths are already known (the details are kept on this PC): all of
      // them in one call, so the estimate is there at once and no file is read.
      try {
        const known = await api.knownLengths(todo);
        todo.forEach((c, i) => known[i] > 0 && trimLens.set(lenKey(c), known[i]));
      } catch {
        /* probed one by one below */
      }
      if (!alive) return;
      setTick((n) => n + 1);
      let since = 0;
      for (const c of todo.filter((c) => !trimLens.has(lenKey(c)))) {
        if (!alive) return;
        try {
          const p = await api.probe(c.path, String(c.modified));
          trimLens.set(lenKey(c), p.duration);
        } catch {
          trimLens.set(lenKey(c), 0); // unreadable: left out of the estimate
        }
        // One re-draw every 40 clips, not one per clip.
        if (++since >= 40) {
          since = 0;
          setTick((n) => n + 1);
        }
      }
      if (alive) setTick((n) => n + 1);
    }, 0);
    return () => {
      alive = false;
      clearTimeout(t);
    };
  }, [clips]);
  if (hiddenAt === clips.length) return null;
  const bytes = clips.reduce((n, c) => n + c.size, 0);
  let freed = 0;
  let known = 0;
  for (const c of clips) {
    const d = trimLens.get(lenKey(c));
    if (!d) continue;
    known++;
    if (d > 30) freed += c.size * (1 - 30 / d);
  }
  return (
    <div className="trim-status">
      <button
        className="round trim-status-x"
        aria-label="Hide this"
        title="Hide until there are more clips to trim"
        onClick={() => {
          setHiddenAt(clips.length);
          try {
            localStorage.setItem("rewind.trimStatusHidden", String(clips.length));
          } catch {
            /* hidden for this visit only */
          }
        }}
      >
        <Icon name="close" size={14} />
      </button>
      <strong>
        {clips.length} clip{clips.length === 1 ? "" : "s"} not trimmed yet · {fmtSize(bytes)}
      </strong>
      <span className="muted">
        {known === 0
          ? "Working out how much trimming would save…"
          : `Trimming each to its best 30 seconds would free about ${fmtSize(freed * (clips.length / known))}${known < clips.length ? " (estimate so far)" : ""}.`}{" "}
        Open one to trim it, or choose “Keep whole” on clips that are fine as they are.
      </span>
      {matching && (
        <span className="muted">
          Looking for clips you already trimmed into a separate file… {matching[0]} of {matching[1]} checked. They leave this list as they're found.
        </span>
      )}
    </div>
  );
}

/**
 * Damaged: try to repair them all, one after another. Each repair writes a
 * "(repaired)" copy next to the clip and leaves the original as it is, so
 * nothing is lost; check the copies, then delete whichever you don't want.
 */
function RepairAll({ clips, onToast }: { clips: ClipFile[]; onToast: (t: string, err?: boolean) => void }) {
  const [at, setAt] = useState<number | null>(null);
  const stop = useRef(false);
  const todo = clips.filter((c) => !/\(repaired\)/i.test(c.name));
  const run = async () => {
    stop.current = false;
    let ok = 0;
    let failed = 0;
    for (let i = 0; i < todo.length; i++) {
      if (stop.current) break;
      setAt(i);
      try {
        await api.repairClip(todo[i].path);
        ok++;
      } catch {
        failed++;
      }
    }
    setAt(null);
    onToast(
      `Repaired ${ok} clip${ok === 1 ? "" : "s"}${failed ? `, ${failed} couldn't be` : ""}`,
      failed > 0 && ok === 0,
    );
  };
  if (!todo.length) return null;
  return (
    <div className="repair-all">
      {at == null ? (
        <>
          <span className="muted">
            Repair re-encodes each clip into a “(repaired)” copy next to it. The originals stay as they are until you delete them.
          </span>
          <button className="btn small" onClick={run}>
            Repair all {todo.length}
          </button>
        </>
      ) : (
        <>
          <span>
            Repairing {at + 1} of {todo.length}: <span className="muted">{todo[at]?.name}</span>
          </span>
          <span className="dl-bar" style={{ flex: 1, maxWidth: 240 }}>
            <span style={{ width: `${(at / todo.length) * 100}%` }} />
          </span>
          <button className="btn small" onClick={() => (stop.current = true)}>
            Stop after this one
          </button>
        </>
      )}
    </div>
  );
}

/** Pick a picture as this game's logo (for games with no logo, or the wrong one). */
// Folders the game finder already looks through (game_detect::UNSORTED).
const UNSORTED_FOLDERS = new Set(["desktop", "obs", "other", "imports", "imported", "recordings", "screenrecording", "captures", "xboxgamebar", "ascent", "clips", "videos", "temp", "untitled"]);

/** Your own work ("Edits", "funnysiegevideo"): the game finder looks through these too (game_detect::is_workshop). */
const WORKSHOP = /(^|[^a-z0-9])(edit|render|export|youtube|montage|funny|meme|highlight)/i;
const folderKey = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

/** A folder's header: in a folder the game finder already looks through on its own
 *  (OBS, Recordings, your edit folders, ones you marked as not a game), say so, with
 *  how many of its clips are waiting to be sorted and Review. Otherwise offer to look. */
function FolderScan({
  place,
  folder,
  sortList,
  onSortReview,
  onReviewList,
  onToast,
}: {
  onReviewList?: (list: GameSuggestion[], heading: string) => void;
  /** "title": the Find the game button, if needed; "bar": the line under the header */
  place: "title" | "bar";
  folder: string;
  sortList: GameSuggestion[];
  onSortReview?: () => void;
  onToast: (t: string, err?: boolean) => void;
}) {
  const [settings] = useSettings();
  const k = folderKey(folder);
  const auto =
    UNSORTED_FOLDERS.has(k) ||
    WORKSHOP.test(folder) ||
    (settings?.notGameFolders ?? []).some((f) => folderKey(f) === k) ||
    (settings?.detectFolders ?? []).some((f) => folderKey(f) === k);
  if (!settings) return null;
  // A game's folder (with the game finder on): check it for clips of other games.
  if (settings.gameDetect && !auto && !UNSORTED_FOLDERS.has(k))
    return place === "title" ? <CheckFolderButton folder={folder} onReviewList={onReviewList} onToast={onToast} /> : null;
  if (!settings.gameDetect || !auto) return place === "title" && !UNSORTED_FOLDERS.has(k) ? <FindGameButton folder={folder} onToast={onToast} /> : null;
  // Looked through on its own already: the same pop-up shows what it found, maybes included.
  if (place !== "bar") return <CheckFolderButton folder={folder} onReviewList={onReviewList} onToast={onToast} always={false} />;
  const here = sortList.filter((s) => folderKey(s.folder) === k);
  const desk = here.filter(forDesktop).length;
  const waiting = here.length - desk;
  return (
    <div
      className="scan-bar"
      title={`Hindsight looks through “${folder}” for the game on its own, a few frames per clip, while you're not gaming. Suggestions show up in Cleanup, and nothing moves until you check them.`}
    >
      <Icon name="game" size={16} />
      <span className="scan-text">
        Hindsight finds the game for clips in this folder on its own.
        <span className="muted">
          {" "}
          {waiting
            ? `${waiting} clip${waiting === 1 ? " is" : "s are"} ready to sort into ${waiting === 1 ? "its game's folder" : "their games' folders"}.`
            : "No game clips to sort right now."}
          {desk > 0 && ` ${desk} look${desk === 1 ? "s" : ""} like the desktop or an app: Review offers ${desk === 1 ? "it" : "them"} for Desktop.`}
        </span>
      </span>
      {waiting + desk > 0 && onSortReview && (
        <button className="btn small primary" onClick={onSortReview}>
          Review
        </button>
      )}
    </div>
  );
}

/** A game's folder: a pop-up to check it for clips of other games (quick look or full scan). */
function CheckFolderButton({
  folder,
  onReviewList,
  onToast,
  always = true,
}: {
  /** Offer "Always look through it" (not for folders it already looks through) */
  always?: boolean;
  folder: string;
  onReviewList?: (list: GameSuggestion[], heading: string) => void;
  onToast: (t: string, err?: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button className="btn small" onClick={() => setOpen(true)} title={always ? `Find clips in “${folder}” that look like a different game` : `Find clips in “${folder}” that are from a game`}>
        Check folder…
      </button>
      {open && (
        <FolderCheckDialog
          folder={folder}
          onClose={() => setOpen(false)}
          onReview={(list, heading) => {
            setOpen(false);
            onReviewList?.(list, heading);
          }}
          onAlways={
            always
              ? () => {
                  setOpen(false);
                  api
                    .findGameInFolder(folder)
                    .then(() => onToast(`Hindsight will look through “${folder}” on its own. Suggestions show up in Cleanup.`))
                    .catch((e) => onToast(errText(e), true));
                }
              : undefined
          }
        />
      )}
    </>
  );
}

/** One of your own folders (not a game's): let the game finder look through it, and
 *  suggest a game for each clip in Cleanup. */
function FindGameButton({ folder, onToast }: { folder: string; onToast: (t: string, err?: boolean) => void }) {
  const [asked, setAsked] = useState(false);
  return (
    <button
      className="btn small"
      disabled={asked}
      title={`Not a game's folder? Hindsight looks at a few frames of each clip in “${folder}” and suggests which game it's from, in Cleanup. Nothing moves until you say so.`}
      onClick={() =>
        api
          .findGameInFolder(folder)
          .then(() => {
            setAsked(true);
            onToast(`Looking for the game in “${folder}”. Suggestions show up in Cleanup.`);
          })
          .catch((e) => onToast(errText(e), true))
      }
    >
      {asked ? "Looking for the game…" : "Find the game"}
    </button>
  );
}

function LogoButton({ game, onToast }: { game: string; onToast: (t: string, err?: boolean) => void }) {
  const [menu, setMenu] = useState(false);
  const pick = async () => {
    setMenu(false);
    const file = await open({ multiple: false, title: `Logo for ${game}`, filters: [{ name: "Pictures", extensions: ["png", "jpg", "jpeg", "webp"] }] });
    if (!file || Array.isArray(file)) return;
    try {
      await api.setGameLogo(game, file);
      onToast(`New logo for ${game}`);
    } catch (e) {
      onToast(errText(e), true);
    }
  };
  const reset = async () => {
    setMenu(false);
    try {
      await api.setGameLogo(game, null);
      onToast(`${game} uses its automatic logo again`);
    } catch (e) {
      onToast(errText(e), true);
    }
  };
  return (
    <span className="logo-btn">
      <button className="btn small" onClick={() => setMenu((m) => !m)} aria-expanded={menu} title="Change this game's logo">
        Logo…
      </button>
      {menu && (
        <span className="logo-menu" role="menu">
          <button role="menuitem" className="more-item" onClick={pick}>
            Choose a picture…
          </button>
          <button role="menuitem" className="more-item" onClick={reset}>
            Use the automatic logo
          </button>
        </span>
      )}
    </span>
  );
}
