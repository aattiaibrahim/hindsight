/** Montage highlights by sound, saves and marks (montage_moments.rs), and picking the best. */
export type Reason = "kill" | "marked" | "saved" | "gunfire" | "explosion" | "mic" | "friends" | "screen";
export type Moment = { at: number; start: number; end: number; reasons: Reason[]; score: number; evidence?: string };
/** A moment in one source clip. `order`: the clip's place (montage order, or date for Make one for me). */
export type Found<C> = { clip: C; length: number; moment: Moment; order: number };

export const REASON_LABEL: Record<Reason, string> = {
  kill: "Kill",
  marked: "You marked it",
  saved: "Saved here",
  gunfire: "Gunfire burst",
  explosion: "Explosion",
  mic: "Mic got loud",
  friends: "Friends got loud",
  screen: "Seen on screen",
};
const SOUND: Reason[] = ["gunfire", "explosion", "mic", "friends"];
const SAVES: Reason[] = ["saved", "marked"];
/** A real moment: a kill (exact or seen on screen), a save or a mark. Loud sound alone isn't one. */
export const isReal = (m: Moment) => m.reasons.some((r) => r === "kill" || r === "screen" || SAVES.includes(r));

/** Only the reasons asked for; null when none of the moment's reasons are. */
export function keepReasons(m: Moment, look: { sound: boolean; saves: boolean }): Moment | null {
  const reasons = m.reasons.filter((r) => (look.sound && SOUND.includes(r)) || (look.saves && SAVES.includes(r)) || r === "screen" || r === "kill");
  return reasons.length ? { ...m, reasons } : null;
}

/** A screen-reading AI detection as a moment, or merged into a moment it overlaps. */
export function addScreenMoment(list: Moment[], at: number, length: number, evidence: string): Moment[] {
  const m: Moment = { at, start: Math.max(0, at - 4), end: Math.min(length, at + 3), reasons: ["screen"], score: 4, evidence };
  const i = list.findIndex((x) => m.start <= x.end - 1 && m.end >= x.start + 1);
  if (i < 0) return [...list, m].sort((a, b) => a.start - b.start);
  const x = list[i];
  const merged: Moment = { ...x, start: Math.min(x.start, m.start), end: Math.max(x.end, m.end), reasons: x.reasons.includes("screen") ? x.reasons : [...x.reasons, "screen"], score: x.score + 4, evidence };
  return list.map((y, j) => (j === i ? merged : y));
}

/** In the order they'd play: by clip, then by time in the clip. */
export function inOrder<C>(found: Found<C>[]): Found<C>[] {
  return [...found].sort((a, b) => a.order - b.order || a.moment.start - b.moment.start);
}

/** The strongest moments filling about `target` seconds, at most `perClip` from one
 *  clip (so one long fight doesn't fill it), in the order they'd play. Two from one clip
 *  are at least `GAP` s apart, so the same footage never plays twice. */
const GAP = 2;
export function pickBest<C>(found: Found<C>[], target: number, perClip = 2): Found<C>[] {
  const used = new Map<C, number>();
  const out: Found<C>[] = [];
  let total = 0;
  for (const f of [...found].sort((a, b) => b.moment.score - a.moment.score)) {
    if (total >= target) break;
    const n = used.get(f.clip) ?? 0;
    if (n >= perClip) continue;
    if (out.some((o) => o.clip === f.clip && f.moment.start < o.moment.end + GAP && f.moment.end > o.moment.start - GAP)) continue;
    used.set(f.clip, n + 1);
    out.push(f);
    total += f.moment.end - f.moment.start;
  }
  return inOrder(out);
}

/** How far back "When" reaches, as a start time (ms). */
export function since(when: "today" | "week" | "month", now = new Date()): number {
  const d = new Date(now);
  d.setHours(0, 0, 0, 0);
  if (when === "week") d.setDate(d.getDate() - 6);
  if (when === "month") d.setDate(d.getDate() - 29);
  return d.getTime();
}
