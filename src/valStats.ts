import type { ClipFile, MatchStat } from "./api";
import { clipSpan } from "./clipTime.ts";

/** How a match went. "": not known. */
export const result = (s: MatchStat) =>
  s.unfinished ? "Unfinished" : s.won == null || s.lost == null ? "" : s.won > s.lost ? "Won" : s.won < s.lost ? "Lost" : "Draw";

const avg = (l: number[]) => (l.length ? Math.round(l.reduce((n, x) => n + x, 0) / l.length) : null);

/** Totals for some matches. A draw counts in everything but the win rate. */
export function totals(list: MatchStat[]) {
  const sum = (f: (s: MatchStat) => number) => list.reduce((n, s) => n + f(s), 0);
  const won = list.filter((s) => result(s) === "Won").length;
  const lost = list.filter((s) => result(s) === "Lost").length;
  const places = list.flatMap((s) => s.place ?? []);
  const [k, d, a] = [0, 1, 2].map((i) => sum((s) => s.kda[i] ?? 0));
  return {
    games: list.length,
    won,
    lost,
    win: won + lost ? Math.round((100 * won) / (won + lost)) : null,
    kd: (k / Math.max(1, d)).toFixed(2),
    kda: ((k + a) / Math.max(1, d)).toFixed(2),
    hs: avg(list.flatMap((s) => s.hs ?? [])),
    cs: avg(list.flatMap((s) => s.cs ?? [])),
    place: places.length ? (places.reduce((n, p) => n + p, 0) / places.length).toFixed(1) : null,
    firsts: places.filter((p) => p === 1).length,
    acs: Math.round(sum((s) => s.score ?? 0) / Math.max(1, sum((s) => (s.won ?? 0) + (s.lost ?? 0)))),
  };
}

/** Your best agents or maps by win rate (or the most played), without those you've hardly played. */
export function best(list: MatchStat[], of: "agent" | "map", by: "win" | "games" = "win") {
  const groups = new Map<string, MatchStat[]>();
  for (const s of list) for (const name of of === "map" ? [s.map] : (s.agents ?? [s.agent])) groups.set(name, [...(groups.get(name) ?? []), s]);
  const enough = Math.max(1, Math.round(list.length / 20));
  return [...groups]
    .filter(([name, l]) => name && l.length >= enough)
    .map(([name, l]) => ({ name, ...totals(l) }))
    .sort((a, b) => (by === "win" ? (b.win ?? 0) - (a.win ?? 0) : 0) || b.games - a.games)
    .slice(0, 5);
}

const midnight = (ms: number) => new Date(ms).setHours(0, 0, 0, 0);

/** Each day's matches, newest first. */
export function byDay(list: MatchStat[]) {
  const days = new Map<number, MatchStat[]>();
  for (const s of list) days.set(midnight(s.startedMs), [...(days.get(midnight(s.startedMs)) ?? []), s]);
  return [...days].sort((a, b) => b[0] - a[0]);
}

/** The last `most` days up to the last one played, oldest first, the days off too. */
export function lastDays(list: MatchStat[], most = 21) {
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
export function clipsByMatch(list: MatchStat[], clips: ClipFile[]) {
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
