import type { ClipFile } from "./api";

/** A name has whole seconds only, and a save goes on 0.37 s after the hotkey: on average, a clip
 *  ends this long after the second in its name. */
const LATE = 870;

/** About when a clip ended (ms). Its file is only finished a few seconds after the hotkey
 *  (more for a long clip), but Hindsight's own names say the second itself. Any other name,
 *  or one that doesn't fit the file's date (a copy, a renamed clip): the file's date. */
export function savedAt(c: Pick<ClipFile, "name" | "modified">): number {
  const m = /(\d{1,2})-(\d{1,2})-(\d{4}) (\d{1,2})-(\d{2})-(\d{2}) (AM|PM)/.exec(c.name);
  if (!m) return c.modified;
  const [mo, d, y, h, mi, s] = m.slice(1, 7).map(Number);
  const at = new Date(y, mo - 1, d, (h % 12) + (m[7] === "PM" ? 12 : 0), mi, s).getTime();
  const late = c.modified - at;
  return late >= 0 && late < 30_000 ? at + LATE : c.modified;
}

/** A clip's time on the wall clock. `ended`: exactly when it ended, if known. Without its length, the
 *  replay buffer's longest (2 minutes) is near enough to find its match. */
export const clipSpan = (c: Pick<ClipFile, "name" | "modified">, duration?: number, ended?: number | null): [number, number] => {
  const end = ended ?? savedAt(c);
  return [end - Math.round((duration && duration > 0 ? duration : 120) * 1000), end];
};
