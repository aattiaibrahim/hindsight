import type { ClipFile, ValorantStat } from "./api";
import { clipSpan } from "./clipTime.ts";

/** Totals for some matches. A draw counts in everything but the win rate. */
export function totals(list: ValorantStat[]) {
  const sum = (f: (s: ValorantStat) => number) => list.reduce((n, s) => n + f(s), 0);
  const won = list.filter((s) => s.won > s.lost).length;
  const lost = list.filter((s) => s.won < s.lost).length;
  const shots = list.filter((s) => s.hs != null);
  return {
    games: list.length,
    won,
    lost,
    win: won + lost ? Math.round((100 * won) / (won + lost)) : null,
    kd: (sum((s) => s.kda[0]) / Math.max(1, sum((s) => s.kda[1]))).toFixed(2),
    hs: shots.length ? Math.round(shots.reduce((n, s) => n + s.hs!, 0) / shots.length) : null,
    acs: Math.round(sum((s) => s.score) / Math.max(1, sum((s) => s.won + s.lost))),
  };
}

/** Your best agents or maps by win rate, without those you've hardly played. */
export function best(list: ValorantStat[], of: "agent" | "map") {
  const by = new Map<string, ValorantStat[]>();
  for (const s of list) by.set(s[of], [...(by.get(s[of]) ?? []), s]);
  const enough = Math.max(1, Math.round(list.length / 20));
  return [...by]
    .filter(([name, l]) => name && l.length >= enough)
    .map(([name, l]) => ({ name, ...totals(l) }))
    .sort((a, b) => (b.win ?? 0) - (a.win ?? 0) || b.games - a.games)
    .slice(0, 5);
}

const midnight = (ms: number) => new Date(ms).setHours(0, 0, 0, 0);

/** Each day's matches, newest first. */
export function byDay(list: ValorantStat[]) {
  const days = new Map<number, ValorantStat[]>();
  for (const s of list) days.set(midnight(s.startedMs), [...(days.get(midnight(s.startedMs)) ?? []), s]);
  return [...days].sort((a, b) => b[0] - a[0]);
}

/** The last `most` days up to the last one played, oldest first, the days off too. */
export function lastDays(list: ValorantStat[], most = 21) {
  const days = byDay(list);
  if (!days.length) return [];
  const played = new Map(days);
  const out = [];
  for (let d = new Date(days[0][0]); out.length < most && +d >= days[days.length - 1][0]; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() - 1))
    out.unshift({ day: +d, ...totals(played.get(+d) ?? []) });
  return out;
}

const SLACK = 90_000;

/** Each match's clips, by match id: a clip goes to the match it overlaps most (as streamers.rs does). */
export function clipsByMatch(list: ValorantStat[], clips: ClipFile[]) {
  const out: Record<string, ClipFile[]> = {};
  for (const c of clips) {
    const [a, b] = clipSpan(c);
    let top = 0;
    let id = "";
    for (const s of list) {
      const over = Math.min(b, s.endedMs + SLACK) - Math.max(a, s.startedMs - SLACK);
      if (over > top) [top, id] = [over, s.id];
    }
    if (id) (out[id] ??= []).push(c);
  }
  return out;
}
