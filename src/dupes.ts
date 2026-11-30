// The duplicate search's last result, shared by the Cleanup page and the sidebar's
// Cleanup number. One search at a time: asking while one runs waits for it.
import { useEffect, useState } from "react";
import { api, ClipFile, DupeSet } from "./api";

/** What the result depends on: the clips and their sizes. */
export const dupeKey = (clips: ClipFile[]) => clips.map((c) => `${c.path}|${c.size}`).join("\n");

let last: { key: string; sets: DupeSet[] } | null = null;
let running: { key: string; p: Promise<DupeSet[]> } | null = null;
const subs = new Set<() => void>();

export const lastDupes = () => last;

/** The duplicates for these clips: the last result if they haven't changed (unless
 *  `again`), else a new search. Rejects with "game" while a game is running. */
export function lookForDupes(key: string, again = false): Promise<DupeSet[]> {
  if (!again && last?.key === key) return Promise.resolve(last.sets);
  if (running) {
    if (running.key === key) return running.p;
    return running.p.catch(() => {}).then(() => lookForDupes(key, again));
  }
  const p: Promise<DupeSet[]> = api
    .findDuplicates()
    .then((sets) => {
      last = { key, sets };
      subs.forEach((f) => f());
      return sets;
    })
    .finally(() => {
      if (running?.p === p) running = null;
    });
  running = { key, p };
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

/** Sets with at least two of their copies still in the library. */
export function liveSets(sets: DupeSet[], clips: ClipFile[]) {
  const have = new Set(clips.map((c) => c.path));
  return sets.filter((s) => s.paths.filter((p) => have.has(p)).length > 1);
}
