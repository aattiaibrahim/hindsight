/**
 * Whole saves from another recorder's buffer, found by their length.
 *
 * Buffer saves all come out the same length (another app's 90-second buffer gave
 * 85.0–85.4 s, twenty times over), while trims are scattered: no two land within a
 * fraction of a second of each other more than by chance. So a length that four or
 * more untouched clips share, to within 0.6 s, is a buffer length, and those clips
 * still need trimming. Only clips that aren't already known to be whole saves or
 * edits should be passed in.
 */

/** Named like something already cut (another app's "Edits 2025-…", "YT Edit", a Premiere "Sequence 01"). */
const EDIT_NAME = /^(edits?|yt edit|sequence)\b|clipchamp|\(converted\)/i;
/** Shorter than this, a matching length is as likely a habit (30-second cuts) as a buffer. */
const MIN_SECONDS = 45;
const SPREAD = 0.6;
const AT_LEAST = 4;

export function bufferClusters(clips: { path: string; name: string; seconds: number }[]): Set<string> {
  const c = clips.filter((x) => x.seconds >= MIN_SECONDS && !EDIT_NAME.test(x.name)).sort((a, b) => a.seconds - b.seconds);
  const out = new Set<string>();
  for (let i = 0; i < c.length; ) {
    let j = i;
    while (j + 1 < c.length && c[j + 1].seconds - c[i].seconds <= SPREAD) j++;
    if (j - i + 1 >= AT_LEAST) for (const x of c.slice(i, j + 1)) out.add(x.path);
    i = j + 1;
  }
  return out;
}
