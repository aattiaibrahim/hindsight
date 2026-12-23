// Cleanup's Overlapping clips: which of the found pairs are shown, and what can be done.
import type { ClipFile, DupeSet } from "./api";

export type OverlapPair = {
  id: string;
  /** The one that starts first */
  first: ClipFile;
  second: ClipFile;
  /** Seconds into the first that the second starts */
  lead: number;
  lens: [number, number];
  joins: boolean;
  /** The one that's wholly inside the other (nothing is lost without it) */
  inside: ClipFile | null;
  /** Seconds that are in both */
  shared: number;
};

/** Pairs still in the library, without the ones you kept (`together`) or whose longer clip
 *  Cleanup offers to remove for its trim (`originals`): then both could go. */
export function overlapPairs(sets: DupeSet[], clips: ClipFile[], together: (paths: string[]) => boolean, originals: string[]): OverlapPair[] {
  const byPath = new Map(clips.map((c) => [c.path, c]));
  const leaving = new Set(originals);
  return sets.flatMap((s) => {
    const [first, second] = s.paths.map((p) => byPath.get(p));
    if (s.kind !== "overlap" || !s.overlap || !first || !second || together(s.paths) || s.paths.some((p) => leaving.has(p))) return [];
    const { lead, lens, joins } = s.overlap;
    const inside = lead < 1 && lens[0] <= lens[1] ? first : lead + lens[1] <= lens[0] + 1 ? second : null;
    return [{ id: s.paths.join("\n"), first, second, lead, lens, joins, inside, shared: Math.min(lens[0] - lead, lens[1]) }];
  });
}
