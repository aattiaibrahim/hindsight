/**
 * To trim: which clips are whole saves, not cut down yet.
 *
 * Buffer saves from one app all come out the same length (another app's 90-second buffer
 * gave 85.0–85.4 s, twenty times over), while trims are scattered. So a length that many
 * of an app's untouched clips share, to within 0.6 s, is its save length.
 */

/** Usual replay buffer lengths, in seconds. */
const BUFFER_LENGTHS = [60, 120, 180, 300, 600, 1200];
/** Named like something already cut (another app's "Edits 2025-…", "YT Edit", a Premiere "Sequence 01"). */
const EDIT_NAME = /^(edits?|yt edit|sequence)\b|clipchamp|\(converted\)/i;
/** Hindsight's recordings ("Valorant Recording 2026-…"), any length. Not another app's
 *  "Screen Recording 2025-…" clips: those are judged by their length like any other. */
const RECORDING = /(^|\s)(?<!screen\s)Recording(\s|$)/i;
const SPREAD = 0.6;
/** From this long, four clips sharing a length are enough to tell. */
const LONG = 45;
const AT_LEAST = 4;
/** Shorter ones may share a length by habit (30-second cuts): they must be many, and a
 *  good part of what that app made. */
const SHORTEST = 10;
const SHORT_AT_LEAST = 10;
const SHORT_SHARE = 0.25;

export type TrimClip = { path: string; name: string; seconds: number; source?: string; external?: boolean };

const fileOf = (path: string) => path.split(/[\\/]/).pop()!.toLowerCase();

/** Within a few seconds of a buffer length (a 3-minute buffer's saves come out at 176-179 s). */
const near = (seconds: number, lengths: number[]) => lengths.some((l) => seconds >= l - 6 && seconds <= l + 2);

/** Which app made it, as far as its file shows: its type and how the date in its name is written. */
function madeBy(c: TrimClip) {
  const date = c.name.match(/\d+[-_.]\d+[-_.]\d+([ _T-]+\d+[-_.]\d+([-_.]\d+)?)?( ?[AP]M)?/i)?.[0] ?? "";
  const shape = date.replace(/\d+/g, (d) => (d.length === 4 ? "Y" : "#"));
  return `${c.source ?? ""}|${fileOf(c.path).split(".").pop()}|${shape}`;
}

/** The clips of one app that share its save length. */
function shared(clips: TrimClip[]): string[] {
  const c = clips.filter((x) => x.seconds >= SHORTEST).sort((a, b) => a.seconds - b.seconds);
  const out: string[] = [];
  for (let i = 0; i < c.length; ) {
    let j = i;
    while (j + 1 < c.length && c[j + 1].seconds - c[i].seconds <= SPREAD) j++;
    const n = j - i + 1;
    if (c[i].seconds >= LONG ? n >= AT_LEAST : n >= SHORT_AT_LEAST && n >= c.length * SHORT_SHARE) out.push(...c.slice(i, j + 1).map((x) => x.path));
    i = j + 1;
  }
  return out;
}

/**
 * The whole saves among `clips` (pass only ones not known to be edited or kept whole).
 * `saves`: file names, lower case, Hindsight noted as it saved them. `buffer`: its buffer
 * length now, which says nothing about other apps' clips.
 */
export function wholeSaves(clips: TrimClip[], saves: Set<string>, buffer?: number): Set<string> {
  const out = new Set<string>();
  const apps = new Map<string, TrimClip[]>();
  for (const c of clips) {
    if (saves.has(fileOf(c.path)) || RECORDING.test(c.name)) {
      out.add(c.path);
      continue;
    }
    if (EDIT_NAME.test(c.name)) continue;
    const own = !c.external && /\.mkv$/i.test(c.path);
    // Length not known yet: counts as untrimmed until it is.
    if (c.seconds <= 0 || near(c.seconds, own && buffer ? [...BUFFER_LENGTHS, buffer] : BUFFER_LENGTHS)) out.add(c.path);
    // Those too: they're part of what the app made.
    const app = madeBy(c);
    (apps.get(app) ?? apps.set(app, []).get(app)!).push(c);
  }
  for (const list of apps.values()) for (const p of shared(list)) out.add(p);
  return out;
}
