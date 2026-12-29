// Combining clips: which clip each one carries on from, and the order they go in.
import type { ClipFile } from "./api";

const fileOf = (path: string) => (path.split(/[\\/]/).pop() ?? path).toLowerCase();

/** Clip path → the clip in the library it continues (no_repeat.rs's notes, by file name), in the same game's folder. */
export function follows(clips: ClipFile[], continues: Record<string, string>): Map<string, ClipFile> {
  const out = new Map<string, ClipFile>();
  if (!Object.keys(continues).length) return out;
  const key = (folder: string, file: string) => `${folder.toLowerCase()}|${file.toLowerCase()}`;
  const byFile = new Map(clips.map((c) => [key(c.folder, fileOf(c.path)), c]));
  for (const c of clips) {
    const prev = continues[fileOf(c.path)];
    const from = prev && byFile.get(key(c.folder, prev));
    if (from && from !== c) out.set(c.path, from);
  }
  return out;
}

export const oldestFirst = (clips: ClipFile[]) => [...clips].sort((a, b) => a.modified - b.modified);

/** The list with the item at `from` moved to `to`. */
export function movedTo<T>(list: T[], from: number, to: number): T[] {
  const next = [...list];
  next.splice(Math.max(0, Math.min(to, list.length - 1)), 0, ...next.splice(from, 1));
  return next;
}

/** Where a clip being dragged goes with the pointer at `x`: past a neighbour once it's over that one's middle. */
export function dropAt(boxes: { left: number; width: number }[], at: number, x: number): number {
  const mid = (i: number) => boxes[i].left + boxes[i].width / 2;
  let to = at;
  while (to > 0 && x < mid(to - 1)) to--;
  if (to === at) while (to < boxes.length - 1 && x > mid(to + 1)) to++;
  return to;
}
