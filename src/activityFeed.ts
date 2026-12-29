// The Notifications page's activity feed: what Hindsight did lately, newest first.
// Saved clips come from the library itself (so their history is always there), what
// the NAS did from its log (kept here across restarts, the app only holds the last 30),
// and updates from the versions this install has run.
import type { ClipFile, NasEvent } from "./api";

export type ActivityKind = "clips" | "nas-ok" | "nas-info" | "nas-bad" | "update";
export type Activity = {
  id: string;
  at: number;
  kind: ActivityKind;
  title: string;
  detail?: string;
  /** Clips: the newest one (its picture, and what a click opens) and how many. */
  clip?: ClipFile;
  count?: number;
  /** The game it's about, for its logo */
  game?: string;
  /** Updates: the version. */
  version?: string;
};

const DAY = 86_400_000;
/** How far back the feed goes. */
export const FEED_DAYS = 30;
/** Clips of one game saved within this of each other are one line ("4 clips saved"). */
const SESSION_GAP = 2 * 3600_000;

/**
 * Saved clips, a line per game session: clips of the same game, each saved within two
 * hours of the one before. Other recorders' folders aren't Hindsight's doing, so they
 * don't count.
 */
export function clipActivity(clips: ClipFile[], now = Date.now()): Activity[] {
  const from = now - FEED_DAYS * DAY;
  const recent = clips.filter((c) => c.location !== "linked" && c.modified >= from && c.modified <= now + DAY).sort((a, b) => b.modified - a.modified);
  const out: Activity[] = [];
  // The open session of each game, newest first; a game's older clips join it while
  // each one is close enough to the last one added.
  const open = new Map<string, { item: Activity; oldest: number }>();
  for (const c of recent) {
    const s = open.get(c.folder);
    if (s && s.oldest - c.modified <= SESSION_GAP) {
      s.item.count = (s.item.count ?? 1) + 1;
      s.oldest = c.modified;
      continue;
    }
    const item: Activity = { id: `clips:${c.path}`, at: c.modified, kind: "clips", title: "", clip: c, count: 1, game: c.folder };
    open.set(c.folder, { item, oldest: c.modified });
    out.push(item);
  }
  for (const a of out) {
    const n = a.count ?? 1;
    a.title = `${n === 1 ? "Clip saved" : `${n} clips saved`} · ${a.clip!.folder}`;
  }
  return out;
}

/**
 * The NAS log kept here, merged with what the app says now; a month at most, newest first.
 * The app moves a line's time when the same line comes again (a lost connection noticed
 * on every pass), so a line next to the same line is one: the newest.
 */
export function mergeNasLog(kept: NasEvent[], now: NasEvent[], at = Date.now()): NasEvent[] {
  const seen = new Set<string>();
  const out: NasEvent[] = [];
  for (const e of [...now, ...kept].sort((a, b) => b.at - a.at)) {
    const k = `${e.at}|${e.text}`;
    if (seen.has(k) || e.at < at - FEED_DAYS * DAY || out[out.length - 1]?.text === e.text) continue;
    seen.add(k);
    out.push(e);
  }
  return out.slice(0, 300);
}

/** `games`: your clips' folders, to tell which game a line names ("Copied VALORANT 2026-….mkv"). */
export function nasActivity(log: NasEvent[], games: string[] = []): Activity[] {
  const longest = [...games].sort((a, b) => b.length - a.length);
  const named = (text: string) => longest.find((g) => ` ${text} `.includes(` ${g} `));
  return log.map((e) => ({ id: `nas:${e.at}:${e.text}`, at: e.at, kind: e.kind === "ok" ? "nas-ok" : e.kind === "bad" ? "nas-bad" : "nas-info", title: e.text, game: e.game ?? named(e.text) }));
}

/** When this install first ran each version (version -> ms); the newest one is added now. */
export function noteVersion(seen: Record<string, number>, version: string, now = Date.now()): Record<string, number> {
  return seen[version] ? seen : { ...seen, [version]: now };
}

export function updateActivity(seen: Record<string, number>, titleOf: (v: string) => string | undefined): Activity[] {
  return Object.entries(seen).map(([v, at]) => ({ id: `update:${v}`, at, kind: "update", title: `Updated to ${v}`, detail: titleOf(v), version: v }));
}

/** The whole feed, newest first. */
export function feed(...parts: Activity[][]): Activity[] {
  return parts.flat().sort((a, b) => b.at - a.at);
}

/** "Today", "Yesterday", then "Monday, Dec 1" (with the year if it isn't this one). */
export function dayHeading(ms: number, now = Date.now()) {
  const d = new Date(ms);
  const t = new Date(now);
  if (d.toDateString() === t.toDateString()) return "Today";
  t.setDate(t.getDate() - 1);
  if (d.toDateString() === t.toDateString()) return "Yesterday";
  return d.toLocaleDateString(undefined, { weekday: "long", month: "short", day: "numeric", ...(d.getFullYear() !== new Date(now).getFullYear() ? { year: "numeric" } : {}) });
}
