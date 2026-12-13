// The duplicate search's last result, shared by the Cleanup page and the sidebar's
// Cleanup number. One search at a time: asking while one runs waits for it.
import { useEffect, useState } from "react";
import { api, ClipFile, DupeSet } from "./api";

/** What the result depends on: the clips and their sizes. */
export const dupeKey = (clips: ClipFile[]) => clips.map((c) => `${c.path}|${c.size}`).join("\n");

let last: { key: string; sets: DupeSet[] } | null = null;
let running: { key: string; full: boolean; p: Promise<DupeSet[]> } | null = null;
const subs = new Set<() => void>();

export const lastDupes = () => last;

/** The duplicates for these clips: the last result if they haven't changed (unless
 *  `again`), else a new search. `full` also reads clips whose pictures aren't known yet
 *  (slow). Rejects with "game" while a game is running. */
export function lookForDupes(key: string, again = false, full = false): Promise<DupeSet[]> {
  if (!again && last?.key === key) return Promise.resolve(last.sets);
  if (running) {
    if (running.key === key && (running.full || !full)) return running.p;
    return running.p.catch(() => {}).then(() => lookForDupes(key, again, full));
  }
  const p: Promise<DupeSet[]> = api
    .findDuplicates(full)
    .then((sets) => {
      last = { key, sets };
      subs.forEach((f) => f());
      return sets;
    })
    .finally(() => {
      if (running?.p === p) running = null;
    });
  running = { key, full, p };
  return p;
}

/** Re-renders when a new result comes in. */
export function useDupesVersion() {
  const [n, setN] = useState(0);
  useEffect(() => {
    const f = () => setN((x) => x + 1);
    subs.add(f);
    return () => {
      subs.delete(f);
    };
  }, []);
  return n;
}

/** "<game folder>\<file>", lower case: the same clip after it was freed to the NAS. */
export const clipTail = (p: string) => p.replace(/\//g, "\\").toLowerCase().split("\\").slice(-2).join("\\");

/** Tells whether you chose to keep every one of these copies ("Keep both"). A copy
 *  that turned up since isn't covered, so that set is offered again. */
export function keptTogether(dupesKept: string[][] | undefined) {
  const sets = (dupesKept ?? []).map((s) => new Set(s.map(clipTail)));
  return (paths: string[]) => {
    const tails = paths.map(clipTail);
    return sets.some((s) => tails.every((t) => s.has(t)));
  };
}

/** Sets with at least two of their copies still in the library. */
export function liveSets(sets: DupeSet[], clips: ClipFile[]) {
  const have = new Set(clips.map((c) => c.path));
  return sets.filter((s) => s.paths.filter((p) => have.has(p)).length > 1);
}
