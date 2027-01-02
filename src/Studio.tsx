import { Select } from "./Select";
import { useGlidePct, useSmoothPct } from "./smoothPct";
import { JoinStyle, RAMPS, SPEEDS as PART_SPEEDS, autoSpeed, outLen, segmentsLen, sides, speedAt, through, throughLen, throughOutAt, throughSourceAt, throughSpeedAt } from "./ramp";
import { spoilerKey, useSpoiler } from "./spoiler";
import { GameIcon } from "./GameIcon";
import { Icon as UiIcon } from "./icons";
import { MoveToDialog } from "./MoveTo";
import { CollectPicker } from "./Collections";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Check,
  ArrowLeft,
  ChevronLeft,
  ChevronRight,
  Maximize,
  Minimize,
  PanelRight,
  Crop as CropIcon,
  Pause,
  Play,
  RectangleHorizontal,
  RotateCcw,
  RotateCw,
  Scissors,
  Swords,
  Undo2,
  Volume1,
  Volume2,
  VolumeX,
  FastForward,
  Eraser,
  EyeOff,
  Skull,
  Keyboard,
  MoveHorizontal,
} from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, AutoClip, ClipFile, codecLabel, errText, fmtSize, fmtTime, Health, Hide, inNasFolder, KeySpan, MatchMoment, PreviewAudio, Probe, Settings, TrackEdit, Upload, UploadProgress, Waveform, mediaSrc, studioUnsaved } from "./api";
import { AudioLanes, hasAudioEdits, isMutedAt } from "./AudioLanes";
import { mediaCors, setLevel } from "./boost";
import { finished, jobLabel, progress, started, useJob } from "./activity";
import { useThumb } from "./hooks";
import type { Kept } from "./AutoClips";
import { daysLeft } from "./autoClipDays";
import { ClipFrames, loadFrames, Shower } from "./clipFrames";
import { canFly, flyToClips, spotOf, stillOf } from "./flyToClips";
import { SharePanel, ShareRequest } from "./Share";
import { DiagnosticsButton } from "./About";
import { ClipTitle } from "./ClipTitle";
import { KeysOverlay } from "./KeysOverlay";
import { StageWave } from "./StageWave";
import { defaultCam, ShortSheet, ShortTrim } from "./ShortSheet";
import { HealReview } from "./HealReview";
import { MakeMp4, Mp4Kind } from "./MakeMp4";
import { HealthNotice } from "./Health";
import { StudioNas } from "./NasProgress";
import { Tip } from "./Tip";
import { FrozenNote } from "./ReplayFix";
import { Slider } from "./Slider";
import { closeTagMenu, menuPoint, openTagMenu, useTags } from "./tags";
import "./keys.css";
import { Crop, CROP_PRESETS, CropBox, cropPixels, fitFrame, fitRatio, isWhole, WHOLE } from "./CropBox";

/** A save in progress: which clip it is for (it carries on if you open another one). */
type Job = { id: number; for: string | null; label: string; pct?: number } | null;

function loadNumber(key: string, fallback: number) {
  try {
    const v = localStorage.getItem(key);
    const n = v === null ? NaN : Number(v);
    return Number.isFinite(n) ? n : fallback;
  } catch {
    return fallback;
  }
}

function loadJson<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}

function saveJson(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* not remembered */
  }
}

function save(key: string, value: number) {
  try {
    localStorage.setItem(key, String(value));
  } catch {
    /* storage unavailable: volume just isn't remembered */
  }
}

/** Speaker with 0, 1 or 2 sound waves, or a cross when muted. */
function SpeakerIcon({ level }: { level: number }) {
  const C = level === 0 ? VolumeX : level > 0.5 ? Volume2 : Volume1;
  return <C size={18} strokeWidth={2} aria-hidden="true" />;
}
/** Below this width the side panel moves under the video. */
const NARROW_AT = 1180;
/** A click on a kill or death plays from this many seconds before it. */
const KILL_LEAD = 3;
/** Where a track's copy without background noise is kept among the players. */
const cleanKey = (track: number) => -1 - track;
/** Why a clip has no keys, from its folder (keys.rs: never while a Riot game is open, only with a game in front). */
export function noKeysWhy(folder: string): string {
  if (/valorant|league of legends|teamfight tactics|2xko/i.test(folder))
    return "Hindsight doesn't read your keys in Riot's games, because Riot doesn't say if its anti-cheat allows it.";
  if (!folder || /^desktop$/i.test(folder)) return "Keys are only noted while you're playing a game, and none was in front.";
  return "None were noted. It was saved before Show keys on clips was on, Performance mode was on, a Riot game was open too, or you didn't press any of the keys it shows.";
}

type SideTab = "details" | "audio" | "share" | "save";
const SIDE_TABS: [SideTab, string][] = [
  ["save", "Save as"],
  ["share", "Share"],
  ["audio", "Audio"],
  ["details", "Details"],
];
type Result = { text: string; /** The saved clip this is about, when it's opened at once */ on?: string; path?: string; err?: boolean } | null;

// The player's icons, from the same set as the rest of the app.
const ic = { strokeWidth: 2, "aria-hidden": true } as const;
const Icon = {
  play: <Play {...ic} fill="currentColor" />,
  pause: <Pause {...ic} fill="currentColor" />,
  fullscreen: <Maximize {...ic} />,
  exitFullscreen: <Minimize {...ic} />,
  theater: <RectangleHorizontal {...ic} />,
  theaterOff: <PanelRight {...ic} />,
  back5: <RotateCcw {...ic} />,
  fwd5: <RotateCw {...ic} />,
  faster: <FastForward {...ic} fill="currentColor" />,
  reset: <Undo2 {...ic} />,
};

/** Tick spacing for the ruler: a labelled tick every `major` seconds, small ones every `minor`. */
export function rulerSteps(duration: number): { major: number; minor: number } {
  const steps: [number, number][] = [
    [1, 0.5], [2, 1], [5, 1], [10, 2], [15, 5], [30, 10], [60, 10], [120, 30], [300, 60], [600, 120], [900, 300], [1800, 600],
  ];
  for (const [major, minor] of steps) if (duration / major <= 7) return { major, minor };
  return { major: 3600, minor: 900 };
}

function rulerLabel(t: number) {
  const m = Math.floor(t / 60);
  const s = Math.round(t % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

/** Where a moment of the clip lands once the kept parts are joined (in a part left out:
 *  the start of the next kept one). Inside a ramped part, spread evenly: close enough. */
function cutTime(pieces: [number, number][], style: JoinStyle, fast: number[] = []) {
  return (t: number) => {
    let at = 0;
    for (let i = 0; i < pieces.length; i++) {
      const [x, y] = pieces[i];
      const th = through(y - x, fast[i] ?? 0);
      const len = th
        ? throughLen(th)
        : style === "cut"
          ? y - x
          : outLen(sides(y - x, i > 0 && !fast[i - 1], i < pieces.length - 1 && !fast[i + 1], style));
      if (t < y) return at + Math.max(0, t - x) * (len / Math.max(0.001, y - x));
      at += len;
    }
    return at;
  };
}

/** What a hidden part's screen says, and whether its sound is off too. */
type HideOpts = { text: string; quiet: boolean };
const HIDE_TEXTS = ["Private moment", "Alt-tabbed"];
/** The splits, and by part: cut out, sped through, the speed picked, sped through silently, hidden. */
type Cuts = [number[], number[], number[], Record<number, number>, number[], Record<number, HideOpts>];
/** What's kept by part, without part `i`. */
const without = <T,>(by: Record<number, T>, i: number): Record<number, T> => Object.fromEntries(Object.entries(by).filter(([k]) => Number(k) !== i));
/** The same after part `at` is split in two: both halves keep it, later parts move up one. */
const splitBy = <T,>(by: Record<number, T>, at: number): Record<number, T> =>
  Object.fromEntries(Object.entries(by).flatMap(([k, x]) => {
    const i = Number(k);
    return i < at ? [[i, x]] : i === at ? [[i, x], [i + 1, x]] : [[i + 1, x]];
  }));

/** How the kept parts were last joined (hard cut or a speed ramp), for the next clip too. */
let lastJoin: JoinStyle = "cut";

/** Playback speeds offered, slowest first. */
const SPEEDS = [0.25, 0.5, 1, 2, 4];
/** The speed last picked, so the next clip opens at it too (this session). */
let lastSpeed = 1;

/** The speeds as a fixed row of buttons: always in the same place, one click each. */
/**
 * Run `tick` once for each frame the playing video shows, or on every screen refresh
 * where the player can't say. Not every refresh when it can: on a 240 or 540 Hz screen
 * that's 4 to 9 times the work of a 60 fps clip, and each one makes the page draw a frame.
 * The video is looked up again each time, and a check every quarter second carries on
 * where no frame comes (a stall, or a new clip swapped the player). Returns a stop function.
 */
/** The blurred fill behind a fitted picture: the frame drawn tiny (and blurred and darkened
 * by CSS), kept up with the video. Drawing 48 pixels a frame costs next to nothing. */
function FitBlur({ video, ratio }: { video: React.RefObject<HTMLVideoElement | null>; ratio: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(
    () =>
      everyVideoFrame(
        () => video.current,
        () => {
          const v = video.current, c = canvas.current;
          if (!v || !c || v.readyState < 2 || !v.videoWidth || !v.videoHeight) return;
          const g = c.getContext("2d");
          if (!g) return;
          const s = Math.max(c.width / v.videoWidth, c.height / v.videoHeight);
          const [dw, dh] = [v.videoWidth * s, v.videoHeight * s];
          g.drawImage(v, (c.width - dw) / 2, (c.height - dh) / 2, dw, dh);
        },
      ),
    [video],
  );
  return <canvas ref={canvas} className="fit-blur-bg" width={48} height={Math.max(8, Math.round(48 / ratio))} aria-hidden="true" />;
}

function everyVideoFrame(video: () => HTMLVideoElement | null, tick: () => void): () => void {
  let stopped = false;
  let raf = 0;
  let frame: { v: HTMLVideoElement; id: number } | null = null;
  let watchdog = 0;
  const run = () => {
    if (stopped) return;
    window.clearTimeout(watchdog);
    if (frame) frame.v.cancelVideoFrameCallback(frame.id);
    frame = null;
    tick();
    next();
  };
  const next = () => {
    if (stopped) return;
    const v = video();
    if (v && typeof v.requestVideoFrameCallback === "function") {
      frame = { v, id: v.requestVideoFrameCallback(run) };
      watchdog = window.setTimeout(run, 250);
    } else raf = requestAnimationFrame(run);
  };
  next();
  return () => {
    stopped = true;
    cancelAnimationFrame(raf);
    window.clearTimeout(watchdog);
    if (frame) frame.v.cancelVideoFrameCallback(frame.id);
  };
}

/** The mouse has stopped: now the exact frame (ms). */
const PREVIEW_REST = 140;
/** A drag that stops for this long (ms) has the player itself go there. */
const DRAG_REST = 120;
/** At least this long between two frames while it moves (ms). */
const PREVIEW_GAP = 120;

/**
 * The frame under the mouse on the timeline or the player's seek bar: a muted copy of the
 * player that seeks wherever you point, one seek at a time, then the latest spot.
 *
 * Getting to an exact frame means decoding everything since the keyframe before it (up to
 * a second of 1080p60), and doing that non-stop made the clip you're watching freeze. So
 * while the mouse moves it shows the start of that second, where Hindsight's clips have a
 * keyframe, a few times a second; the exact frame comes once the mouse rests.
 */
function SeekPreview({ src, crossOrigin, at }: { src?: string; crossOrigin?: "anonymous"; at: number }) {
  const v = useRef<HTMLVideoElement>(null);
  const busy = useRef(false);
  const want = useRef(at);
  const moved = useRef(0);
  const last = useRef(-Infinity);
  const timer = useRef(0);
  const go = useRef(() => {});
  go.current = () => {
    clearTimeout(timer.current);
    const el = v.current;
    // (Carries on when the seek is done, or when its details are in.)
    if (!el || busy.current || el.readyState < 1) return;
    const now = performance.now();
    const resting = now - moved.current >= PREVIEW_REST;
    const gap = last.current + PREVIEW_GAP - now;
    const to = resting ? want.current : Math.floor(want.current) + 0.02;
    if (!resting && gap > 0) {
      timer.current = window.setTimeout(() => go.current(), gap);
      return;
    }
    if (Math.abs(el.currentTime - to) > 0.01) {
      busy.current = true;
      last.current = now;
      el.currentTime = to;
    } else if (!resting) timer.current = window.setTimeout(() => go.current(), moved.current + PREVIEW_REST - now);
  };
  useEffect(() => {
    want.current = at;
    moved.current = performance.now();
    go.current();
  }, [at]);
  useEffect(() => {
    const el = v.current;
    // (React runs effects twice while developing: the cleanup below took it away.)
    if (el && src && !el.getAttribute("src")) el.src = src;
    return () => {
      clearTimeout(timer.current);
      busy.current = false;
      // Its decoder goes now, not whenever memory is next tidied: each visit to the
      // timeline makes a new one.
      el?.removeAttribute("src");
      el?.load();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return (
    <video
      ref={v}
      className="fs-frame"
      src={src}
      crossOrigin={crossOrigin}
      muted
      playsInline
      preload="metadata"
      aria-hidden="true"
      onLoadedMetadata={() => go.current()}
      onSeeked={() => {
        busy.current = false;
        go.current();
      }}
    />
  );
}

/**
 * What's under the mouse on the timeline or seek bar. From the clip's ready-made frames
 * (clipFrames.ts), so it keeps up with the mouse and the player isn't slowed. Until those
 * are there it's the video itself, but not while you drag: the player shows that spot
 * then, and two of them decoding slowed both.
 */
function HoverFrame({ frames, src, crossOrigin, at, held }: { frames: ClipFrames | null; src?: string; crossOrigin?: "anonymous"; at: number; held: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const shower = useRef<Shower | null>(null);
  useEffect(() => {
    if (!frames || !canvas.current) return;
    const s = (shower.current = new Shower(frames, canvas.current));
    return () => {
      s.stop();
      shower.current = null;
    };
  }, [frames]);
  useEffect(() => shower.current?.show(at), [at, frames]);
  if (frames) return <canvas ref={canvas} className="fs-frame" aria-hidden="true" />;
  return held ? null : <SeekPreview src={src} crossOrigin={crossOrigin} at={at} />;
}

function SpeedPicker({ speed, onPick, dark = false }: { speed: number; onPick: (r: number) => void; dark?: boolean }) {
  return (
    <span className={`transport-pill speed-pick ${dark ? "dark" : ""}`} role="radiogroup" aria-label="Playback speed">
      {SPEEDS.map((r) => (
        <button
          key={r}
          role="radio"
          aria-checked={speed === r}
          className={`speed ${speed === r ? "on" : ""}`}
          title={`Play at ${r}× (< and > change speed)`}
          onClick={() => onPick(r)}
        >
          {r}×
        </button>
      ))}
    </span>
  );
}

/** Time ruler under the timeline: small ticks plus labelled bigger ones, spaced to fit the clip. */
function Ruler({ duration, onPointerDown }: { duration: number; onPointerDown: (e: React.PointerEvent) => void }) {
  if (!duration) return <div className="ruler" />;
  const { major, minor } = rulerSteps(duration);
  const ticks: { t: number; big: boolean }[] = [];
  const n = Math.floor(duration / minor + 1e-6);
  for (let i = 0; i <= n; i++) {
    const t = i * minor;
    ticks.push({ t, big: Math.abs(t / major - Math.round(t / major)) < 1e-6 });
  }
  return (
    <div className="ruler" onPointerDown={onPointerDown} aria-hidden="true">
      {ticks.map(({ t, big }) => (
        <span key={t} className={`tick ${big ? "big" : ""}`} style={{ left: `${(t / duration) * 100}%` }}>
          {/* Skip a label that would crowd the clip's end. */}
          {big && (duration - t) / duration > 0.04 && <em>{rulerLabel(t)}</em>}
        </span>
      ))}
      <span className="tick big end" style={{ left: "100%" }}>
        <em>{rulerLabel(duration)}</em>
      </span>
    </div>
  );
}

/** The app window, or null in the browser preview. */
function appWindow() {
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
}

function PickerCard({ clip, onOpen }: { clip: ClipFile; onOpen: (p: string) => void }) {
  const thumb = useThumb(clip.path, clip.modified);
  const when = new Date(clip.modified).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  return (
    <button className="card" onClick={() => onOpen(clip.path)}>
      <div className="thumb">
        {thumb && <img src={thumb} alt="" loading="lazy" />}
        <div className="thumb-play" aria-hidden="true">{Icon.play}</div>
      </div>
      <div className="card-title">{clip.name}</div>
      <div className="card-meta">
        <GameIcon name={clip.folder} size={14} />
        {clip.folder} · {when} · {fmtSize(clip.size)}
      </div>
    </button>
  );
}

import { StreamersPanel } from "./Streamers";
import { fightsOf } from "./fights";

export function Studio({
  path,
  clips,
  onOpen,
  onSeeInClips,
  onDone,
  onDelete,
  settings,
  update,
  onBack,
  beside,
  onStep,
  backLabel = "Clips",
  uploads,
  links,
  onShare,
  health,
  onFixReplay,
  onRescued,
  movedFrom = null,
  onSavedElsewhere,
  onSpoiler,
  auto = null,
  onKeepAuto,
  onDeleteAuto,
  onMoveTo,
}: {
  /** Move clips into a game folder (as in Clips); true when it worked */
  onMoveTo?: (paths: string[], folder: string) => Promise<boolean>;
  /** Set when the open clip is an auto clip still waiting to be kept or deleted */
  auto?: AutoClip | null;
  onKeepAuto?: (clips: AutoClip[]) => Promise<Kept>;
  onDeleteAuto?: (clips: AutoClip[]) => Promise<void>;
  /** Mark (true) or unmark clips as spoilers */
  onSpoiler?: (paths: string[], on: boolean) => void;
  /** A save finished (or failed) after you moved on to another clip or page: tell you without taking you back. */
  onSavedElsewhere?: (text: string, out: string | null, err?: boolean) => void;
  /** This clip was open from that path until its copy on this PC was freed up: keep your place. */
  movedFrom?: string | null;
  health?: Health;
  onFixReplay?: (path: string) => void;
  onRescued?: (path: string) => void;
  onShare?: (r: ShareRequest) => void;
  uploads?: Record<string, UploadProgress>;
  links?: Record<string, Upload[]>;
  path: string | null;
  clips: ClipFile[] | null;
  onBack: () => void;
  /** The clips before and after this one in the list it was opened from */
  beside: [string | null, string | null];
  onStep: (path: string) => void;
  /** The page Back goes to (where the clip was opened from) */
  backLabel?: string;
  onOpen: (path: string) => void;
  /** An MP3 just saved: to its card on the Clips page. */
  onSeeInClips: (path: string) => void;
  onDone: () => void;
  onDelete: (paths: string[]) => Promise<boolean>;
  settings: Settings | null;
  update: (p: Partial<Settings>) => Promise<void>;
}) {
  // A clip only on the NAS can't be replaced: a network folder has no Recycle Bin.
  const onNetwork = !!path && (path.startsWith("\\\\") || clips?.find((c) => c.path === path)?.location === "nas");
  // A clip in your NAS folder can be replaced: the original is set aside on the NAS for 30 days.
  const inNas = !!path && inNasFolder(settings, path);
  const noReplace = onNetwork && !inNas;
  const replace = !!settings?.replaceOriginalOnEdit && !noReplace;
  const [reload, setReload] = useState(0);
  const video = useRef<HTMLVideoElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [ar, setAr] = useState(16 / 9);
  // Shown in the player until the first frame is decoded (no black box while a clip loads).
  const openClip = (clips ?? []).find((c) => c.path === path);
  const poster = useThumb(path ?? "", auto ? "" : (openClip?.modified ?? 0));
  // …and only until then: left on, the player keeps showing it until the first play, and it's
  // a small picture stretched over the whole player.
  const [drawn, setDrawn] = useState<string | null>(null);
  // Theater hides the editing panel, so it lasts for this visit only (it used to
  // be remembered, and one stray "T" left every clip opening without its tools).
  const [theater, setTheater] = useState(!settings?.showStudioTools);
  // In a narrow window the side panel moves under the video, as tabs, so the
  // video keeps the full width.
  const studioRef = useRef<HTMLDivElement>(null);
  const sideRef = useRef<HTMLElement>(null);
  const [narrow, setNarrow] = useState(false);
  const [sideTab, setSideTab] = useState<SideTab>("save");
  useEffect(() => {
    const el = studioRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => setNarrow(el.clientWidth < NARROW_AT));
    ro.observe(el);
    return () => ro.disconnect();
  });
  const group = (id: SideTab) => `side-group ${narrow && sideTab !== id ? "off" : ""}`;
  // An MP3: no picture, so no crop, Short, speed changes, seek pictures, sharing or video exports.
  const soundFile = !!path && /\.mp3$/i.test(path);
  useEffect(() => {
    try {
      localStorage.removeItem("rewind.theater");
    } catch {
      /* nothing to forget */
    }
  }, []);
  // Overlay controls: shown while the pointer moves over the video, hidden after a moment of stillness.
  const [hover, setHover] = useState(false);
  const [active, setActive] = useState(false);
  const idle = useRef<number | undefined>(undefined);
  // While the pointer rests on the controls they stay up: hiding them under a still
  // mouse made the next click land on the video (pause) instead of the timeline.
  const onBar = useRef(false);
  const poke = useCallback(() => {
    setActive(true);
    window.clearTimeout(idle.current);
    const hide = () => {
      if (onBar.current) idle.current = window.setTimeout(hide, 2200);
      else setActive(false);
    };
    idle.current = window.setTimeout(hide, 2200);
  }, []);
  useEffect(() => () => window.clearTimeout(idle.current), []);
  const [info, setInfo] = useState<Probe | null>(null);
  const [duration, setDuration] = useState(0);
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [volume, setVolumeState] = useState(() => loadNumber("rewind.volume", 1));
  const [muted, setMutedState] = useState(() => loadNumber("rewind.muted", 0) === 1);
  const setVolume = useCallback((v: number) => {
    const clamped = Math.round(Math.min(1, Math.max(0, v)) * 100) / 100;
    setVolumeState(clamped);
    if (clamped > 0) setMutedState(false); // turning it up unmutes, like most players
    save("rewind.volume", clamped);
  }, []);
  const toggleMute = useCallback(() => setMutedState((m) => !m), []);
  // A brief "Volume 60%" over the video when the wheel or ↑ ↓ change it.
  const [volFlash, setVolFlash] = useState<number | null>(null);
  const flashTimer = useRef<number | undefined>(undefined);
  const nudgeVolume = useCallback(
    (by: number) => {
      const v = Math.round(Math.min(1, Math.max(0, (muted ? 0 : volume) + by)) * 100) / 100;
      setVolume(v);
      if (v === 0) setMutedState(true);
      setVolFlash(v);
      window.clearTimeout(flashTimer.current);
      flashTimer.current = window.setTimeout(() => setVolFlash(null), 900);
    },
    [muted, volume, setVolume],
  );
  useEffect(() => save("rewind.muted", muted ? 1 : 0), [muted]);
  // The video element only plays the first audio track; other tracks (the
  // mic) play from their own <audio> elements, kept in sync with the video.
  const [tracks, setTracks] = useState<PreviewAudio | null>(null);
  const extraAudio = useRef<Map<number, HTMLAudioElement>>(new Map());
  const [trackVol, setTrackVol] = useState<Record<string, number>>(() => loadJson("rewind.trackVolume", {}));
  const [trackMuted, setTrackMuted] = useState<Record<string, boolean>>({});
  const tv = (title: string) => trackVol[title] ?? 1;
  const setTrack = (title: string, v: number) => {
    const next = { ...trackVol, [title]: Math.round(Math.min(1, Math.max(0, v)) * 100) / 100 };
    setTrackVol(next);
    saveJson("rewind.trackVolume", next);
    if (v > 0) setTrackMuted((m) => ({ ...m, [title]: false }));
  };
  // Audio edits for the saved file (per track: volume in dB, muted stretches), heard in the preview too.
  const [audioEdits, setAudioEdits] = useState<TrackEdit[]>([]);
  const [audioEditingOpen, setAudioEditingOpen] = useState(!!settings?.showAudioControls);
  useEffect(() => setAudioEditingOpen(!!settings?.showAudioControls), [path]);
  const [waves, setWaves] = useState<Waveform[] | null>(null);
  // Tracks without their background noise, made when first asked for. They play next to
  // the originals (one of the two muted), so switching between them is instant.
  const [cleaned, setCleaned] = useState<Record<number, { path: string; wave: Waveform }>>({});
  const cleaning = useRef(new Set<string>());
  useEffect(() => {
    setCleaned({});
    cleaning.current.clear();
  }, [path]);
  useEffect(() => {
    if (!path) return;
    audioEdits.forEach((e, i) => {
      if (!e.clean || cleaned[i] || cleaning.current.has(`${path}#${i}`)) return;
      cleaning.current.add(`${path}#${i}`);
      api
        .cleanTrack(path, i)
        .then((c) => cleaning.current.delete(`${path}#${i}`) && setCleaned((all) => ({ ...all, [i]: c })))
        .catch((err) => {
          if (!cleaning.current.delete(`${path}#${i}`)) return;
          setAudioEdits((all) => all.map((x, k) => (k === i ? { ...x, clean: false } : x)));
          setResult({ text: `Couldn't remove the noise: ${errText(err)}`, err: true });
        });
    });
  }, [path, audioEdits, cleaned]);
  const audioEdited = hasAudioEdits(audioEdits);
  const editsForSave = audioEdited ? audioEdits : undefined;
  const [audioOnly, setAudioOnly] = useState("all");
  const [healOpen, setHealOpen] = useState(false);
  // Keep every element's volume in step (also after it remounts for a new clip).
  const applyVolumes = useRef(() => {});
  applyVolumes.current = () => {
    const v = video.current;
    const now = v?.currentTime ?? 0;
    const allMuted = muted || volume === 0 || quietAt.current.some(([x, y]) => now >= x && now < y);
    const gain = (i: number) => Math.pow(10, (audioEdits[i]?.gainDb ?? 0) / 20);
    // A + dB edit plays louder than 100% right away (boost.ts), not only once saved.
    if (v) {
      const first = tracks?.firstTitle ?? "Game";
      setLevel(v, volume * tv(first) * gain(0), allMuted || !!trackMuted[first] || isMutedAt(audioEdits[0], now));
    }
    tracks?.extra.forEach((t) => {
      const a = extraAudio.current.get(t.index);
      const quiet = allMuted || !!trackMuted[t.title] || isMutedAt(audioEdits[t.index], now);
      const c = audioEdits[t.index]?.clean ? extraAudio.current.get(cleanKey(t.index)) : undefined;
      if (a) setLevel(a, volume * tv(t.title) * gain(t.index), quiet || !!c);
      const other = c ?? extraAudio.current.get(cleanKey(t.index));
      if (other) setLevel(other, volume * tv(t.title) * gain(t.index), quiet || !c);
    });
  };
  useEffect(() => applyVolumes.current());
  // Muted stretches start and stop on the frame while playing, not at the next time update.
  useEffect(() => {
    if (!playing || !audioEdits.some((e) => e.mutes.length)) return;
    return everyVideoFrame(() => video.current, () => applyVolumes.current());
  }, [playing, audioEdits]);
  // Mirror play / pause / seek / speed from the video onto the extra tracks,
  // and nudge them back if they drift more than ~60 ms.
  const syncExtra = useCallback((hard = false) => {
    const v = video.current;
    if (!v) return;
    extraAudio.current.forEach((a) => {
      if (hard || Math.abs(a.currentTime - v.currentTime) > 0.06) a.currentTime = v.currentTime;
      a.playbackRate = v.playbackRate;
      if (v.paused && !a.paused) a.pause();
      if (!v.paused && a.paused) a.play().catch(() => {});
    });
  }, []);
  // Playback speed (0.25× to 4×): kept while you move between clips this session.
  const [speed, setSpeedState] = useState(() => lastSpeed);
  const speedRef = useRef(speed);
  const setSpeed = useCallback(
    (r: number) => {
      lastSpeed = r;
      speedRef.current = r;
      setSpeedState(r);
      const v = video.current;
      // While the picture is held for fast playback, the new speed takes over when it's let go.
      if (v && !press.current?.held) {
        v.playbackRate = r;
        syncExtra();
      }
    },
    [syncExtra],
  );
  const stepSpeed = useCallback((dir: number) => {
    const i = SPEEDS.indexOf(speedRef.current);
    setSpeed(SPEEDS[Math.max(0, Math.min(SPEEDS.length - 1, (i < 0 ? 2 : i) + dir))]);
  }, [setSpeed]);
  // Marked as a spoiler: covered (and kept from playing) until clicked.
  const spoiler = useSpoiler(path ?? "");
  const tagsHere = useTags().of(path ?? "");
  const saveButton = useRef<HTMLButtonElement>(null);
  // What the edit was when it was last saved (as a copy, the edits stay on screen).
  const savedSig = useRef<string | null>(null);
  const sigNow = useRef("");
  studioUnsaved.current = false;
  useEffect(() => () => void (studioUnsaved.current = false), []);
  // A menu left open for the clip before closes when another clip opens.
  useEffect(() => closeTagMenu, [path]);
  useEffect(() => {
    const v = video.current;
    if (!spoiler.hidden || !v) return;
    v.pause();
    const stay = () => v.pause();
    v.addEventListener("play", stay);
    return () => v.removeEventListener("play", stay);
  }, [spoiler.hidden, path, reload]);
  const [range, setRange] = useState<[number, number]>([0, 0]);
  // Which file the player failed on. Tied to the path, so an error from the
  // previous clip can't show up on the next one.
  const [playErrorFor, setPlayErrorFor] = useState<string | null>(null);
  const playError = !!path && playErrorFor === path;
  // Did the player show a picture for this file? A codec WebView2 can't decode (HEVC
  // without Microsoft's HEVC Video Extensions) raises no error: it plays the sound over
  // a black picture, with a 0×0 size. Then the sound keeps playing while an H.264 copy
  // is made (scrub.rs, on the GPU, usually seconds; often made ahead while the PC was
  // idle), and the picture swaps in where you are. Only if that fails is it an error.
  // `copy`: what loaded was that copy (says nothing about the original's codec).
  const [picture, setPicture] = useState<{ path: string; ok: boolean; copy: boolean } | null>(null);
  const missing = playError && picture?.path === path && !picture.ok ? info?.codec.toLowerCase() : undefined;
  useEffect(() => {
    if (!path || !info || !info.width || picture?.path !== path || picture.copy) return;
    const codec = info.codec.toLowerCase();
    if (codec === "hevc" || codec === "av1") api.reportPlayback(codec, picture.ok).catch(() => {});
    if (picture.ok) return;
    let alive = true;
    setSmooth((s) => (s && s.for === path && s.copy ? s : { for: path, copy: null, pct: s?.for === path ? (s.pct ?? 0) : 0, picture: true }));
    api
      .smoothCopy(path, true)
      .then((copy) => {
        if (!alive) return;
        if (!copy) return setPlayErrorFor(path);
        switchToCopy(path, copy, true);
      })
      .catch(() => alive && setPlayErrorFor(path));
    return () => {
      alive = false;
    };
  }, [picture, info, path]);
  const retried = useRef<string | null>(null);
  const [jobState, setJob] = useState<Job>(null);
  // Only the clip being saved shows its save; another clip you open is free to edit.
  // Left the clip and came back while it saves? This editor didn't start that save, so
  // it follows the app-wide one (the same one its library card shows) to the end.
  const shared = useJob(path ?? "");
  const job: Job =
    jobState && jobState.for === path
      ? jobState
      : shared
        ? { id: -1, for: path, label: shared.label, pct: shared.pct ?? undefined }
        : null;
  // When a save this editor was only following ends, show the clip as saved.
  const following = !(jobState && jobState.for === path) && !!shared;
  const wasFollowing = useRef<string | null>(null);
  useEffect(() => {
    if (wasFollowing.current != null && wasFollowing.current === path && !following) setReload((k) => k + 1);
    wasFollowing.current = following ? path : null;
  }, [following, path]);
  // Counts up one by one rather than jumping (see smoothPct).
  // The save button fills steadily (see useFlowPct), not in ffmpeg's jumps.
  // The save button glides (see useGlidePct) instead of counting up in ffmpeg's jumps.
  const jobFill = useGlidePct(job ? (job.pct ?? 0) : null);
  const jobPct = jobFill == null ? null : Math.floor(jobFill);
  const jobFillNow = useRef(jobFill);
  jobFillNow.current = jobFill;
  const jobSeq = useRef(0);
  // The Save button's job (not an export): your edits are in it, so leaving loses nothing.
  const savingJob = useRef(0);
  // While a job runs you can watch and leave, but not edit.
  const busyNow = useRef(false);
  const openPath = useRef(path);
  openPath.current = path;
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const [result, setResult] = useState<Result>(null);
  // The File section's folder and collections: picking a folder or collection, and the
  // "are you sure?" before moving the clip or taking it out of a collection.
  const [movePick, setMovePick] = useState(false);
  const [collectPick, setCollectPick] = useState(false);
  const [sure, setSure] = useState<{ title: string; body: string; yes: string; run: () => void } | null>(null);
  // After a move the clip has a new path: open it there once the list has it.
  const [movedTo, setMovedTo] = useState<{ name: string; folder: string; from: string } | null>(null);
  useEffect(() => {
    if (!movedTo) return;
    const there = clips?.find((c) => c.path !== movedTo.from && c.name === movedTo.name && c.folder.toLowerCase() === movedTo.folder.toLowerCase());
    if (there) {
      setMovedTo(null);
      onOpen(there.path);
    }
  }, [clips, movedTo, onOpen]);
  const [targetMb, setTargetMb] = useState(20);
  // Crop: the box over the video (fractions of the frame), whether it's being
  // edited, and its locked shape (null = free).
  const [crop, setCrop] = useState<Crop | null>(null);
  const [cropping, setCropping] = useState(false);
  const [cropRatio, setCropRatio] = useState<number | null>(null);
  // Cutting parts out: where the clip is split (seconds), which parts are cut out
  // (by index, 0 = before the first split), and the steps back for Undo.
  const [splits, setSplits] = useState<number[]>([]);
  const [cutOut, setCutOut] = useState<number[]>([]);
  const cutHistory = useRef<Cuts[]>([]);
  // Parts sped through (played fast, about 1.5 s) instead of cut out.
  const [fastOut, setFastOut] = useState<number[]>([]);
  // The speed picked for a sped-through part (by part); without one it's autoSpeed's.
  const [speedPick, setSpeedPick] = useState<Record<number, number>>({});
  // Sped-through parts played without their sound (by part).
  const [quietOut, setQuietOut] = useState<number[]>([]);
  // Parts hidden behind a plain screen (by part), and those screens over the player.
  const [hideOut, setHideOut] = useState<Record<number, HideOpts>>({});
  const covers = useRef<HTMLDivElement>(null);
  const showCover = (t: number) => {
    let on = false;
    for (const el of covers.current?.children ?? []) {
      const { s, e } = (el as HTMLElement).dataset;
      const here = t >= Number(s) - 0.02 && t < Number(e);
      (el as HTMLElement).style.visibility = here ? "visible" : "hidden";
      on ||= here;
    }
    wrap.current?.classList.toggle("covered", on);
  };
  // Where the silent parts are in the clip while previewing, so they're heard silent too.
  const quietAt = useRef<[number, number][]>([]);
  const [saveApart, setSaveApart] = useState(false);
  // The kept parts joined with hard cuts, or with speed ramps (ramp.ts).
  const [joinStyle, setJoinStyleState] = useState<JoinStyle>(() => lastJoin);
  const [shortOpen, setShortOpen] = useState(false);
  const setJoinStyle = (j: JoinStyle) => {
    lastJoin = j;
    setJoinStyleState(j);
  };

  // Where you were in the clip, for when it carries on from its NAS copy.
  const snap = useRef<{ path: string | null; time: number; playing: boolean; range: [number, number]; edits: TrackEdit[]; crop: Crop | null; cuts: Cuts } | null>(null);
  const resume = useRef<{ path: string; time: number; playing: boolean } | null>(null);
  // Smooth scrubbing (scrub.rs): a clip with keyframes far apart plays from a copy
  // with one every half second. The original plays while the copy is made, then the
  // player switches over where you are. Trims, saves and exports still use the original.
  // `picture`: the copy is there because the player can't show the original's video.
  const [smooth, setSmooth] = useState<{ for: string; copy: string | null; pct: number | null; err?: string; picture?: boolean } | null>(null);
  const smoothNow = useRef(smooth);
  smoothNow.current = smooth;
  /** Play `copy` from here on, carrying on where the player is (once, whoever asked first). */
  const switchToCopy = (forPath: string, copy: string, picture?: boolean) => {
    const s = smoothNow.current;
    if (s?.for === forPath && s.copy === copy) return;
    const v = video.current;
    if (v) resume.current = { path: forPath, time: v.currentTime, playing: !v.paused };
    setSmooth((p) => ({ for: forPath, copy, pct: null, picture: picture || (p?.for === forPath && p.picture) }));
  };
  const waitingPicture = !!path && smooth?.for === path && !!smooth.picture && !smooth.copy;
  const copyPct = useSmoothPct(smooth?.for === path && !smooth.copy ? smooth.pct : null);
  const listed = (clips ?? []).find((c) => c.path === path)?.modified ?? 0;
  // An auto clip just kept opens here a moment before it's in the list: the date it then
  // gets is no change to the file, so the player doesn't load it again.
  const late = useRef<{ path: string | null; same: number | null }>({ path: null, same: null });
  if (late.current.path !== path) late.current = { path, same: listed ? -1 : null };
  else if (late.current.same == null && listed) late.current.same = listed;
  const clipModified = listed === late.current.same ? 0 : listed;
  // What the player plays: the clip, or its preview copy.
  const playSrc = path ? mediaSrc(smooth?.for === path && smooth.copy ? smooth.copy : path, `${clipModified}-${reload}`) : undefined;
  // A clip that loads very quickly has its first frame before React listens for it.
  useEffect(() => {
    const v = video.current;
    if (v?.videoWidth && v.readyState >= 2) setDrawn(`${path}#${reload}`);
  }, [path, reload, playSrc]);
  // The same clip loads again after a save replaced it, when the library sees the new
  // file, and when the scrubbing copy is remade. Each time it carries on from where you
  // were (still playing), and the last frame stays up until the new one is there, so
  // watching it doesn't flash or start over.
  const hold = useRef<HTMLCanvasElement>(null);
  const holdTimer = useRef(0);
  const holdUntilSeek = useRef(false);
  const holdFrame = (v: HTMLVideoElement) => {
    const c = hold.current;
    if (!c || !v.videoWidth || v.readyState < 2) return;
    try {
      c.width = v.videoWidth;
      c.height = v.videoHeight;
      c.getContext("2d")?.drawImage(v, 0, 0);
    } catch {
      return;
    }
    c.classList.add("on");
    window.clearTimeout(holdTimer.current);
    holdTimer.current = window.setTimeout(() => c.classList.remove("on"), 3000);
  };
  const letGo = () => {
    holdUntilSeek.current = false;
    window.clearTimeout(holdTimer.current);
    hold.current?.classList.remove("on");
  };
  const lastSrc = useRef<{ path: string | null; src: string | undefined }>({ path: null, src: undefined });
  if (path && playSrc && lastSrc.current.path === path && lastSrc.current.src !== playSrc) {
    // Read before the player is handed the new file (it starts again from 0:00 then).
    const v = video.current;
    if (v && v.readyState >= 1) {
      if (resume.current?.path !== path) resume.current = { path, time: v.currentTime, playing: !v.paused };
      holdFrame(v);
    }
  }
  lastSrc.current = { path, src: playSrc };
  useEffect(() => {
    if (!path) return;
    let alive = true;
    setSmooth({ for: path, copy: null, pct: null });
    const un = listen<{ path: string; pct: number }>("scrub-progress", (e) => {
      if (alive && e.payload.path === path) setSmooth((s) => (s && s.for === path && !s.copy ? { ...s, pct: e.payload.pct } : s));
    });
    // Only once the picture shows (or after 2 s): checking the keyframes reads up to 30 s
    // of the clip, and making the copy reads all of it, which slowed the player's start
    // when they ran together (the NAS most of all).
    let started = false;
    const go = () => {
      if (started || !alive) return;
      started = true;
      api
        .smoothCopy(path)
        .then((copy) => {
          if (!alive) return;
          if (copy) switchToCopy(path, copy);
          else setSmooth((s) => (s && s.for === path && s.picture ? s : { for: path, copy: null, pct: null }));
        })
        .catch((e) => alive && setSmooth((s) => (s && s.for === path && s.picture ? s : { for: path, copy: null, pct: null, err: errText(e) })));
    };
    const v = video.current;
    v?.addEventListener("loadeddata", go);
    const fallback = window.setTimeout(go, 2000);
    return () => {
      alive = false;
      v?.removeEventListener("loadeddata", go);
      window.clearTimeout(fallback);
      un.then((f) => f());
    };
  }, [path, clipModified]);
  useEffect(() => {
    const was = movedFrom && snap.current?.path === movedFrom ? snap.current : null;
    setInfo(null);
    setPlayErrorFor(null);
    setResult((r) => (r?.on === path ? r : null));
    setTime(was?.time ?? 0);
    setRange(was?.range ?? [0, 0]);
    setSplits(was?.cuts[0] ?? []);
    setCutOut(was?.cuts[1] ?? []);
    setFastOut(was?.cuts[2] ?? []);
    setSpeedPick(was?.cuts[3] ?? {});
    setQuietOut(was?.cuts[4] ?? []);
    setHideOut(was?.cuts[5] ?? {});
    if (!was) cutHistory.current = [];
    setDuration(0);
    setTracks(null);
    setAudioEdits(was?.edits ?? []);
    setWaves(null);
    setCrop(was?.crop ?? null);
    if (was?.crop?.fit) setCropRatio(was.crop.fit.ratio);
    setCropping(false);
    // Kept through a retry of the same clip (the player reloads once on a load hiccup).
    if (was && path) resume.current = { path, time: was.time, playing: was.playing };
    else if (resume.current?.path !== path) resume.current = null;
    if (!path) return;
    let alive = true;
    // On a hard drive, reading the file for the waveform and the extra audio
    // tracks at the same time as the video made opening a clip take seconds.
    // The picture comes first; the rest follows once it shows (or soon after).
    let started = false;
    const rest = () => {
      if (started || !alive) return;
      started = true;
      api
        .clipWaveforms(path)
        .then((w) => alive && setWaves(w))
        .catch(() => alive && setWaves([]));
      api
        .previewAudio(path)
        .then((t) => {
          if (!alive) return;
          setTracks(t);
          // A track that's the others already mixed (Medal's "All Audio") starts muted
          // here, or the game and mic play twice. Saves leave it out too.
          const mixTitle = t.mix == null ? null : t.mix === 0 ? t.firstTitle : t.extra.find((x) => x.index === t.mix)?.title;
          if (mixTitle) setTrackMuted((m) => ({ ...m, [mixTitle]: true }));
        })
        // Only the preview of the other tracks is lost; editing them still works.
        .catch(() => alive && setTracks({ firstTitle: "Game audio", extra: [] }));
    };
    const v = video.current;
    const onReady = () => rest();
    v?.addEventListener("loadeddata", onReady);
    const fallback = window.setTimeout(rest, 1500);
    api
      .probe(path, String(reload), true)
      .then((p) => {
        // Probes can queue behind thumbnails: ignore one for a clip that's no longer open.
        if (!alive) return;
        setInfo(p);
        setDuration((d) => d || p.duration);
        setRange((r) => (r[1] ? r : [0, p.duration]));
      })
      .catch(() => {});
    return () => {
      alive = false;
      v?.removeEventListener("loadeddata", onReady);
      window.clearTimeout(fallback);
    };
  }, [path, reload]);
  useEffect(() => {
    // Once the file is gone (freed up) the player has already reset: keep the last good place.
    if (path && clips && !auto && !clips.some((c) => c.path === path)) return;
    snap.current = { path, time: video.current?.currentTime ?? time, playing, range, edits: audioEdits, crop, cuts: [splits, cutOut, fastOut, speedPick, quietOut, hideOut] };
    showCover(video.current?.currentTime ?? time);
  });

  // Seeking: one seek at a time, always to the newest spot. Setting currentTime
  // while a seek is still decoding cancels it, so a fast drag used to show only
  // the odd keyframe; waiting for each seek to land shows ~40 real frames a second.
  const pendingSeek = useRef<number | null>(null);
  const scrubbing = useRef(false);
  const resumeAfterScrub = useRef(false);
  // The clip's own kills and deaths, noted in the file (autoclip.rs's KILLS_TAG). An auto clip's
  // kills come from Auto clips while it waits there.
  const [killsFor, setKillsFor] = useState<{ path: string; kills: number[]; deaths: number[] } | null>(null);
  const autoKills = auto?.kills;
  const [matchMoments, setMatchMoments] = useState<{ path: string; list: MatchMoment[] } | null>(null);
  const [matchStrip, setMatchStrip] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (!path) return;
    if (autoKills) setKillsFor({ path, kills: autoKills, deaths: [] });
    let alive = true;
    api
      .clipKills(path)
      .then(([kills, deaths]) => alive && setKillsFor({ path, kills: autoKills ?? kills, deaths }))
      .catch(() => alive && setKillsFor({ path, kills: autoKills ?? [], deaths: [] }));
    return () => {
      alive = false;
    };
  }, [path, autoKills, clipModified]);
  // The keys noted with it, and the corner they're drawn in (null: not drawn). With "Show keys on clips" on, they show without asking.
  const [keysFor, setKeysFor] = useState<{ path: string; keys: KeySpan[] } | null>(null);
  const [keysAt, setKeysAt] = useState<{ path: string; at: "left" | "right" | null } | null>(null);
  const clipKeys = keysFor?.path === path ? keysFor.keys : [];
  const keysSide = !clipKeys.length ? null : keysAt?.path === path ? keysAt.at : settings?.showKeys ? "left" : null;
  // With it on, a clip without any says why ("No keys").
  const noKeys = !!settings?.showKeys && keysFor?.path === path && !clipKeys.length;
  const [whyNoKeys, setWhyNoKeys] = useState<string | null>(null);
  useEffect(() => {
    if (!path || /\.mp3$/i.test(path)) return;
    let alive = true;
    api
      .clipKeys(path)
      .then((keys) => alive && setKeysFor({ path, keys }))
      .catch(() => alive && setKeysFor(null));
    return () => {
      alive = false;
    };
  }, [path, clipModified]);
  // The clip's ready-made frames, once it has had a moment to start (clipFrames.ts).
  const [framesFor, setFramesFor] = useState<{ path: string; frames: ClipFrames } | null>(null);
  const frames = framesFor && framesFor.path === path ? framesFor.frames : null;
  useEffect(() => {
    setFramesFor(null);
    if (!path || /\.mp3$/i.test(path)) return;
    let alive = true;
    const t = window.setTimeout(() => {
      loadFrames(path)
        .then((frames) => alive && frames && setFramesFor({ path, frames }))
        .catch(() => {
          /* the timeline goes by the video itself */
        });
    }, 1000);
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [path, clipModified]);
  // While you drag, those frames cover the player and keep up with the mouse. The player
  // itself only goes where the mouse rests or lets go, and the cover comes off once it's
  // there: each of its jumps can take half a second (see scrub.rs).
  const cover = useRef<HTMLCanvasElement>(null);
  const coverer = useRef<Shower | null>(null);
  const restTimer = useRef(0);
  const uncover = useCallback(() => {
    window.clearTimeout(restTimer.current);
    coverer.current?.hide();
  }, []);
  useEffect(() => {
    if (!frames || !cover.current) return;
    const s = (coverer.current = new Shower(frames, cover.current));
    return () => {
      window.clearTimeout(restTimer.current);
      s.stop();
      coverer.current = null;
    };
  }, [frames]);
  const seek = useCallback((t: number) => {
    const v = video.current;
    if (!v) return;
    const to = Math.max(0, Math.min(t, v.duration || t));
    setTime(to);
    if (scrubbing.current && coverer.current) {
      coverer.current.show(to);
      pendingSeek.current = null;
      restAt.current = to;
      window.clearTimeout(restTimer.current);
      restTimer.current = window.setTimeout(() => goThere.current(), DRAG_REST);
      return;
    }
    if (v.seeking) pendingSeek.current = to;
    else {
      pendingSeek.current = null;
      v.currentTime = to;
    }
  }, []);
  /** Where a drag got to that the player hasn't been sent to yet. */
  const restAt = useRef<number | null>(null);
  const goThere = useRef(() => {});
  goThere.current = () => {
    window.clearTimeout(restTimer.current);
    const v = video.current;
    const to = restAt.current;
    restAt.current = null;
    if (!v || to == null) return;
    if (v.seeking) pendingSeek.current = to;
    else v.currentTime = to;
  };
  const [held, setHeld] = useState(false);
  const beginScrub = () => {
    const v = video.current;
    if (!v || scrubbing.current) return;
    scrubbing.current = true;
    setHeld(true);
    resumeAfterScrub.current = !v.paused;
    v.pause();
  };
  const endScrub = () => {
    scrubbing.current = false;
    setHeld(false);
    goThere.current();
    // (If it never says it got there, the picture still comes back.)
    if (coverer.current) restTimer.current = window.setTimeout(uncover, 3000);
    const v = video.current;
    // Resume now if the last seek already landed; otherwise onSeeked resumes once it does.
    if (v && resumeAfterScrub.current && !v.seeking && pendingSeek.current == null) {
      resumeAfterScrub.current = false;
      v.play().catch(() => {});
    }
  };
  const onSeeked = () => {
    const v = video.current;
    if (!v) return;
    if (pendingSeek.current != null) {
      const to = pendingSeek.current;
      pendingSeek.current = null;
      v.currentTime = to;
      return;
    }
    // It's where the mouse is (not a spot it has already left).
    if (restAt.current == null) uncover();
    syncExtra(true);
    if (!scrubbing.current && resumeAfterScrub.current) {
      resumeAfterScrub.current = false;
      v.play().catch(() => {});
    }
  };

  const toggle = useCallback(() => {
    const v = video.current;
    if (!v) return;
    if (v.paused) {
      if (v.currentTime >= range[1] - 0.05) v.currentTime = range[0];
      v.play();
    } else v.pause();
  }, [range]);

  // Fullscreen: Hindsight's window goes fullscreen and the player covers it.
  // (Not the browser Fullscreen API, which embedded web views can refuse.)
  // Esc, F or the button leave it.
  const toggleFullscreen = useCallback(() => setFullscreen((f) => !f), []);
  const wasFullscreen = useRef(false);
  useEffect(() => {
    if (fullscreen === wasFullscreen.current) return;
    wasFullscreen.current = fullscreen;
    appWindow()?.setFullscreen(fullscreen).catch(() => {});
  }, [fullscreen]);
  useEffect(
    () => () => {
      if (wasFullscreen.current) appWindow()?.setFullscreen(false).catch(() => {});
    },
    [],
  );
  // One-time tips: each shows once ever (kept in settings, so an update never brings it
  // back), one at a time, never in the first moments of opening a clip, and using the
  // feature counts as seeing it. "tools": More tools (T); "audio": the folded audio
  // tracks; "hold": holding the picture for 2×.
  const tipsSeenHere = useRef(new Set<string>());
  const [tipsReady, setTipsReady] = useState(false);
  useEffect(() => {
    setTipsReady(false);
    const t = window.setTimeout(() => setTipsReady(true), 2500);
    return () => window.clearTimeout(t);
  }, [path]);
  const [holdReady, setHoldReady] = useState(false);
  useEffect(() => {
    if (!playing || holdReady) return;
    const t = window.setTimeout(() => setHoldReady(true), 4000);
    return () => window.clearTimeout(t);
  }, [playing, holdReady]);
  const [, setTipsTick] = useState(0);
  const tipSeen = (id: string) => tipsSeenHere.current.has(id) || !!settings?.tipsSeen?.includes(id);
  const markTip = (id: string) => {
    if (tipSeen(id)) return;
    tipsSeenHere.current.add(id);
    setTipsTick((n) => n + 1);
    update({ tipsSeen: [...new Set([...(settings?.tipsSeen ?? []), ...tipsSeenHere.current])] }).catch(() => {});
  };
  const markTipNow = useRef(markTip);
  markTipNow.current = markTip;
  // T or the button: either way More tools has been found, so its tip is done for good.
  const toggleTheater = useCallback(() => {
    markTipNow.current("tools");
    setTheater((t: boolean) => !t);
  }, []);
  const shareBox = useRef<HTMLDivElement>(null);
  const showShare = () => {
    markTip("tools");
    setTheater(false);
    setSideTab("share");
    window.setTimeout(() => shareBox.current?.scrollIntoView({ block: "start" }));
  };

  // Clicking the video (or Space) plays or pauses, and the new state's icon flashes
  // once in the middle, then goes: nothing stays over the picture while it plays.
  const [flash, setFlash] = useState<{ play: boolean; k: number } | null>(null);
  const tapTimer = useRef<number | undefined>(undefined);
  const tapToggle = useCallback(() => {
    const v = video.current;
    if (!v) return;
    setFlash({ play: v.paused, k: Date.now() });
    window.clearTimeout(tapTimer.current);
    tapTimer.current = window.setTimeout(() => setFlash(null), 650);
    toggle();
  }, [toggle]);
  useEffect(() => () => window.clearTimeout(tapTimer.current), []);

  // The picture: a click plays or pauses; holding the button down plays at 2× until
  // let go (then back as it was); two clicks only count as a double click (fullscreen)
  // when they're quick (under 250 ms) and in the same spot, so a fast pause-play doesn't.
  const [fast, setFast] = useState<number | null>(null);
  const press = useRef<{ held: boolean; wasPaused: boolean; rate: number; timer: number } | null>(null);
  const lastTap = useRef<{ t: number; x: number; y: number } | null>(null);
  const pictureDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget || e.button !== 0) return;
    try {
      e.currentTarget.setPointerCapture(e.pointerId); // let go outside the picture still ends the hold
    } catch {
      /* not a live pointer */
    }
    const v = video.current;
    const p = { held: false, wasPaused: !!v?.paused, rate: v?.playbackRate ?? 1, timer: 0 };
    p.timer = window.setTimeout(() => {
      const v = video.current;
      if (!v || press.current !== p) return;
      p.held = true;
      markTip("hold");
      // Twice the chosen speed: 2× normally, 4× when already at 2×.
      const r = Math.min(4, Math.max(2, speedRef.current * 2));
      v.playbackRate = r;
      if (v.paused) v.play().catch(() => {});
      syncExtra();
      setFast(r);
    }, 350);
    press.current = p;
  };
  const pictureUp = (e: React.PointerEvent<HTMLDivElement>, cancelled = false) => {
    const p = press.current;
    if (!p) return;
    press.current = null;
    window.clearTimeout(p.timer);
    if (p.held) {
      const v = video.current;
      if (v) {
        // Back to the chosen speed (it may have been changed while held).
        v.playbackRate = speedRef.current;
        if (p.wasPaused) v.pause();
        syncExtra();
      }
      setFast(null);
      lastTap.current = null;
      return;
    }
    if (cancelled) return;
    const now = Date.now();
    const l = lastTap.current;
    if (l && now - l.t < 250 && Math.hypot(e.clientX - l.x, e.clientY - l.y) < 12) {
      // The first click already played or paused: undo that, then fullscreen.
      lastTap.current = null;
      tapToggle();
      toggleFullscreen();
      return;
    }
    lastTap.current = { t: now, x: e.clientX, y: e.clientY };
    tapToggle();
  };
  useEffect(() => () => window.clearTimeout(press.current?.timer), []);
  // Fullscreen timeline: where the mouse is over it (0–1), for the time bubble.
  const [seekHover, setSeekHover] = useState<number | null>(null);
  // The trim timeline: the moment under the mouse (seconds), for its frame preview.
  const [tlHover, setTlHover] = useState<number | null>(null);

  // Minimized, hidden to the tray, or covered: pause right where it is.
  useEffect(() => {
    const pause = () => video.current?.pause();
    const onVis = () => document.hidden && pause();
    document.addEventListener("visibilitychange", onVis);
    const un = listen("main-hidden", pause);
    return () => {
      document.removeEventListener("visibilitychange", onVis);
      un.then((f) => f());
    };
  }, []);

  // The cut actions as they are this render, for the keys (S, Delete, Ctrl+Z).
  const cutKeys = useRef({ split: (_t: number) => {}, toggle: () => {}, undo: () => {} });
  // A cut-out part the playhead is in, while playing: where to carry on from.
  const cutRef = useRef<{ s: number; e: number }[]>([]);
  const cutPartAt = (t: number) => cutRef.current.find((p) => t >= p.s && t < p.e - 0.02)?.e ?? null;
  const [razor, setRazor] = useState(false);
  const razorRef = useRef(false);
  razorRef.current = razor;
  const [razorAt, setRazorAt] = useState<number | null>(null);
  // The scissors drawn where a split just happened (gone once they've played).
  const [slice, setSlice] = useState<{ t: number; n: number } | null>(null);
  useEffect(() => {
    if (!slice) return;
    const id = window.setTimeout(() => setSlice(null), 1500);
    return () => clearTimeout(id);
  }, [slice]);
  // The part the menu is held on while the mouse is over it (`of`: how many parts there were).
  const [menuHold, setMenuHold] = useState<{ i: number; of: number } | null>(null);
  // A part just cut out or sped up: it squeezes on the timeline (see PartFx).
  const [partFx, setPartFx] = useState<PartFxInfo | null>(null);
  useEffect(() => {
    if (!partFx) return;
    const id = window.setTimeout(() => setPartFx(null), 2400);
    return () => clearTimeout(id);
  }, [partFx]);
  // The split tool turns the mouse into scissors across the app (and back when it's off or Studio closes).
  useEffect(() => {
    document.body.classList.toggle("razor-on", razor);
    return () => document.body.classList.remove("razor-on");
  }, [razor]);
  const jobOn = !!job;
  useEffect(() => {
    if (!jobOn) return;
    setRazor(false);
    setCropping(false);
  }, [jobOn]);
  // Keyboard: Space play, I / O set points, arrows step.
  useEffect(() => {
    if (!path) return;
    const onKey = (e: KeyboardEvent) => {
      // Ctrl+S: the Save button (Save trim, Save cut…), when it can save.
      if ((e.key === "s" || e.key === "S") && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) {
        e.preventDefault();
        if (saveButton.current && !saveButton.current.disabled && !document.querySelector(".modal-backdrop")) saveButton.current.click();
        return;
      }
      if ((e.target as HTMLElement).tagName === "INPUT" || (e.target as HTMLElement).tagName === "SELECT") return;
      const v = video.current;
      if (!v) return;
      if (busyNow.current && /^([iosvcz]|delete|backspace)$/i.test(e.key)) return;
      if ((e.key === "v" || e.key === "V") && !e.ctrlKey && !e.altKey && !e.metaKey) {
        setRazor((r) => !r);
        return;
      }
      if (e.key === "Escape" && razorRef.current) {
        setRazor(false);
        return;
      }
      if (e.key === "PageUp" || e.key === "PageDown") {
        e.preventDefault();
        const to = beside[e.key === "PageUp" ? 0 : 1];
        if (to && !fullscreen && !document.querySelector(".modal-backdrop")) onStep(to);
      } else if (e.code === "Space") {
        e.preventDefault();
        tapToggle();
      } else if (e.key === "i" || e.key === "I") setRange(([, b]) => [Math.min(v.currentTime, b - 0.1), b]);
      else if (e.key === "o" || e.key === "O") setRange(([a]) => [a, Math.max(v.currentTime, a + 0.1)]);
      else if (e.key === "ArrowLeft") seek(v.currentTime - (e.shiftKey ? 1 / 60 : 5));
      else if (e.key === "ArrowRight") seek(v.currentTime + (e.shiftKey ? 1 / 60 : 5));
      else if (e.key === "ArrowUp") {
        e.preventDefault();
        nudgeVolume(0.1);
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        nudgeVolume(-0.1);
      } else if (e.key === "m" || e.key === "M") toggleMute();
      else if ((e.key === "f" || e.key === "F") && !e.ctrlKey && !e.altKey) toggleFullscreen();
      else if (e.key === "Escape" && fullscreen) setFullscreen(false);
      else if ((e.key === "Escape" || e.key === "Enter") && cropping) setCropping(false);
      else if (e.key === "Escape" && !document.querySelector(".modal-backdrop")) onBack();
      else if ((e.key === "t" || e.key === "T") && !e.ctrlKey && !e.altKey && !fullscreen) toggleTheater();
      else if ((e.key === "g" || e.key === "G") && !e.ctrlKey && !e.altKey && !e.metaKey && !fullscreen) {
        // G: tag it (the button's menu, under the button).
        const b = document.querySelector<HTMLElement>(".studio-tags");
        const r = b?.getBoundingClientRect();
        e.preventDefault();
        openTagMenu([path], r ? { x: r.left, y: r.bottom + 4 } : { x: 200, y: 120 });
      }
      else if ((e.key === "c" || e.key === "C") && !e.ctrlKey && !e.altKey && !fullscreen && !soundFile) setCropping((v) => !v);
      else if ((e.key === "s" || e.key === "S") && !e.ctrlKey && !e.altKey && !e.metaKey) cutKeys.current.split(v.currentTime);
      else if ((e.key === "Delete" || e.key === "Backspace") && !document.querySelector(".modal-backdrop")) cutKeys.current.toggle();
      else if ((e.key === "z" || e.key === "Z") && (e.ctrlKey || e.metaKey) && !e.shiftKey) cutKeys.current.undo();
      else if (e.key === ">" || (e.key === "." && e.shiftKey)) stepSpeed(1);
      else if (e.key === "<" || (e.key === "," && e.shiftKey)) stepSpeed(-1);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [path, tapToggle, seek, nudgeVolume, toggleMute, toggleFullscreen, toggleTheater, fullscreen, onBack, beside, onStep, cropping, stepSpeed, soundFile]);

  // Dragging on the timeline: handles move in/out, anywhere else scrubs.
  const drag = (kind: "in" | "out" | "seek") => (e: React.PointerEvent) => {
    e.stopPropagation();
    const el = bar.current;
    if (!el || !duration) return;
    if (kind === "seek" && razorRef.current) {
      const r = el.getBoundingClientRect();
      // The split tool (V): split where clicked, don't move the playhead.
      splitAt(Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * duration);
      return;
    }
    el.setPointerCapture(e.pointerId);
    const at = (x: number) => {
      const r = el.getBoundingClientRect();
      return Math.max(0, Math.min(1, (x - r.left) / r.width)) * duration;
    };
    const apply = (x: number) => {
      const t = at(x);
      if (kind === "in") setRange(([, b]) => [Math.min(t, b - 0.1), b]);
      else if (kind === "out") setRange(([a]) => [a, Math.max(t, a + 0.1)]);
      seek(t);
    };
    beginScrub();
    apply(e.clientX);
    const move = (ev: PointerEvent) => apply(ev.clientX);
    const up = (ev: PointerEvent) => {
      // Land exactly where the mouse let go.
      apply(ev.clientX);
      endScrub();
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  // The fullscreen progress bar: click or drag to jump.
  const scrubProgress = (e: React.PointerEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const to = (x: number) => {
      const r = el.getBoundingClientRect();
      seek(Math.max(0, Math.min(1, (x - r.left) / r.width)) * duration);
    };
    beginScrub();
    to(e.clientX);
    const move = (ev: PointerEvent) => to(ev.clientX);
    const up = (ev: PointerEvent) => {
      to(ev.clientX);
      endScrub();
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  // Keep the auto clip that's open: it moves to Clips (its picture flies there), and you
  // carry on where you were, trim and all. Returns where it is now.
  const [keeping, setKeeping] = useState(false);
  const [justKept, setJustKept] = useState<string | null>(null);
  const keepAuto = async (): Promise<string> => {
    if (!auto || !onKeepAuto) throw new Error("That clip isn't waiting in Auto clips any more.");
    setKeeping(true);
    try {
      const still = canFly() ? stillOf(wrap.current) : null;
      // The picture stays up while the player changes over to the moved file.
      if (video.current) holdFrame(video.current);
      const { kept, failed } = await onKeepAuto([auto]);
      if (!kept.length) {
        letGo();
        throw new Error(failed || "Couldn't keep that clip.");
      }
      if (mounted.current && wrap.current) flyToClips(spotOf(wrap.current), still);
      setJustKept(kept[0].path);
      window.setTimeout(() => setJustKept((p) => (p === kept[0].path ? null : p)), 2600);
      return kept[0].path;
    } finally {
      setKeeping(false);
    }
  };

  /** `mapTime`: where a moment of the clip is in the saved one (a trim starts later, a cut leaves parts out). */
  const run = async (label: string, fn: (path: string) => Promise<string>, replaces = false, mapTime: (t: number) => number = (t) => t, what = "your edit") => {
    if (!path) return;
    const id = ++jobSeq.current;
    setJob({ id, for: path, label });
    setResult(null);
    // Saving something from an auto clip keeps it: it moves to Clips first, and what you
    // make is saved from (and next to) the clip there.
    let from = path;
    if (auto) {
      try {
        from = await keepAuto();
      } catch (e) {
        setJob((j) => (j && j.id === id ? null : j));
        setResult({ text: errText(e), err: true });
        return;
      }
      setJob({ id, for: from, label });
    }
    // How far the save has got, from ffmpeg (see edit-progress in lib.rs).
    const un = listen<{ path: string; pct: number }>("edit-progress", (e) => {
      if (e.payload.path !== from) return;
      setJob((j) => (j && j.id === id ? { ...j, pct: Math.max(j.pct ?? 0, e.payload.pct) } : j));
      progress(from, e.payload.pct);
    });
    // Still looking at the clip being saved? If not, it finishes in the background
    // and you get a notice, instead of being taken back to it.
    const stillHere = () => mounted.current && openPath.current === from;
    // Its card in the library shimmers while this runs, and glows once when it's done.
    started([from], jobLabel(label));
    let made: string | null = null;
    try {
      const out = await fn(from);
      made = out;
      savedSig.current = sigNow.current;
      // Saved: the button runs on to 100% before the saved clip opens (it's cleared a
      // moment later, below), so it finishes instead of snapping back.
      setJob((j) => (j && j.id === id ? { ...j, pct: 100 } : j));
      // Let the fill glide to full, then show "Saved" for a moment.
      for (let w = 0; w < 3000 && (jobFillNow.current ?? 100) < 100; w += 50) await new Promise((r) => window.setTimeout(r, 50));
      await new Promise((r) => window.setTimeout(r, 450));
      onDone();
      if (!stillHere()) {
        onSavedElsewhere?.(replaces ? "Saved your edit over the original" : "Saved your edit", out);
        return;
      }
      if (replaces) {
        // The edit now lives where the original was: show it, from the same moment you
        // were watching (in the saved clip), still playing if it was.
        const v = video.current;
        // (A clip kept a moment ago may not have got back to its place yet.)
        const at = resume.current?.path === from ? resume.current : v && { time: v.currentTime, playing: !v.paused };
        if (at) resume.current = { path: out, time: Math.max(0, mapTime(at.time)), playing: at.playing };
        if (v) holdFrame(v);
        v?.pause();
        onOpen(out);
        setReload((k) => k + 1);
        setResult({
          on: out,
          text: inNas
            ? `Replaced the original on the NAS with ${what} (the old file is in the NAS app's Trash for 30 days).`
            : `Replaced the original with ${what} (old file is in the Recycle Bin).`,
        });
        return;
      }
      setResult({ text: `Saved ${out.split("\\").pop()}`, path: out });
    } catch (e) {
      if (stillHere()) setResult({ text: errText(e), err: true });
      else onSavedElsewhere?.(`Couldn't save your edit of ${from.split("\\").pop()}`, null, true);
    } finally {
      un.then((f) => f());
      const clear = () => setJob((j) => (j && j.id === id ? null : j));
      if (made) window.setTimeout(clear, 350);
      else clear();
      finished([from], made ? [made] : []);
    }
  };

  const [mp4, setMp4] = useState<Mp4Kind | null>(null);
  const askMp4 = (kind: Mp4Kind) => (hidden.length ? setResult({ text: saveFirst, err: true }) : setMp4(kind));
  const makeMp4 = (kind: Mp4Kind, over: boolean) => {
    setMp4(null);
    void run(
      kind === "same" ? "Remuxing…" : "Exporting H.264…",
      async (p) => {
        const out = await (kind === "same" ? api.remuxMp4(p, over) : api.exportH264(p, over, editsForSave, cropForSave));
        // Ready to share from Explorer. Not over a game or another page you've gone to.
        if (mounted.current && openPath.current === p && document.hasFocus()) api.reveal(out).catch(() => {});
        return out;
      },
      over,
      undefined,
      "the MP4",
    );
  };

  // While playing, the ramps play as they'll be saved: the speed follows the curve next to
  // each join, and the jump over a cut part happens on the frame (not at the next time update).
  const rampPlay = useRef({ on: false, pieces: [] as [number, number][], fast: [] as number[], style: "cut" as JoinStyle });
  useEffect(() => {
    if (!playing) return;
    let lastRate = 0;
    // In a sped-through part: when it got there and how far in, so where it should be is
    // worked out from the clock (smooth even if frames come late).
    let entry: { k: number; wall: number; out0: number } | null = null;
    let wasQuiet = false;
    const tick = () => {
      const qv = video.current;
      if (qv) showCover(qv.currentTime);
      const quiet = !!qv && quietAt.current.some(([x, y]) => qv.currentTime >= x && qv.currentTime < y);
      if (quiet !== wasQuiet) {
        wasQuiet = quiet;
        applyVolumes.current();
      }
      const v = video.current;
      const { on, pieces, fast, style } = rampPlay.current;
      const now = performance.now();
      if (v && !on && lastRate) {
        // Ramps turned off while playing: back to the chosen speed.
        v.playbackRate = speedRef.current;
        lastRate = 0;
        syncExtra();
      }
      if (v && on && !v.paused && !press.current?.held) {
        const t = v.currentTime;
        const k = pieces.findIndex(([x, y]) => t >= x - 0.001 && t < y);
        if (k >= 0) {
          const [x, y] = pieces[k];
          const n = pieces.length;
          const th = through(y - x, fast[k] ?? 0);
          if (!th) entry = null;
          if (k < n - 1 && t >= y - 0.004 && pieces[k + 1][0] - y > 0.01) v.currentTime = pieces[k + 1][0];
          else if (th) {
            if (entry?.k !== k) entry = { k, wall: now, out0: throughOutAt(t - x, th) };
            // Where it should be by now, on the curve: put it there if it drifted (the player
            // tops out at 16×, and frames can come late).
            const target = x + throughSourceAt(entry.out0 + ((now - entry.wall) / 1000) * speedRef.current, th);
            if (Math.abs(target - t) > 0.2) v.currentTime = Math.min(y - 0.01, target);
            const want = speedRef.current * throughSpeedAt(target - x, th);
            const r = Math.min(16, want);
            if (Math.abs(r - lastRate) > 0.01) {
              v.playbackRate = r;
              lastRate = r;
              syncExtra();
            }
          } else {
            const r = speedRef.current * speedAt(t - x, sides(y - x, k > 0 && !fast[k - 1], k < n - 1 && !fast[k + 1], style));
            if (Math.abs(r - lastRate) > 0.01) {
              v.playbackRate = Math.min(16, r);
              lastRate = r;
              syncExtra();
            }
          }
        }
      }
    };
    const stop = everyVideoFrame(() => video.current, tick);
    return () => {
      stop();
      const v = video.current;
      if (v && lastRate && !press.current?.held) {
        v.playbackRate = speedRef.current;
        syncExtra();
      }
    };
  }, [playing, syncExtra]);

  if (!path) {
    const recent = (clips ?? []).slice(0, 12);
    return (
      <div className="page">
        <h1>Studio</h1>
        {recent.length === 0 ? (
          <div className="empty">
            <strong>No clips yet</strong>
            <span>Save a clip with your hotkey, then edit it here.</span>
          </div>
        ) : (
          <>
            <p className="muted" style={{ margin: 0 }}>Pick a clip to edit. Recent clips:</p>
            <div className="grid">
              {recent.map((c) => (
                <PickerCard key={c.path} clip={c} onOpen={onOpen} />
              ))}
            </div>
          </>
        )}
      </div>
    );
  }

  const [a, b] = range;
  const kills = killsFor && killsFor.path === path ? [...killsFor.kills].sort((x, y) => x - y).filter((k) => !duration || k <= duration) : [];
  const deaths = killsFor?.path === path ? killsFor.deaths.filter((t) => !duration || t <= duration) : [];
  // From the clip's match: your deaths, and your kills when the clip has none of its own.
  const matchPins = matchMoments && matchMoments.path === path ? matchMoments.list.filter((m) => m.at <= duration && !(m.kill && kills.length)) : [];
  // The timeline's icons: the clip's own kills, else its match's, and your deaths. `from` is where a click plays from.
  const marks = duration > 0
    ? [
        ...kills.map((at, i) => ({ at, says: `Kill ${i + 1}`, death: false, from: at - KILL_LEAD })),
        ...deaths.map((at) => ({ at, says: "Your death", death: true, from: at - KILL_LEAD })),
        ...(auto?.death != null && !matchPins.some((m) => !m.kill) ? [{ at: auto.death, says: "Your death", death: true, from: auto.death - KILL_LEAD }] : []),
        ...matchPins.map((m) => ({ at: m.at, says: m.kill ? `Killed ${m.name || "someone"}` : m.name ? `Killed by ${m.name}` : "Died", death: !m.kill, from: m.at - KILL_LEAD })),
      ].sort((x, y) => x.at - y.at)
    : [];
  const fights = fightsOf(marks, duration);
  // The icons' row is kept while the match is looked up, and for a match without kills: no jump when they come.
  const marksRow = fights.length > 0 || matchMoments?.path === path;
  // Nothing trimmed off: the timeline's frame stays grey, and there's nothing to reset.
  const wholeRange = a <= 0.05 && b >= duration - 0.05;
  const pct = (t: number) => (duration ? `${Math.min(100, Math.max(0, (t / duration) * 100))}%` : "0%");
  const busy = !!job || keeping;
  busyNow.current = busy;
  const autoLeft = auto ? ["Auto clip", daysLeft(auto.savedMs, settings?.autoDays ?? 7, Date.now())].filter(Boolean).join(", ") : "";
  const wholeFile = a <= 0.01 && duration - b <= 0.05;
  // The parts the splits make, which are cut out, and what's kept inside Start..End.
  const bounds = [0, ...splits, duration || 0];
  const parts = bounds.slice(0, -1).map((s, i) => {
    const e = bounds[i + 1];
    const fast = fastOut.includes(i) && !cutOut.includes(i);
    return { i, s, e, cut: cutOut.includes(i), fast, speed: fast ? speedPick[i] ?? autoSpeed(e - s) : 0, quiet: fast && quietOut.includes(i), hide: cutOut.includes(i) ? undefined : (hideOut[i] as HideOpts | undefined) };
  });
  // Parts hidden behind a plain screen. Exports and sharing read the file itself, where they still show.
  const hidden = parts.filter((p) => p.hide);
  const hides: Hide[] = hidden.map((p) => ({ start: p.s, end: p.e, ...p.hide! }));
  const hiding = hidden.some((p) => p.e > a + 0.01 && p.s < b - 0.01);
  // What Save covers or draws on. A Short is cut to another shape, so it goes without the keys.
  const onPicture: Hide[] = keysSide ? [...hides, { start: 0, end: 0, text: "", quiet: false, keys: keysSide }] : hides;
  const drawing = hiding || !!keysSide;
  const saveFirst = "Save first: this file still shows the part you hid.";
  const partIndexAt = (t: number) => Math.max(0, parts.findIndex((p) => t >= p.s && t < p.e) === -1 ? parts.length - 1 : parts.findIndex((p) => t >= p.s && t < p.e));
  const keptParts = parts
    .filter((p) => !p.cut)
    .map((p) => ({ s: Math.max(p.s, a), e: Math.min(p.e, b), fast: p.speed, quiet: p.quiet }))
    .filter((p) => p.e - p.s >= 0.1);
  const keptPieces: [number, number][] = keptParts.map((p): [number, number] => [p.s, p.e]);
  const keptFast = keptParts.map((p) => p.fast);
  const keptQuiet = keptParts.map((p) => p.quiet && !!through(p.e - p.s, p.fast));
  // Any part sped through (and long enough to be: a second or more)?
  const speeding = keptParts.some((p) => through(p.e - p.s, p.fast));
  const cutting = parts.some((p) => p.cut && p.e > a + 0.01 && p.s < b - 0.01);
  // Joined with speed ramps: the parts next to each join play faster, so it's a little shorter.
  // Ramps at every join: where a part was cut out, or at a plain split (nothing removed).
  const ramping = !(cutting && saveApart) && joinStyle !== "cut" && keptPieces.length > 1;
  const joining = !(cutting && saveApart) && (ramping || speeding);
  const keptLength = joining ? segmentsLen(keptParts, ramping ? joinStyle : "cut") : keptPieces.reduce((n, [x, y]) => n + (y - x), 0);
  // Make a Short of the trim: the kept parts joined (never saved apart), as Save would join them.
  const shortRamp = keptPieces.length > 1 && joinStyle !== "cut" ? joinStyle : null;
  const shortTrim: ShortTrim | null =
    (!wholeFile || cutting || speeding || hiding) && keptPieces.length
      ? {
          len: shortRamp || speeding ? segmentsLen(keptParts, shortRamp ?? "cut") : keptPieces.reduce((n, [x, y]) => n + (y - x), 0),
          pieces: keptPieces,
          ramp: shortRamp,
          fast: speeding ? keptFast : undefined,
          quiet: speeding && keptQuiet.some(Boolean) ? keptQuiet : undefined,
          hides: hiding ? hides : undefined,
        }
      : null;
  rampPlay.current = { on: joining, pieces: keptPieces, fast: keptFast, style: ramping ? joinStyle : "cut" };
  quietAt.current = [...(joining ? keptPieces.filter((_, k) => keptQuiet[k]) : []), ...hidden.filter((p) => p.hide!.quiet).map((p): [number, number] => [p.s, p.e])];
  // The part the menu and Delete act on: the one the playhead is in. While the mouse is on
  // the menu it stays on that part, so playing into the next one can't swap it under a click.
  const activePart = () => (menuHold && menuHold.of === parts.length ? menuHold.i : partIndexAt(time));
  const currentPart = parts[activePart()];
  cutRef.current = parts.filter((p) => p.cut);
  const remember = () => {
    cutHistory.current.push([splits, cutOut, fastOut, speedPick, quietOut, hideOut]);
    if (cutHistory.current.length > 50) cutHistory.current.shift();
  };
  const splitAt = (t: number) => {
    if (!duration || t < 0.1 || t > duration - 0.1 || splits.some((s) => Math.abs(s - t) < 0.1)) return;
    remember();
    setSlice({ t, n: Date.now() });
    const at = partIndexAt(t);
    setSplits([...splits, t].sort((x, y) => x - y));
    // The part split in two: both halves keep whether it was cut out; later parts move up one.
    setCutOut(cutOut.flatMap((i) => (i < at ? [i] : i === at ? [i, i + 1] : [i + 1])));
    setFastOut(fastOut.flatMap((i) => (i < at ? [i] : i === at ? [i, i + 1] : [i + 1])));
    setQuietOut(quietOut.flatMap((i) => (i < at ? [i] : i === at ? [i, i + 1] : [i + 1])));
    setSpeedPick(splitBy(speedPick, at));
    setHideOut(splitBy(hideOut, at));
  };
  // Hide the part the playhead is in behind a plain screen (null: show it again). Its length
  // stays, so it can't be sped through too. `typing`: one step back for the whole text.
  const setHide = (h: HideOpts | null, typing = false) => {
    if (!splits.length) return;
    if (!typing) remember();
    const i = activePart();
    setHideOut(h ? { ...hideOut, [i]: h } : without(hideOut, i));
    setFastOut(fastOut.filter((x) => x !== i));
    setSpeedPick(without(speedPick, i));
    setQuietOut(quietOut.filter((x) => x !== i));
  };
  // A speed picked for the part the playhead is in (sped through from then on).
  const pickSpeed = (x: number) => {
    if (!splits.length) return;
    remember();
    const i = activePart();
    if (!fastOut.includes(i)) setFastOut([...fastOut, i]);
    setCutOut(cutOut.filter((c) => c !== i));
    setSpeedPick({ ...speedPick, [i]: x });
    showFast(parts[i], x);
  };
  // The squeeze for a part sped up at `speed`: down to its new length and back.
  const showFast = (p: (typeof parts)[number] | undefined, speed: number) => {
    const th = p ? through(p.e - p.s, speed) : null;
    if (!p || !th) return;
    const len = p.e - p.s;
    // No tag: the part's own label already says "8× · 0:20 → 3.0 s".
    setPartFx({ kind: "fast", s: p.s, e: p.e, n: Date.now(), ratio: throughLen(th) / len, label: "" });
  };
  // A sped-through part with or without its sound.
  const toggleQuiet = () => {
    if (!splits.length) return;
    remember();
    const i = activePart();
    setQuietOut(quietOut.includes(i) ? quietOut.filter((x) => x !== i) : [...quietOut, i]);
  };
  // Speed through the part the playhead is in (or back to normal); it can't be cut out too.
  const toggleFast = () => {
    if (!splits.length) return;
    remember();
    const i = activePart();
    setFastOut(fastOut.includes(i) ? fastOut.filter((x) => x !== i) : [...fastOut, i]);
    setCutOut(cutOut.filter((x) => x !== i));
    if (!fastOut.includes(i) && parts[i]) showFast(parts[i], autoSpeed(parts[i].e - parts[i].s));
    else setPartFx(null);
    // Back to normal forgets a picked speed and the mute: speeding it up again starts fresh.
    if (i in speedPick) setSpeedPick(without(speedPick, i));
    setHideOut(without(hideOut, i));
    if (quietOut.includes(i)) setQuietOut(quietOut.filter((x) => x !== i));
  };
  const toggleCut = () => {
    if (!splits.length) return;
    remember();
    const i = activePart();
    setCutOut(cutOut.includes(i) ? cutOut.filter((x) => x !== i) : [...cutOut, i]);
    setFastOut(fastOut.filter((x) => x !== i));
    const p = parts[i];
    setPartFx(cutOut.includes(i) || !p ? null : { kind: "cut", s: p.s, e: p.e, n: Date.now(), ratio: 0, label: `−${fmtTime(p.e - p.s)}` });
    if (quietOut.includes(i)) setQuietOut(quietOut.filter((x) => x !== i));
    if (i in speedPick) setSpeedPick(without(speedPick, i));
    setHideOut(without(hideOut, i));
  };
  const undoCut = () => {
    const last = cutHistory.current.pop();
    if (!last) return;
    setSlice(null);
    setPartFx(null);
    setSplits(last[0]);
    setCutOut(last[1]);
    setFastOut(last[2] ?? []);
    setSpeedPick(last[3] ?? {});
    setQuietOut(last[4] ?? []);
    setHideOut(last[5] ?? {});
  };
  const clearCuts = () => {
    if (!splits.length) return;
    remember();
    setSplits([]);
    setCutOut([]);
    setFastOut([]);
    setSpeedPick({});
    setQuietOut([]);
    setHideOut({});
  };
  cutKeys.current = { split: splitAt, toggle: toggleCut, undo: undoCut };
  // A new shape that is the clip's own shape changes nothing.
  const cropped = !isWhole(crop) && !(crop?.fit && Math.abs(crop.fit.ratio - (ar || 16 / 9)) < 0.01);
  const cropForSave = cropped ? crop! : undefined;
  sigNow.current = JSON.stringify([path, a, b, editsForSave ?? null, cropForSave ?? null, parts, keysSide]);
  studioUnsaved.current = (!wholeFile || !!audioEdited || cropped || cutting || joining || hiding || (!!keysSide && keysAt?.path === path)) && sigNow.current !== savedSig.current && !(job && job.id === savingJob.current);
  const fitMode = crop?.fit ? (crop.fit.blur ? "blur" : "bars") : "crop";
  const pickRatio = (r: number | null) => {
    setCropRatio(r);
    // Fitting keeps fitting in the new shape; Free goes back to a plain crop.
    if (r && crop?.fit) setCrop({ ...WHOLE, fit: { ratio: r, blur: crop.fit.blur } });
    else setCrop(r ? fitRatio(r, ar || 16 / 9) : crop?.fit ? WHOLE : (crop ?? WHOLE));
  };
  const pickFit = (mode: "crop" | "blur" | "bars") => {
    if (mode === "crop") setCrop(cropRatio ? fitRatio(cropRatio, ar || 16 / 9) : WHOLE);
    else if (cropRatio) setCrop({ ...WHOLE, fit: { ratio: cropRatio, blur: mode === "blur" } });
  };
  const fitName = crop?.fit ? (CROP_PRESETS.find(([, r]) => r && Math.abs(r - crop.fit!.ratio) < 1e-6)?.[0] ?? "") : "";
  const cropLabel = () => {
    if (!crop || !info?.width || !info?.height) return undefined;
    const [w, h] = crop.fit ? fitFrame(crop.fit.ratio, info.width, info.height) : cropPixels(crop, info.width, info.height);
    return `${w} × ${h}`;
  };
  const hasPreviewAudio = !!tracks && (tracks.extra.length > 0 || (info?.audioTracks ?? 0) > 0);
  const trackTitles = Array.from({ length: info?.audioTracks ?? 0 }, (_, i) =>
    i === 0 ? (soundFile ? "Sound" : (tracks?.firstTitle ?? "Game audio")) : (tracks?.extra[i - 1]?.title ?? (i === 1 ? "Microphone" : `Track ${i + 1}`)),
  );
  // The tracks listed on the audio bar (a track that is the others already mixed is never shown).
  const shownTracks = trackTitles.filter((_, i) => i !== tracks?.mix);
  // Which one-time tip shows now, if any (see markTip).
  const tip: "rename" | "tools" | "audio" | "hold" | null =
    !tipsReady || cropping || fullscreen || playError
      ? null
      : path && !tipSeen("rename")
        ? "rename"
      : theater && !tipSeen("tools")
        ? "tools"
        : shownTracks.length > 1 && !audioEditingOpen && !tipSeen("audio")
          ? "audio"
          : holdReady && !tipSeen("hold")
            ? "hold"
            : null;

  return (
    <div className="studio studio-focus" ref={studioRef}>
      <div className={`studio-top ${auto ? "has-auto" : ""}`}>
        <button className="btn back" onClick={onBack} aria-label={`Back to ${backLabel}`} title={job ? `Back to ${backLabel} (Esc). It carries on without you.` : `Back to ${backLabel} (Esc)`}>
          <ArrowLeft strokeWidth={2} aria-hidden="true" /> Back
        </button>
        {(beside[0] || beside[1]) && (
          <div className="studio-step">
            <button className="btn" disabled={!beside[0]} onClick={() => beside[0] && onStep(beside[0])} aria-label="Previous clip" title="Previous clip (Page Up)">
              <ChevronLeft strokeWidth={2} aria-hidden="true" />
            </button>
            <button className="btn" disabled={!beside[1]} onClick={() => beside[1] && onStep(beside[1])} aria-label="Next clip" title="Next clip (Page Down)">
              <ChevronRight strokeWidth={2} aria-hidden="true" />
            </button>
          </div>
        )}
        <div className="studio-title" style={{ flex: 1 }}>
          {/* The first clip you open: the name here is Hindsight's, not the file's. */}
          <span className="tip-anchor title-tip">
            <ClipTitle path={path} disabled={busy} fallback={auto?.title} />
            {tip === "rename" && (
              <Tip place="below-left" title="Rename your clip here" onDone={() => markTip("rename")}>
                Click the name to change it. It only changes the name Hindsight shows; the file on your PC and NAS keeps its name.
              </Tip>
            )}
          </span>
        </div>
        {auto && autoLeft && <span className="studio-auto-left muted">{autoLeft}</span>}
        {smooth?.for === path && !smooth.picture && (smooth.pct != null || smooth.copy || smooth.err) && (
          <span
            className={`studio-smooth ${smooth.err ? "bad" : ""}`}
            title={
              smooth.err ??
              "This clip has keyframes far apart, so it scrubbed slowly. Studio plays a copy with one every half second instead; trims, saves and exports still use the original."
            }
          >
            {smooth.err ? "Scrubbing may be slow" : smooth.copy ? "Smooth scrubbing on" : `Making scrubbing smooth… ${copyPct ?? 0}%`}
          </span>
        )}
        <StudioNas clip={clips?.find((c) => c.path === path)} />
        {path && (
          <button className="btn studio-tags" onClick={(e) => openTagMenu([path], menuPoint(e))} title="Tag it (G): Aim, Good shot… to find it again in the library">
            {tagsHere.length > 0 && (
              <span className="tag-dots inline" aria-hidden="true">
                {tagsHere.map((t) => (
                  <span key={t.id} style={{ background: t.color }} />
                ))}
              </span>
            )}
            {tagsHere.length ? tagsHere.map((t) => t.name).join(", ") : "Tags"}
          </button>
        )}
        {path && !(soundFile && narrow) && (
          <button className="btn" onClick={showShare} title="Share it: Discord, a link or the file">
            Share
          </button>
        )}
        {/* One button both ways (T does the same). */}
        <span className="tip-anchor">
        {tip === "tools" && (
          <Tip place="below" title="Export, share and details" onDone={() => markTip("tools")}>
            They're all in More. Press <kbd>T</kbd> anytime.
          </Tip>
        )}
        <button className={`btn studio-more ${theater ? "" : "on"}`} onClick={toggleTheater} aria-expanded={!theater} title={theater ? "Show the match, export and file details (T)" : "Hide them for a bigger video (T)"}>
          More
        </button>
        </span>
        {auto && (
          <>
            <button className="btn" disabled={busy} title="It goes to the Recycle Bin, and you can undo it" onClick={() => void onDeleteAuto?.([auto])}>
              Delete
            </button>
            <button className="btn primary" disabled={busy} title="Move it to Clips (saving a trim does that too)" onClick={() => keepAuto().catch((e) => setResult({ text: errText(e), err: true }))}>
              {keeping ? "Keeping…" : "Keep"}
            </button>
          </>
        )}
        {!auto && justKept === path && path && (
          <span className="studio-kept" role="status">
            <Check size={15} strokeWidth={2.4} aria-hidden="true" /> In Clips
          </span>
        )}
        <button
          ref={saveButton}
          className={`btn save-main ${auto && !job ? "" : "primary"} ${job ? "saving" : ""}`}
          style={jobFill != null ? ({ "--pct": `${jobFill}%` } as React.CSSProperties) : undefined}
          disabled={busy || (wholeFile && !audioEdited && !cropped && !cutting && !joining && !drawing) || (cutting && keptPieces.length === 0)}
          title={soundFile ? "Saves the parts you kept as an MP3, with your volume changes and muted stretches." : "Cuts exactly at your start and end frames, with your audio changes. Only the moment before the first keyframe is re-encoded (under a second for Hindsight's clips); the rest of the video is copied untouched, so it's quick and keeps full quality."}
          onClick={() => {
            savingJob.current = jobSeq.current + 1;
            void (cutting || joining || drawing
              ? cutting && saveApart
                ? run("Saving parts…", (p) => api.cutClip(p, keptPieces, false, false, editsForSave, cropForSave, null, undefined, undefined, onPicture).then((made) => made[0]))
                : run(
                    speeding ? "Speeding up parts…" : ramping ? "Making the speed ramps…" : cutting ? "Cutting…" : hiding ? "Hiding…" : "Drawing the keys…",
                    (p) => api.cutClip(p, keptPieces, true, replace, editsForSave, cropForSave, ramping ? joinStyle : null, speeding ? keptFast : undefined, speeding && keptQuiet.some(Boolean) ? keptQuiet : undefined, onPicture).then((made) => made[0]),
                    replace,
                    cutTime(keptPieces, ramping ? joinStyle : "cut", keptFast),
                  )
              : run(wholeFile ? (cropped ? "Saving crop…" : "Saving audio changes…") : "Saving trim…", (p) => api.trim(p, a, b, true, replace, editsForSave, cropForSave), replace, (t) => Math.min(Math.max(t - a, 0), b - a)));
          }}
        >
          {job
            ? // No ticking number: the fill shows how far it's got (the side panel has the %).
              jobPct != null && jobPct >= 100
              ? "Saved"
              : job.label
            : cutting || joining || drawing
              ? cutting && saveApart
                ? `Save ${keptPieces.length} part${keptPieces.length === 1 ? "" : "s"}`
                : cutting
                  ? "Save cut"
                  : speeding
                    ? "Save sped up"
                    : ramping
                      ? "Save with ramps"
                      : hiding
                        ? "Save hidden part"
                        : "Save with keys"
              : wholeFile && cropped ? "Save crop" : wholeFile && audioEdited ? "Save audio changes" : "Save trim"}
        </button>
      </div>
      {shortOpen && path && (
        <ShortSheet
          name={(path.split("\\").pop() ?? path).replace(/\.[^.]+$/, "")}
          video={video.current}
          wholeLen={duration}
          trim={shortTrim}
          camDefault={(vw, vh) => defaultCam(settings, vw, vh)}
          onClose={() => setShortOpen(false)}
          onSave={(opts, trim, titlePic) => {
            setShortOpen(false);
            run("Making the Short…", async (from) => {
              const png = titlePic ? await new Promise<Blob | null>((r) => titlePic.toBlob(r, "image/png")) : null;
              const title = png ? new Uint8Array(await png.arrayBuffer()) : undefined;
              return api.makeShort(from, opts, trim ?? (hides.length ? { pieces: [[0, duration]], hides } : undefined), editsForSave, title);
            });
          }}
        />
      )}
      {path && !auto && onFixReplay && (
        <FrozenNote
          path={path}
          clips={clips ?? []}
          onFix={() => {
            video.current?.pause();
            onFixReplay(path);
          }}
        />
      )}
      <div className={`studio-body ${theater ? "theater" : ""} ${narrow ? "narrow" : ""}`}>
        <div className="stage">
          {/* The box takes the video's own shape, so its rounded corners are the picture's corners. */}
          <div className="video-box">
          <div
            ref={wrap}
            // A new shape shows as it will save: the box takes that shape, the picture inside.
            style={{ "--ar": crop?.fit && !playError ? crop.fit.ratio : ar } as React.CSSProperties}
            className={`video-wrap ${crop?.fit?.blur && !playError ? "fit-blur" : ""} ${fullscreen ? "fs" : ""} ${(hover && active) || !playing ? "ui" : ""} ${fullscreen && playing && !active ? "idle" : ""}`}
            onPointerMove={() => {
              setHover(true);
              poke();
            }}
            onPointerEnter={() => setHover(true)}
            onPointerLeave={() => setHover(false)}
            // The mouse wheel over the video turns the volume up or down (5% a notch).
            onWheel={(e) => {
              if (e.ctrlKey) return;
              nudgeVolume(e.deltaY < 0 ? 0.05 : -0.05);
            }}
          >
            {spoiler.hidden && (
              <button className="spoiler-cover studio-spoiler" onClick={spoiler.reveal} title="Show it">
                <EyeOff size={28} strokeWidth={2} aria-hidden="true" />
                <b>Marked as a spoiler</b>
                <span>Click to show it</span>
              </button>
            )}
            {crop?.fit?.blur && !playError && <FitBlur video={video} ratio={crop.fit.ratio} />}
            {soundFile && <StageWave wave={waves?.[0]} time={time} duration={duration} />}
            <video
              key={`${path}#${reload}`}
              ref={video}
              poster={drawn === `${path}#${reload}` ? undefined : (poster ?? undefined)}
              crossOrigin={mediaCors(mediaSrc(path))}
              // The version tag makes the player load the file fresh after an edit replaced it
              // in place (same name); otherwise WebView2 can reuse its cached copy of the old file.
              src={playSrc}
              onLoadedMetadata={(e) => {
                // Carrying on from the NAS copy: back to where you were, still playing.
                const r = resume.current;
                if (r && r.path === path) {
                  resume.current = null;
                  const v = e.currentTarget;
                  // Keep the held frame up until it has got there.
                  if (r.time > 0.05) holdUntilSeek.current = true;
                  v.currentTime = r.time;
                  if (r.playing) v.play().catch(() => {});
                }
                // A new file starts at normal speed: keep the chosen one.
                e.currentTarget.playbackRate = speedRef.current;
                syncExtra();
                const d = e.currentTarget.duration;
                const { videoWidth: vw, videoHeight: vh } = e.currentTarget;
                if (vw && vh) setAr(vw / vh);
                setPicture({ path, ok: !!(vw && vh), copy: !!(smooth?.for === path && smooth.copy) });
                if (isFinite(d) && d > 0) {
                  setDuration(d);
                  // The player's own length wins over anything set before it loaded.
                  setRange((r) => (r[1] && r[1] <= d + 0.05 ? r : [0, d]));
                }
              }}
              onTimeUpdate={(e) => {
                const v = e.currentTarget;
                // While dragging (or a seek is queued) the playhead follows the mouse, not the decoder.
                if (scrubbing.current || pendingSeek.current != null) return;
                setTime(v.currentTime);
                if (!v.paused && v.currentTime >= range[1]) v.pause();
                // A part that's cut out: jump to where the clip carries on.
                const skip = cutPartAt(v.currentTime);
                if (!v.paused && skip != null) v.currentTime = Math.min(skip, range[1]);
                syncExtra();
              }}
              onPlay={() => {
                setPlaying(true);
                syncExtra(true);
              }}
              onPause={() => {
                setPlaying(false);
                syncExtra();
              }}
              onLoadedData={(e) => {
                const v = e.currentTarget;
                if (v.videoWidth) setDrawn(`${path}#${reload}`);
                if (!holdUntilSeek.current) letGo();
                // WebView2 loads the first frame but leaves the player black until it moves:
                // a step a millisecond in paints it, so a paused clip shows its picture.
                if (!holdUntilSeek.current && v.paused && v.currentTime === 0 && pendingSeek.current == null) v.currentTime = 0.001;
              }}
              onSeeked={() => {
                if (holdUntilSeek.current) letGo();
                onSeeked();
              }}
              onRateChange={() => syncExtra()}
              onWaiting={() => extraAudio.current.forEach((a) => a.pause())}
              onPlaying={() => syncExtra(true)}
              onError={() => {
                // A one-off load hiccup (e.g. switching clips quickly): try once more first.
                if (retried.current !== path) {
                  retried.current = path;
                  setReload((k) => k + 1);
                } else setPlayErrorFor(path);
              }}
            />
            {/* No picture yet (a codec this PC can't show): the thumbnail stands in while the
                sound plays and the H.264 copy is made. */}
            <canvas ref={hold} className="vid-hold" aria-hidden="true" />
            <canvas ref={cover} className="vid-hold" aria-hidden="true" />
            {waitingPicture && !playError && poster && <img className="vid-poster" src={poster} alt="" aria-hidden="true" />}
            {waitingPicture && !playError && (
              <div
                className="vid-picture-coming"
                aria-live="polite"
                title="This PC can't show this clip's HEVC video, so Hindsight is making a copy it can (on your graphics card). Trims, saves and exports still use the original. Microsoft's free HEVC Video Extensions make clips open with their picture straight away."
              >
                <span className="spin" aria-hidden="true" />
                Picture coming · {copyPct ?? 0}%
              </div>
            )}
            {cropping && crop?.fit && !playError && <span className="crop-size fit-size mono">{cropLabel()}</span>}
            {(cropping || cropped) && !crop?.fit && !fullscreen && !playError && (
              <CropBox value={crop ?? WHOLE} onChange={setCrop} ratio={cropRatio} videoAr={ar || 16 / 9} editing={cropping} label={cropping ? cropLabel() : undefined} />
            )}
            {keysSide && !playError && <KeysOverlay keys={clipKeys} right={keysSide === "right"} crop={cropped ? crop : null} video={video} />}
            {hidden.length > 0 && !playError && (
              <div ref={covers}>
                {hidden.map((p) => (
                  <div key={p.i} className="hide-cover" data-s={p.s} data-e={p.e}>
                    <EyeOff strokeWidth={2} aria-hidden="true" />
                    <b>{p.hide!.text}</b>
                  </div>
                ))}
              </div>
            )}
            {!playError && !cropping && (
              <div
                className={`vid-overlay ${playing ? "playing" : "paused"}`}
                onPointerDown={pictureDown}
                onPointerUp={(e) => pictureUp(e)}
                onPointerCancel={(e) => pictureUp(e, true)}
              >
                {/* Held for 2×: said on the timeline's playhead (and full screen's), not over the picture. */}
                <span className="sr-only" aria-live="polite">
                  {fast != null ? `Playing at ${fast}×` : ""}
                </span>
                {/* Only while paused: playing, nothing sits over the picture. */}
                {!playing && !flash && (
                  <button className="vid-center" aria-label="Play" onClick={tapToggle} onDoubleClick={(e) => e.stopPropagation()}>
                    {Icon.play}
                  </button>
                )}
                {flash && (
                  <div key={flash.k} className="vid-flash" aria-hidden="true">
                    {flash.play ? Icon.play : Icon.pause}
                  </div>
                )}
                <div
                  className="vid-bar"
                  onPointerEnter={() => (onBar.current = true)}
                  onPointerLeave={() => (onBar.current = false)}
                >
                  {/* The playback controls live in the picture. The seeking (and its frame preview)
                      is the trim timeline's job; only fullscreen, which has no timeline, gets a seek
                      bar here, with the frame and time under the mouse and your edits along it. */}
                  {fullscreen && (
                      <div
                        className="fs-seek"
                        role="slider"
                        aria-label="Position"
                        aria-valuemin={0}
                        aria-valuemax={Math.round(duration)}
                        aria-valuenow={Math.round(time)}
                        onPointerDown={(e) => {
                          const r = e.currentTarget.getBoundingClientRect();
                          setSeekHover(Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)));
                          scrubProgress(e);
                        }}
                        onPointerMove={(e) => {
                          const r = e.currentTarget.getBoundingClientRect();
                          setSeekHover(Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)));
                        }}
                        onPointerLeave={() => setSeekHover(null)}
                      >
                        <div className="fs-track">
                          {seekHover != null && <div className="fs-ahead" style={{ width: `${seekHover * 100}%` }} />}
                          <div className="fs-fill" style={{ width: duration ? `${(time / duration) * 100}%` : 0 }} />
                          {duration > 0 && a > 0.05 && <div className="fs-out" style={{ left: 0, width: pct(a) }} />}
                          {duration > 0 && b < duration - 0.05 && <div className="fs-out" style={{ left: pct(b), right: 0 }} />}
                          {parts.length > 1 &&
                            parts.map((p) =>
                              p.cut || p.fast || p.hide ? (
                                <div key={p.i} className={`fs-part ${p.cut ? "cut" : p.fast ? "fast" : "hid"}`} style={{ left: pct(p.s), width: `calc(${pct(p.e)} - ${pct(p.s)})` }} />
                              ) : null,
                            )}
                          {splits.map((s) => (
                            <div key={s} className="fs-split" style={{ left: pct(s) }} />
                          ))}
                        </div>
                        <div className="fs-knob" style={{ left: duration ? `${(time / duration) * 100}%` : 0 }} />
                        {fast != null && (
                          <span className="head-speed fs" style={{ left: duration ? `${(time / duration) * 100}%` : 0 }} aria-hidden="true">
                            {Icon.faster}
                            {fast}×
                          </span>
                        )}
                        {seekHover != null && duration > 0 && (
                          <div className="fs-tip mono" style={{ left: `clamp(86px, ${seekHover * 100}%, calc(100% - 86px))` }}>
                            {!spoiler.hidden && !waitingPicture && !playError && !soundFile && (
                              <HoverFrame frames={frames} src={playSrc} crossOrigin={mediaCors(mediaSrc(path))} at={seekHover * duration} held={held} />
                            )}
                            <span>{fmtTime(seekHover * duration)}</span>
                          </div>
                        )}
                      </div>
                  )}
                      <div className="fs-row">
                        <button className="vid-btn" aria-label={playing ? "Pause" : "Play"} title="Play / pause (Space)" onClick={tapToggle}>
                          {playing ? Icon.pause : Icon.play}
                        </button>
                        <button className="vid-btn" aria-label="Back 5 seconds" title="Back 5 s (←)" onClick={() => seek(time - 5)}>
                          {Icon.back5}
                        </button>
                        <button className="vid-btn" aria-label="Forward 5 seconds" title="Forward 5 s (→)" onClick={() => seek(time + 5)}>
                          {Icon.fwd5}
                        </button>
                        <button className="vid-btn" aria-label={muted ? "Unmute (M)" : "Mute (M)"} title={muted ? "Unmute (M)" : "Mute (M)"} onClick={toggleMute}>
                          <SpeakerIcon level={muted ? 0 : volume} />
                        </button>
                        <Slider
                          className="vid-volume"
                          aria-label="Volume"
                          title="Volume (scroll the wheel over the video, or ↑ ↓)"
                          value={muted ? 0 : Math.round(volume * 100)}
                          onValue={(v) => setVolume(v / 100)}
                          style={{ width: 120 }}
                        />
                        <span className="mono vid-time">
                          {fmtTime(time)} / {fmtTime(duration)}
                        </span>
                        <SpeedPicker speed={speed} onPick={setSpeed} dark />
                        <span style={{ flex: 1 }} />
                        {fullscreen && (
                        <button className="vid-btn" aria-label="Exit fullscreen" title="Exit fullscreen (F or Esc)" onClick={toggleFullscreen}>
                          {Icon.exitFullscreen}
                        </button>
                        )}
                  {!fullscreen && (
                    <button
                      className="vid-btn"
                      aria-label={theater ? "Exit theater mode" : "Theater mode"}
                      title={theater ? "Exit theater mode (T)" : "Theater mode (T)"}
                      onClick={toggleTheater}
                    >
                      {theater ? Icon.theaterOff : Icon.theater}
                    </button>
                  )}
                  {!fullscreen && (
                    <button className="vid-btn" aria-label="Fullscreen" title="Fullscreen (F)" onClick={toggleFullscreen}>
                      {Icon.fullscreen}
                    </button>
                  )}
                      </div>
                </div>
              </div>
            )}
            {tip === "hold" && (
              <Tip place="picture" title="Hold to fast-forward" onDone={() => markTip("hold")}>
                Hold down on the picture to play at 2× for a moment. Let go to go back.
              </Tip>
            )}
            {volFlash != null && (
              <div className="vol-flash" aria-live="polite">
                <SpeakerIcon level={volFlash} />
                <span className="mono">{Math.round(volFlash * 100)}%</span>
              </div>
            )}
            {playError && missing && (
              <div className="video-msg">
                <strong style={{ color: "var(--text)" }}>This PC can't show {missing === "av1" ? "AV1" : "HEVC"} video yet</strong>
                <span>
                  Hindsight's player uses Windows' own {missing === "av1" ? "AV1" : "HEVC"} decoder, which comes from Microsoft's free{" "}
                  {missing === "av1" ? "AV1 Video Extension" : "HEVC Video Extensions"}. Install it, then try again. Edits and exports still work, and with the Auto encoder new clips
                  record in H.264 until then.
                </span>
                <div className="row">
                  <button
                    className="btn primary"
                    onClick={() =>
                      openUrl("https://apps.microsoft.com/detail/" + (missing === "av1" ? "9mvzqvxjbq9v" : "9n4wgh0z6vhq")).catch(() => {})
                    }
                  >
                    Get it from Microsoft
                  </button>
                  <button
                    className="btn"
                    onClick={() => {
                      setPlayErrorFor(null);
                      setReload((k) => k + 1);
                    }}
                  >
                    Try again
                  </button>
                  <button className="btn" disabled={busy} onClick={() => askMp4("h264")}>
                    Make an MP4…
                  </button>
                </div>
              </div>
            )}
            {playError && !missing && (
              <div className="video-msg">
                <strong style={{ color: "var(--text)" }}>The preview can't play this file</strong>
                <span>Edits still work. To preview it, try again, or make an MP4 that plays everywhere:</span>
                <div className="row">
                  <button
                    className="btn"
                    onClick={() => {
                      setPlayErrorFor(null);
                      setReload((k) => k + 1);
                    }}
                  >
                    Try again
                  </button>
                  <button className="btn" disabled={busy} onClick={() => askMp4("h264")}>
                    Make an MP4…
                  </button>
                </div>
              </div>
            )}
          </div>
          </div>
          <div
            className={`timeline ${razor ? "razor" : ""} ${parts.length > 1 ? "has-parts" : ""} ${marksRow ? "has-marks" : ""}`}
            ref={bar}
            onPointerDown={drag("seek")}
            onPointerMove={(e) => {
              if (!duration) return;
              if ((e.target as Element).closest(".part-menu, .tl-snip, .tl-mark")) {
                setTlHover(null);
                setRazorAt(null);
                return;
              }
              const r = e.currentTarget.getBoundingClientRect();
              const at = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * duration;
              setTlHover(at);
              if (razor) setRazorAt(at);
            }}
            onPointerLeave={() => {
              setRazorAt(null);
              setTlHover(null);
            }}
            title={razor ? "Split tool: click to split here (V or Esc to stop)" : undefined}
          >
            {razor && razorAt != null && (
              // Its exact time shows in the frame preview above.
              <div className="tl-razor" style={{ left: pct(razorAt) }} />
            )}
            {razor && <div className="tl-razor-tag">Split tool: click to split · V to stop</div>}
            {/* The frame under the mouse, like YouTube's seek bar (not for spoilers, or clips
                still waiting for their picture). With the split tool, to the tenth of a second. */}
            {tlHover != null && duration > 0 && (
              <div className="tl-preview mono" style={{ left: `clamp(68px, ${pct(tlHover)}, calc(100% - 68px))` }}>
                {!spoiler.hidden && !waitingPicture && !playError && !soundFile && (
                  <HoverFrame frames={frames} src={playSrc} crossOrigin={mediaCors(mediaSrc(path))} at={tlHover} held={held} />
                )}
                <span>{fmtTime(tlHover, razor)}</span>
              </div>
            )}
            {tlHover != null && !razor && duration > 0 && <div className="tl-hover" style={{ left: pct(tlHover) }} />}
            <div className="tl-range" inert={busy} style={{ left: pct(a), width: `calc(${pct(b)} - ${pct(a)})` }}>
              <div className="tl-handle in" onPointerDown={drag("in")} title="Drag to set where the clip starts (I)">
                <span className="tl-grip" />
                <span className="tl-time mono">Start {fmtTime(a, true)}</span>
              </div>
              <div className="tl-handle out" onPointerDown={drag("out")} title="Drag to set where the clip ends (O)">
                <span className="tl-grip" />
                <span className="tl-time mono">End {fmtTime(b, true)}</span>
              </div>
            </div>
            {parts.length > 1 &&
              parts.map((p) =>
                p.cut ? (
                  <div key={`c${p.s}`} className="tl-cut" style={{ left: pct(p.s), width: `calc(${pct(p.e)} - ${pct(p.s)})` }} title="Cut out" />
                ) : p.fast ? (
                  <div key={`f${p.s}`} className="tl-fast" style={{ left: pct(p.s), width: `calc(${pct(p.e)} - ${pct(p.s)})` }} title="Sped through">
                    <span className="mono">{through(p.e - p.s, p.speed) ? `${p.speed}×${p.quiet ? " · muted" : ""} · ${fmtTime(p.e - p.s)} → ${throughLen(through(p.e - p.s, p.speed)!).toFixed(1)} s` : "too short to speed up"}</span>
                  </div>
                ) : p.hide ? (
                  <div key={`h${p.s}`} className="tl-hid" style={{ left: pct(p.s), width: `calc(${pct(p.e)} - ${pct(p.s)})` }}>
                    <EyeOff size={14} strokeWidth={2} aria-hidden="true" />
                    <span>{p.hide.text || "Hidden"}{p.hide.quiet ? " · muted" : ""}</span>
                  </div>
                ) : null,
              )}
            {parts.length > 1 && currentPart && (
              <div className="tl-part-on" style={{ left: pct(currentPart.s), width: `calc(${pct(currentPart.e)} - ${pct(currentPart.s)})` }} />
            )}
            {splits.map((s) => (
              // The newest split's gap opens once the scissors are through (SliceFx).
              <div key={s} className="tl-split" style={{ left: pct(s), opacity: slice?.t === s ? 0 : undefined }} />
            ))}
            {slice && <SliceFx key={slice.n} left={pct(slice.t)} />}
            {partFx && <PartFx key={partFx.n} fx={partFx} left={pct(partFx.s)} width={`calc(${pct(partFx.e)} - ${pct(partFx.s)})`} />}
            {fights.map((f) => {
              const kd = f.filter((m) => !m.death).length;
              const says = f.map((m) => `${m.says} at ${fmtTime(m.at)}`).join(", ");
              return (
                <button
                  key={f[0].at}
                  className={`tl-mark ${kd ? "" : "death"} ${kd && kd < f.length ? "both" : ""}`}
                  style={{ left: `clamp(13px, ${pct(f[0].at)}, calc(100% - 13px))` }}
                  title={`${says}: click to watch`}
                  aria-label={says}
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={() => seek(Math.max(0, f[0].from))}
                >
                  {kd > 0 && <Swords size={13} strokeWidth={2} aria-hidden="true" />}
                  {kd > 1 && <em>{kd}</em>}
                  {kd < f.length && <Skull size={13} strokeWidth={2} aria-hidden="true" />}
                </button>
              );
            })}
            <div className="tl-head" style={{ left: pct(time) }}>
              {fast != null && (
                <span className="head-speed" aria-hidden="true">
                  {Icon.faster}
                  {fast}×
                </span>
              )}
            </div>
            {!razor && !busy && duration > 0 && (
              <button
                className="tl-snip"
                // Out of the way while the split's own scissors fly through.
                style={{ left: pct(time), opacity: slice ? 0 : undefined }}
                aria-label="Split here"
                title="Split the clip here (S)"
                onPointerDown={(e) => e.stopPropagation()}
                onClick={(e) => {
                  e.stopPropagation();
                  splitAt(time);
                }}
              >
                <Scissors size={12} strokeWidth={2.4} aria-hidden="true" />
              </button>
            )}
            {parts.length > 1 && currentPart && !razor && !busy && (
              <PartMenu
                part={currentPart}
                left={`clamp(150px, calc((${pct(currentPart.s)} + ${pct(currentPart.e)}) / 2), calc(100% - 150px))`}
                onCut={toggleCut}
                onFast={soundFile ? undefined : toggleFast}
                onSpeed={pickSpeed}
                onQuiet={toggleQuiet}
                onHide={soundFile ? undefined : setHide}
                onHold={(on) => setMenuHold(on ? { i: currentPart.i, of: parts.length } : null)}
              />
            )}
          </div>
          {splits.length > 0 && (
            <div className="cut-bar" inert={busy}>
              <span className="cut-chip">
                {keptPieces.length} part{keptPieces.length === 1 ? "" : "s"} kept
              </span>
              {cutting && <span className="cut-chip out">{parts.filter((p) => p.cut).length} cut out</span>}
              {speeding && <span className="cut-chip fast">{keptParts.filter((p) => p.fast).length} sped through</span>}
              {hiding && <span className="cut-chip hid">{hidden.length} hidden</span>}
              <span className="muted">
                New length <b>{fmtTime(keptLength)}</b> of {fmtTime(Math.max(0, b - a))}
              </span>
              <span style={{ flex: 1 }} />
              {cutting && keptPieces.length > 1 && (
                <span className="seg" role="radiogroup" aria-label="Save as">
                  <button role="radio" aria-checked={!saveApart} className={!saveApart ? "on" : ""} onClick={() => setSaveApart(false)} title="The kept parts joined into one clip">
                    One clip
                  </button>
                  <button role="radio" aria-checked={saveApart} className={saveApart ? "on" : ""} onClick={() => setSaveApart(true)} title="Each kept part saved as a clip of its own">
                    Each part on its own
                  </button>
                </span>
              )}
              {keptPieces.length > 1 && !(cutting && saveApart) && !soundFile && (
                <Select
                  className="select"
                  value={joinStyle}
                  aria-label="Joins"
                  title="How the parts meet at each split: as they are, or a speed ramp (speeds up into it and slows back down after). Plays as it will look."
                  onChange={(e) => setJoinStyle(e.target.value as JoinStyle)}
                >
                  <option value="cut">{cutting ? "Joins: hard cut" : "Joins: as they are"}</option>
                  {(Object.keys(RAMPS) as (keyof typeof RAMPS)[]).map((k) => (
                    <option key={k} value={k}>
                      Joins: {RAMPS[k].label.toLowerCase()}
                    </option>
                  ))}
                </Select>
              )}
              <button className="btn small" onClick={clearCuts} title="Remove every split and cut">
                Clear cuts
              </button>
            </div>
          )}
          <Ruler duration={duration} onPointerDown={drag("seek")} />
          <div className="match-strip" ref={setMatchStrip} />
          <div className="transport edit-bar" inert={busy}>
            {/* Cropping hides the picture's controls: play stays at hand here. */}
            {cropping && (
              <button className="round icon" aria-label={playing ? "Pause" : "Play"} title="Play / pause (Space)" onClick={toggle}>
                {playing ? Icon.pause : Icon.play}
              </button>
            )}
            {cropping ? (
              <span className="transport-pill crop-tools" role="group" aria-label="Crop shape">
                {CROP_PRESETS.map(([name, r, hint]) => (
                  <button key={name} className={`btn pill ${cropRatio === r ? "on" : ""}`} aria-pressed={cropRatio === r} title={hint} onClick={() => pickRatio(r)}>
                    {name}
                  </button>
                ))}
                <span className="crop-sep" aria-hidden="true" />
                {(
                  [
                    ["crop", "Crop", "Cut the picture to the shape"],
                    ["blur", "Fit · blur", "Keep the whole picture, over a blurred copy of it"],
                    ["bars", "Fit · bars", "Keep the whole picture, with black bars"],
                  ] as const
                ).map(([m, name, hint]) => (
                  <button
                    key={m}
                    className={`btn pill ${fitMode === m ? "on" : ""}`}
                    aria-pressed={fitMode === m}
                    disabled={m !== "crop" && !cropRatio}
                    title={m !== "crop" && !cropRatio ? "Pick a shape first, like 9:16" : hint}
                    onClick={() => pickFit(m)}
                  >
                    {name}
                  </button>
                ))}
                <button className="round icon" aria-label="Reset crop" title="Keep the whole picture" onClick={() => { setCrop(null); setCropRatio(null); }}>
                  {Icon.reset}
                </button>
                <button className="btn primary crop-done" title="Done (Enter)" onClick={() => setCropping(false)}>
                  Done
                </button>
              </span>
            ) : (
              <span className="transport-pill">
              {!soundFile && (
              <>
              <button
                className={`btn pill ${cropped ? "on" : ""}`}
                aria-label={cropped ? (crop?.fit ? `Fit ${fitName}` : "Cropped") : "Crop"}
                title={cropped ? "Change the crop. Save trim, Export H.264 and Compress use it." : "Crop the picture, for example to 9:16 for TikTok or Shorts (C)"}
                disabled={!!playError}
                onClick={() => {
                  if (fullscreen) toggleFullscreen();
                  video.current?.pause();
                  setCropping(true);
                }}
              >
                <CropIcon size={15} strokeWidth={2} aria-hidden="true" />
                <span className="pill-label always">{cropped ? (crop?.fit ? `Fit ${fitName}` : "Cropped") : "Crop"} <kbd className="key-hint">C</kbd></span>
              </button>
              </>
              )}
              <button
                className={`btn pill ${razor ? "on" : ""}`}
                aria-label="Split"
                aria-pressed={razor}
                title={razor ? "Split tool is on: click the timeline to split (V to stop)" : "Split at the playhead (S), or press V for the split tool: click the timeline to split anywhere"}
                onClick={() => (razor ? setRazor(false) : splitAt(time))}
                disabled={!duration}
              >
                <Scissors size={15} strokeWidth={2} aria-hidden="true" />
                <span className="pill-label always">Split <kbd className="key-hint">S</kbd></span>
              </button>
              {trackTitles.length > 0 && (
                <span className="tip-anchor">
                  {tip === "audio" && (
                    <Tip place="above" title="Each sound on its own track" onDone={() => markTip("audio")}>
                      Game, mic and Discord each have their own track. Open them to mute parts or change a volume.
                    </Tip>
                  )}
                  <button
                    className={`btn pill studio-sound ${audioEditingOpen ? "on" : ""}`}
                    aria-expanded={audioEditingOpen}
                    aria-controls="studio-audio-editing"
                    onClick={() => {
                      markTip("audio");
                      setAudioEditingOpen((open) => !open);
                    }}
                    title={audioEditingOpen ? "Fold the audio tracks away" : "Show each audio track, to mute parts or change its volume"}
                  >
                    <Volume2 size={15} strokeWidth={2} aria-hidden="true" />
                    <span className="pill-label always">Sound{audioEdited && " · edited"}</span>
                  </button>
                </span>
              )}
              {clipKeys.length > 0 && path && (
                <button
                  className={`btn pill ${keysSide ? "on" : ""}`}
                  aria-pressed={!!keysSide}
                  title={keysSide ? "Leave the keys out of this clip" : "Draw the keys you pressed on the clip. Save puts them in the video; a Short is made without them"}
                  onClick={() => setKeysAt({ path, at: keysSide ? null : "left" })}
                >
                  <Keyboard size={15} strokeWidth={2} aria-hidden="true" />
                  <span className="pill-label always">Keys</span>
                </button>
              )}
              {noKeys && path && (
                <span className="tip-anchor">
                  {whyNoKeys === path && (
                    <Tip place="above" title="No keys in this clip" pulses={2} onDone={() => setWhyNoKeys(null)}>
                      {noKeysWhy(openClip?.folder ?? auto?.folder ?? "")}
                    </Tip>
                  )}
                  <button className="btn pill" aria-expanded={whyNoKeys === path} title="Why this clip doesn't show your keys" onClick={() => setWhyNoKeys(whyNoKeys === path ? null : path)}>
                    <Keyboard size={15} strokeWidth={2} aria-hidden="true" />
                    <span className="pill-label always">No keys</span>
                  </button>
                </span>
              )}
              {keysSide && path && (
                <button className="round icon" aria-label="Move the keys to the other corner" title="Move the keys to the other corner" onClick={() => setKeysAt({ path, at: keysSide === "left" ? "right" : "left" })}>
                  <MoveHorizontal size={15} strokeWidth={2} aria-hidden="true" />
                </button>
              )}
              {cutHistory.current.length > 0 && (
                <button className="round icon" aria-label="Undo cut" title="Undo the last split or cut (Ctrl+Z)" onClick={undoCut}>
                  <Undo2 size={15} strokeWidth={2} aria-hidden="true" />
                </button>
              )}
              </span>
            )}
            <span style={{ flex: 1 }} />
            {!cropping && (
            <span className="transport-pill trim-points">
              <button className="btn pill" aria-label="Start" title="Start the trim here (I)" onClick={() => setRange(([, y]) => [Math.min(time, y - 0.1), y])}>
                <span className="pill-label always">Start <kbd className="key-hint">I</kbd></span>
              </button>
              <span className="mono tl-times" title="Start, end and length of the trim">
                {fmtTime(a)} – {fmtTime(b)} <span className="muted">· {fmtTime(Math.max(0, b - a))}</span>
              </span>
              <button className="btn pill" aria-label="End" title="End the trim here (O)" onClick={() => setRange(([x]) => [x, Math.max(time, x + 0.1)])}>
                <span className="pill-label always">End <kbd className="key-hint">O</kbd></span>
              </button>
              {!wholeRange && (
                <button className="round icon" aria-label="Reset trim" title="Use the whole clip" onClick={() => setRange([0, duration])}>
                  {Icon.reset}
                </button>
              )}
            </span>
            )}
          </div>
          {trackTitles.length > 0 && <>
            {/* The audio tracks: Sound opens them (Settings → Sound decides whether they start open). */}
            <div id="studio-audio-editing" hidden={!audioEditingOpen} inert={busy}>
            {audioEditingOpen && <AudioLanes
              titles={trackTitles}
              waves={waves}
              cleaned={Object.fromEntries(Object.entries(cleaned).map(([i, c]) => [i, c.wave]))}
              canClean={(title, i) => i > 0 && !!tracks?.extra.some((t) => t.index === i) && /\bmic/i.test(title)}
              edits={audioEdits}
              setEdits={setAudioEdits}
              duration={duration}
              time={time}
              range={range}
              onSeek={seek}
              hidden={tracks?.mix ?? null}
            />}
            </div>
          </>}
          <div className="tl-foot">
            <span>Space play · &lt; &gt; speed · hold the picture for fast · V split tool · I / O set points · S split · Del cut out part · ← → 5 s · Shift+← → one frame · ↑ ↓ volume · M mute · C crop · T hide or show tools · F fullscreen</span>
          </div>
        </div>

        <aside className="side" ref={sideRef}>
          {narrow && (
            <div className="side-tabs" role="tablist" aria-label="Editing tools">
              {SIDE_TABS.filter(([id]) => (id !== "audio" || hasPreviewAudio) && !(soundFile && (id === "share" || id === "save"))).map(([id, label]) => (
                <button key={id} role="tab" aria-selected={sideTab === id} className={`tab ${sideTab === id ? "on" : ""}`} onClick={() => setSideTab(id)}>
                  {label}
                </button>
              ))}
            </div>
          )}
          <div className={group("details")}>
          <StreamersPanel clip={clips?.find((c) => c.path === path)} duration={duration} settings={settings} video={video} strip={matchStrip} onMoments={setMatchMoments} onSeek={(t) => seek(Math.max(0, t - KILL_LEAD))} />
          <div className="label">File</div>
          <div className="facts">
            <span>Video</span>
            <span>{info ? `${codecLabel(info.codec)} · ${info.height}p${Math.round(info.fps)}` : "…"}</span>
            <span>Container</span>
            <span>{info ? info.container.split(",")[0].toUpperCase() : "…"}</span>
            <span>Audio</span>
            <span>{info ? (info.audioTracks ? `${info.audioTracks} track(s)` : "None") : "…"}</span>
            <span>Size</span>
            <span>{fmtSize(clips?.find((c) => c.path === path)?.size ?? auto?.size ?? 0)}</span>
            {(clips?.find((c) => c.path === path) ?? auto)?.modified ? (
              <>
                <span>Date</span>
                <span>
                  {new Date((clips?.find((c) => c.path === path) ?? auto)!.modified).toLocaleString(undefined, { weekday: "short", month: "short", day: "numeric", year: "numeric", hour: "numeric", minute: "2-digit" })}
                </span>
              </>
            ) : null}
            {onSpoiler && (
              <>
                <span>Spoiler</span>
                <span>
                  <button
                    className="file-chip"
                    aria-pressed={spoiler.marked}
                    onClick={() => onSpoiler([path], !spoiler.marked)}
                    title={spoiler.marked ? "Show it normally again" : "Blur it everywhere until clicked, and post it to Discord as a spoiler"}
                  >
                    {spoiler.marked ? "Marked: show it again" : "Mark as spoiler"}
                  </button>
                </span>
              </>
            )}
            {openClip && !auto && !soundFile && (
              <>
                <span>Folder</span>
                <span>
                  <button className="file-chip" disabled={!onMoveTo || busy} onClick={() => setMovePick(true)} title={`${openClip.folder || "No folder"}: move this clip to another game's folder`}>
                    <GameIcon name={openClip.folder || "Desktop"} size={14} />
                    <span className="file-chip-name">{openClip.folder || "No folder"}</span>
                    <UiIcon name="chevron" size={12} />
                  </button>
                </span>
                <span>Collections</span>
                <span className="file-chips">
                  {(settings?.collections ?? [])
                    .filter((c) => c.clips.includes(spoilerKey(openClip.path)))
                    .map((c) => (
                      <span key={c.id} className="file-chip" title={c.name}>
                        <span className="file-chip-name">{c.name}</span>
                        <button
                          className="file-chip-x"
                          aria-label={`Take this clip out of ${c.name}`}
                          title={`Take this clip out of ${c.name}`}
                          onClick={() =>
                            setSure({
                              title: `Take this clip out of “${c.name}”?`,
                              body: "The clip itself stays in Clips. Only the collection changes.",
                              yes: "Take it out",
                              run: () =>
                                update({
                                  collections: (settings?.collections ?? []).map((x) =>
                                    x.id === c.id ? { ...x, clips: x.clips.filter((k) => k !== spoilerKey(openClip.path)) } : x,
                                  ),
                                }),
                            })
                          }
                        >
                          <UiIcon name="close" size={11} />
                        </button>
                      </span>
                    ))}
                  <button className="file-chip add" onClick={() => setCollectPick(true)}>
                    + Add
                  </button>
                </span>
              </>
            )}
          </div>
          {movePick && openClip && onMoveTo && (
            <MoveToDialog
              count={1}
              folders={[...new Map((clips ?? []).filter((c) => c.folder).map((c) => [c.folder.toLowerCase(), c.folder])).values()]}
              current={openClip.folder || null}
              busy={false}
              onCancel={() => setMovePick(false)}
              onMove={(to) => {
                setMovePick(false);
                setSure({
                  title: `Move this clip to ${to}?`,
                  body: `The file moves into the ${to} folder. You can undo it right after.`,
                  yes: "Move it",
                  run: () => {
                    const from = openClip.path;
                    video.current?.pause();
                    void onMoveTo([from], to).then((ok) => ok && setMovedTo({ name: openClip.name, folder: to, from }));
                  },
                });
              }}
            />
          )}
          {collectPick && openClip && settings && (
            <CollectPicker
              paths={[openClip.path]}
              settings={settings}
              update={(p) => void update(p)}
              onClose={() => setCollectPick(false)}
              onToast={(text, err) => setResult({ text, err })}
            />
          )}
          {sure && (
            <div className="modal-backdrop" onClick={() => setSure(null)}>
              <div
                className="modal"
                role="alertdialog"
                aria-modal="true"
                aria-labelledby="studio-sure-title"
                onClick={(e) => e.stopPropagation()}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    setSure(null);
                  }
                }}
              >
                <h2 id="studio-sure-title">{sure.title}</h2>
                <p className="muted" style={{ margin: 0 }}>
                  {sure.body}
                </p>
                <div className="row" style={{ justifyContent: "flex-end", gap: 8 }}>
                  <button className="btn" autoFocus onClick={() => setSure(null)}>
                    Cancel
                  </button>
                  <button
                    className="btn primary"
                    onClick={() => {
                      sure.run();
                      setSure(null);
                    }}
                  >
                    {sure.yes}
                  </button>
                </div>
              </div>
            </div>
          )}
          </div>

          {/* The extra tracks' players stay in the page whether or not the audio tracks are
              open: folding the tracks only hides the controls, never the sound. */}
          {hasPreviewAudio && tracks && (
            <div className={group("audio")} hidden={!audioEditingOpen && !(narrow && sideTab === "audio")}>
              <div className="label">Preview audio</div>
              <div className="stack">
                {/* A track that's the others already mixed isn't listed: it's never heard or saved. */}
                {[{ index: 0, title: tracks.firstTitle, path: "" }, ...tracks.extra].filter((t) => t.index !== tracks.mix).map((t) => {
                  const off = !!trackMuted[t.title] || tv(t.title) === 0;
                  return (
                    <div key={t.index} className="row track-row">
                      <button
                        className="round small-round"
                        aria-label={off ? `Unmute ${t.title}` : `Mute ${t.title}`}
                        aria-pressed={off}
                        onClick={() =>
                          tv(t.title) === 0 ? setTrack(t.title, 1) : setTrackMuted((m) => ({ ...m, [t.title]: !m[t.title] }))
                        }
                      >
                        <SpeakerIcon level={off ? 0 : tv(t.title)} />
                      </button>
                      <span className="track-name" title={t.title}>
                        {t.title.replace(" audio", "")}
                      </span>
                      <Slider
                        aria-label={`${t.title} volume`}
                        value={off ? 0 : Math.round(tv(t.title) * 100)}
                        onValue={(v) => setTrack(t.title, v / 100)}
                        style={{ flex: 1, width: 0 }}
                      />
                      <span className="mono" style={{ width: 34, textAlign: "right", fontSize: 11 }}>
                        {off ? "Off" : `${Math.round(tv(t.title) * 100)}%`}
                      </span>
                    </div>
                  );
                })}
                <span className="muted" style={{ fontSize: 11, lineHeight: 1.5 }}>
                  Only changes what you hear here. To change the saved file, use the track's Volume under the timeline.
                </span>
              </div>
              {[...tracks.extra, ...Object.entries(cleaned).map(([i, c]) => ({ index: cleanKey(+i), path: c.path }))].map((t) => (
                <audio
                  key={`${t.path}#${reload}`}
                  ref={(el) => {
                    if (el) extraAudio.current.set(t.index, el);
                    else extraAudio.current.delete(t.index);
                  }}
                  crossOrigin={mediaCors(mediaSrc(t.path))}
                  src={mediaSrc(t.path)}
                  preload="auto"
                  onLoadedData={() => {
                    syncExtra(true);
                    applyVolumes.current();
                  }}
                />
              ))}
            </div>
          )}
          <div className={group("details")}>
          <HealthNotice
            path={path}
            health={health}
            busy={busy}
            onHeal={() => {
              video.current?.pause();
              setHealOpen(true);
            }}
            onRescued={(p) => onRescued?.(p)}
          />
          {mp4 && path && (
            <MakeMp4
              path={path}
              codec={info ? codecLabel(info.codec) : "this video"}
              start={mp4}
              noReplace={noReplace}
              inNas={inNas}
              edited={!!editsForSave || !!cropForSave}
              onMake={makeMp4}
              onClose={() => setMp4(null)}
            />
          )}
          {healOpen && health && clips?.find((c) => c.path === path) && (
            <HealReview
              clips={clips.filter((c) => c.path === path)}
              health={{ [path]: health }}
              onClose={() => setHealOpen(false)}
              onToast={(text, err) => setResult({ text, err })}
              onHealed={() => {
                onDone();
                setReload((k) => k + 1);
              }}
            />
          )}
          </div>
          {!soundFile && (
          <>
          <div className={group("share")} ref={shareBox}>
          <div className="label">Share</div>
          {hidden.length > 0 && <span className="file-why hide-why">{saveFirst}</span>}
          <div inert={hidden.length > 0}>
          <SharePanel path={path} size={(clips ?? []).find((c) => c.path === path)?.size ?? auto?.size} settings={settings} progress={uploads?.[path]} links={links?.[path]} onShare={(r) => (auto ? keepAuto().then((p) => onShare?.({ ...r, path: p })).catch((e) => setResult({ text: errText(e), err: true })) : onShare?.(r))} hasSound={!!info?.audioTracks} />
          {!!info?.audioTracks && (
            <div className="stack" style={{ marginTop: 8 }}>
              <div className="row">
                <button
                  className="btn block"
                  style={{ flex: 1 }}
                  disabled={busy}
                  title="Just the sound of your trimmed part as an MP3, with your audio changes"
                  onClick={() => {
                    const k = audioOnly === "all" ? null : Number(audioOnly);
                    const label = k == null ? "audio" : (trackTitles[k] ?? `track ${k + 1}`).replace(/ audio$/i, "");
                    run("Exporting audio…", (p) => api.exportAudio(p, a, b, k, label, editsForSave));
                  }}
                >
                  Save as MP3
                </button>
                <Select className="select" aria-label="Which audio" value={audioOnly} onChange={(e) => setAudioOnly(e.target.value)}>
                  <option value="all">All tracks</option>
                  {trackTitles.map((t, k) => (
                    <option key={k} value={String(k)}>
                      {t.replace(/ audio$/i, "")}
                    </option>
                  ))}
                </Select>
              </div>
              <span className="file-why">Save as MP3 keeps the part you trimmed. Share sound only sends the whole saved clip's sound.</span>
            </div>
          )}
          </div>
          </div>
          <div className={group("save")}>
          <div className="label">This file only</div>
          <div className="stack">
            {!soundFile && (
              <button className="btn block" onClick={() => setShortOpen(true)} disabled={busy} title="A vertical 9:16 copy for YouTube Shorts, TikTok and Reels">
                Make a Short…
              </button>
            )}
            <button className="btn block" onClick={() => api.reveal(path)}>
              Show in Explorer
            </button>
            <button className="btn block" disabled={busy} onClick={() => askMp4("same")}>
              {path.toLowerCase().endsWith(".mp4") ? "Make an H.264 MP4…" : "Make an MP4…"}
            </button>
            <DiagnosticsButton clip={path} label="Report a problem with this clip…" />
            <button
              className="btn block"
              style={{ color: "#ffb3b3" }}
              disabled={busy}
              onClick={() => {
                video.current?.pause();
                if (auto) void onDeleteAuto?.([auto]);
                else onDelete([path]);
              }}
            >
              Delete this clip…
            </button>
          </div>
          <details className="file-more">
            <summary>More options</summary>
            {hidden.length > 0 && <span className="file-why hide-why">{saveFirst}</span>}
            <div className="stack" inert={hidden.length > 0}>
              <div className="row">
                <button
                  className="btn block"
                  style={{ flex: 1 }}
                  disabled={busy}
                  onClick={() => run(`Compressing to ${targetMb} MB…`, (p) => api.compress(p, targetMb, replace, editsForSave, cropForSave), replace)}
                >
                  Compress to
                </button>
                <Select
                  className="select"
                  aria-label="Target size"
                  value={targetMb}
                  onChange={(e) => setTargetMb(Number(e.target.value))}
                >
                  <option value={10}>10 MB</option>
                  <option value={20}>20 MB</option>
                  <option value={25}>25 MB</option>
                  <option value={50}>50 MB</option>
                  <option value={100}>100 MB</option>
                  <option value={200}>200 MB</option>
                  <option value={300}>300 MB</option>
                  <option value={500}>500 MB</option>
                </Select>
              </div>
              <span className="file-why">Small enough to send on Discord (20 MB without Nitro).</span>
            </div>
          </details>
          <label className="row" style={{ fontSize: 13, color: "var(--text-2)", cursor: "pointer" }}>
            <input
              type="checkbox"
              className="switch"
              checked={replace}
              disabled={noReplace || busy}
              onChange={(e) => update({ replaceOriginalOnEdit: e.target.checked })}
            />
            Replace the original with my edit
          </label>
          <span className="muted" style={{ fontSize: 12, lineHeight: 1.5 }}>
            {noReplace
              ? "This clip is on a network folder, which has no Recycle Bin, so edits are always saved as new files next to it."
              : replace && inNas
              ? "Trims, crops and compresses replace this clip on the NAS and keep its date. The old version goes to the NAS app's Trash for 30 days."
              : replace
              ? "Trims, crops and compresses overwrite this file and keep its date. The old version goes to the Recycle Bin."
              : "The original is kept. Edits are saved as new files next to it."}
          </span>
          </div>
          </>
          )}
          {job && (
            <div className="result job-progress">
              {job.label.replace("…", "")}
              {jobPct != null ? ` ${jobPct}%` : "…"}
              <span className="job-bar"><span style={{ width: `${jobFill ?? 0}%` }} /></span>
            </div>
          )}
          {result && (
            <div className={`result ${result.err ? "err" : ""}`}>
              {result.text}
              {result.path && (
                <div className="row" style={{ marginTop: 8 }}>
                  {/\.mp3$/i.test(result.path) ? (
                    <button className="btn small" onClick={() => onSeeInClips(result.path!)}>
                      See it in Clips
                    </button>
                  ) : (
                    <button className="btn small" onClick={() => onOpen(result.path!)}>
                      Open it
                    </button>
                  )}
                  <button className="btn small" onClick={() => api.reveal(result.path!)}>
                    Show
                  </button>
                </div>
              )}
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}

/** What to do with the part of the clip the playhead is in, just above it on the
 *  timeline: cut it out, speed through it (at a speed picked from its length, or
 *  yours), or keep it as it is. */
function PartMenu({ part, left, onCut, onFast, onSpeed, onQuiet, onHide, onHold }: {
  part: { i: number; s: number; e: number; cut: boolean; fast: boolean; speed: number; quiet: boolean; hide?: HideOpts };
  left: string;
  onCut: () => void;
  /** Missing for an MP3 (no speeding through). */
  onFast?: () => void;
  onSpeed: (x: number) => void;
  onQuiet: () => void;
  /** Missing for an MP3 (no picture to hide). null: show it again. */
  onHide?: (h: HideOpts | null, typing?: boolean) => void;
  /** The mouse is over it (or left) */
  onHold: (on: boolean) => void;
}) {
  // Gone while the mouse was on it (the split tool): let go of its part.
  const hold = useRef(onHold);
  hold.current = onHold;
  useEffect(() => () => hold.current(false), []);
  const len = part.e - part.s;
  const th = through(len, part.speed);
  const hide = part.hide;
  // "Your own" picked: stays open while the words happen to match a ready-made one.
  const [ownFor, setOwnFor] = useState<number | null>(null);
  const own = !!hide && (ownFor === part.i || !HIDE_TEXTS.includes(hide.text));
  // Centred over its part, but never past the timeline's edges: near the end of a clip the
  // wide Speed row would run off the right side, out of reach.
  const box = useRef<HTMLDivElement>(null);
  const [nudge, setNudge] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    const area = el?.offsetParent?.getBoundingClientRect();
    if (!el || !area) return;
    const fit = () => {
      // Measured where it would sit unnudged, then put back as it was.
      const was = el.style.transform;
      el.style.transform = "translateX(-50%)";
      const r = el.getBoundingClientRect();
      const pad = 4;
      const n = r.width >= area.width - 2 * pad ? area.left + pad - r.left : Math.min(0, area.right - pad - r.right) + Math.max(0, area.left + pad - r.left);
      el.style.transform = was;
      setNudge(Math.round(n));
    };
    fit();
    window.addEventListener("resize", fit);
    return () => window.removeEventListener("resize", fit);
  }, [left, part.cut, part.fast, part.speed, part.quiet, part.hide, own]);
  return (
    <div ref={box} className="part-menu" style={{ left, transform: `translateX(calc(-50% + ${nudge}px))` }} role="group" aria-label="This part" onPointerEnter={() => onHold(true)} onPointerLeave={() => onHold(false)} onPointerDown={(e) => e.stopPropagation()} onClick={(e) => e.stopPropagation()}>
      {part.cut ? (
        <button className="btn pill" onClick={onCut} title="Keep this part after all (Delete)">
          <Undo2 size={14} strokeWidth={2} aria-hidden="true" />
          Keep this part
        </button>
      ) : part.fast ? (
        <>
          <span className="part-menu-label">
            <FastForward size={14} strokeWidth={2} aria-hidden="true" />
            Speed
          </span>
          {PART_SPEEDS.map((x) => (
            <button key={x} className={`btn pill ${part.speed === x ? "on" : ""}`} aria-pressed={part.speed === x} onClick={() => onSpeed(x)} title={x === autoSpeed(len) ? "The speed picked for a part this long" : undefined}>
              {x}×
            </button>
          ))}
          <span className="muted mono part-menu-len">{th ? `${fmtTime(len)} → ${throughLen(th).toFixed(1)} s` : "too short"}</span>
          <button
            className={`btn pill ${part.quiet ? "on" : ""}`}
            aria-pressed={part.quiet}
            onClick={onQuiet}
            title={part.quiet ? "Play this part's sound again" : "Mute this part while it speeds up, flies by and slows down"}
          >
            {part.quiet ? <VolumeX size={14} strokeWidth={2} aria-hidden="true" /> : <Volume2 size={14} strokeWidth={2} aria-hidden="true" />}
            {part.quiet ? "Muted" : "Sound"}
          </button>
          <button className="btn pill" onClick={onFast} title="Play this part at normal speed again">
            Normal
          </button>
        </>
      ) : hide && onHide ? (
        <>
          {HIDE_TEXTS.map((t) => (
            <button key={t} className={`btn pill ${!own && hide.text === t ? "on" : ""}`} aria-pressed={!own && hide.text === t} onClick={() => (setOwnFor(null), onHide({ ...hide, text: t }))}>
              {t}
            </button>
          ))}
          {own ? (
            <input
              className="part-menu-text"
              aria-label="What the hidden part says"
              autoFocus={ownFor === part.i}
              maxLength={30}
              value={hide.text}
              onChange={(e) => onHide({ ...hide, text: e.target.value }, true)}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
              }}
            />
          ) : (
            <button className="btn pill" onClick={() => (setOwnFor(part.i), onHide(hide))} title="Write what it says">
              Your own
            </button>
          )}
          <button className={`btn pill ${hide.quiet ? "on" : ""}`} aria-pressed={hide.quiet} onClick={() => onHide({ ...hide, quiet: !hide.quiet })} title={hide.quiet ? "Play this part's sound again" : "Mute this part"}>
            {hide.quiet ? <VolumeX size={14} strokeWidth={2} aria-hidden="true" /> : <Volume2 size={14} strokeWidth={2} aria-hidden="true" />}
            {hide.quiet ? "Muted" : "Sound"}
          </button>
          <button className="btn pill" onClick={() => onHide(null)} title="Show this part's picture again">
            Show again
          </button>
        </>
      ) : (
        <>
          <button className="btn pill" onClick={onCut} title="Cut this part out (Delete)">
            <Eraser size={14} strokeWidth={2} aria-hidden="true" />
            Cut out <kbd className="key-hint">Del</kbd>
          </button>
          {onFast && (
            <button className="btn pill" onClick={onFast} disabled={len < 1} title={len < 1 ? "Too short to speed up" : "Speed through this part instead of cutting it out: it speeds up smoothly, then slows back down"}>
              <FastForward size={14} strokeWidth={2} aria-hidden="true" />
              Speed up · {autoSpeed(len)}×
            </button>
          )}
          {onHide && (
            <button className="btn pill" onClick={() => (setOwnFor(null), onHide({ text: HIDE_TEXTS[0], quiet: false }))} title="Cover this part with a plain screen. Its sound stays on unless you mute it, and the clip keeps its length">
              <EyeOff size={14} strokeWidth={2} aria-hidden="true" />
              Hide
            </button>
          )}
        </>
      )}
    </div>
  );
}

/* The timeline's split / cut / speed-up animations run as Web Animations, not CSS ones:
   they play even with Windows animations off (reduced motion switches off every CSS
   animation in the app), because they're how you see what the click did. */

/** A split: scissors slice down through the bar, then the gap opens. */
function SliceFx({ left }: { left: string }) {
  const icon = useRef<HTMLSpanElement>(null);
  const line = useRef<HTMLElement>(null);
  const gap = useRef<HTMLElement>(null);
  useEffect(() => {
    const all = [
      icon.current?.animate(
        [
          { transform: "translate(-50%, -34px)", opacity: 0 },
          { transform: "translate(-50%, -24px)", opacity: 1, offset: 0.15 },
          { transform: "translate(-50%, 44px)", opacity: 1, offset: 0.8 },
          { transform: "translate(-50%, 52px)", opacity: 0 },
        ],
        { duration: 900, easing: "ease-in-out", fill: "both" },
      ),
      line.current?.animate(
        [{ transform: "scaleY(0)", opacity: 1 }, { transform: "scaleY(1)", opacity: 1, offset: 0.8 }, { transform: "scaleY(1)", opacity: 0 }],
        { duration: 950, delay: 100, easing: "ease-in-out", fill: "both" },
      ),
      gap.current?.animate([{ width: "0px" }, { width: "10px", offset: 0.4 }, { width: "4px" }], { duration: 600, delay: 800, easing: "cubic-bezier(.2, 1.5, .4, 1)", fill: "both" }),
    ];
    return () => all.forEach((a) => a?.cancel());
  }, []);
  return (
    <div className="fx-slice" style={{ left }} aria-hidden="true">
      <i ref={gap} className="fx-slice-gap" />
      <i ref={line} className="fx-slice-line" />
      <span ref={icon} className="fx-slice-icon">
        <Scissors size={16} strokeWidth={2.2} />
      </span>
    </div>
  );
}

type PartFxInfo = { kind: "cut" | "fast"; s: number; e: number; n: number; ratio: number; label: string };

/** A part just cut out (it pinches shut, then says how much time came off) or sped up (it
 *  shrinks to its new length for a beat, then springs back), over its mark on the timeline. */
function PartFx({ fx, left, width }: { fx: PartFxInfo; left: string; width: string }) {
  const block = useRef<HTMLDivElement>(null);
  const chip = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const r = Math.max(0.04, Math.min(1, fx.ratio));
    const all = [
      fx.kind === "cut"
        ? block.current?.animate(
            [{ transform: "scaleX(1)", opacity: 1 }, { transform: "scaleX(0.04)", opacity: 1, offset: 0.85 }, { transform: "scaleX(0.04)", opacity: 0 }],
            { duration: 560, delay: 120, easing: "cubic-bezier(.6, 0, .4, 1)", fill: "both" },
          )
        : block.current?.animate(
            [
              { transform: "scaleX(1)", opacity: 1 },
              { transform: `scaleX(${r})`, opacity: 1, offset: 0.4 },
              { transform: `scaleX(${r})`, opacity: 1, offset: 0.58 },
              { transform: "scaleX(1)", opacity: 0.6, offset: 0.92 },
              { transform: "scaleX(1)", opacity: 0 },
            ],
            { duration: 1350, delay: 150, easing: "cubic-bezier(.5, 0, .3, 1)", fill: "both" },
          ),
      chip.current?.animate(
        [
          { opacity: 0, transform: "translate(-50%, 4px)" },
          { opacity: 1, transform: "translate(-50%, 0)", offset: 0.12 },
          { opacity: 1, transform: "translate(-50%, 0)", offset: 0.8 },
          { opacity: 0, transform: "translate(-50%, 0)" },
        ],
        { duration: 1700, delay: fx.kind === "cut" ? 600 : 350, fill: "both" },
      ),
    ];
    return () => all.forEach((a) => a?.cancel());
  }, [fx]);
  return (
    <div className={`fx-part ${fx.kind}`} style={{ left, width }} aria-hidden="true">
      <div ref={block} className="fx-part-block" />
      {fx.label && (
        <span ref={chip} className="fx-part-chip mono">
          {fx.label}
        </span>
      )}
    </div>
  );
}
