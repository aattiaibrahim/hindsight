/** Which clips can be a frozen clip and its match's replay (ReplayFix.tsx, replay_fix.rs). */
type Clip = { path: string; folder: string; modified: number };

const file = (path: string) => path.split("\\").pop() ?? path;
const stem = (path: string) => file(path).replace(/\.[^.]+$/, "").toLowerCase();
const DAY = 86_400_000;

/** Made into a clip with a picture already. */
export const isFixed = (path: string, clips: { path: string }[]) => clips.some((c) => stem(c.path).startsWith(`${stem(path)} (fixed)`));

/** The recordings that may be the replay of `path`'s match: newer clips of the same game, newest first. */
export function replaysFor<T extends Clip>(path: string, clips: T[], frozen: string[]): T[] {
  const own = clips.find((c) => c.path === path);
  if (!own) return [];
  return clips
    .filter((c) => c.path !== path && c.folder === own.folder && c.modified > own.modified && !frozen.includes(file(c.path)) && !stem(c.path).includes("(fixed)"))
    .sort((a, b) => b.modified - a.modified)
    .slice(0, 6);
}

/** The frozen clips a new recording may be the replay of: the same game's, from the last two weeks. */
export function frozenFor<T extends Clip>(replay: string, clips: T[], frozen: string[], now = Date.now()): T[] {
  const folder = replay.split("\\").slice(-2)[0].toLowerCase();
  if (frozen.includes(file(replay))) return [];
  return clips
    .filter((c) => c.path !== replay && c.folder.toLowerCase() === folder && frozen.includes(file(c.path)) && now - c.modified < 14 * DAY && !isFixed(c.path, clips))
    .sort((a, b) => b.modified - a.modified);
}
