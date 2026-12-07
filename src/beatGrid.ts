/** Montage's cuts on the beat: the song's beat grid on the montage's timeline, and
 *  fitting the clips to it. Pure, so it's tested on its own (tests/beatGrid.test.mjs). */

/** A song's steady beat, as Hindsight finds it (src-tauri/src/tempo.rs). */
export type Tempo = { bpm: number; first: number; barBeat: number; confidence: number };

/** Below this the song has no beat steady enough to cut to. Game sound and noise
 *  score about 1.6 to 2.8, so a wrong "steady" costs little: the cuts just land on
 *  an even grid. A song with drums scores well above. */
export const STEADY = 1.5;

export const steady = (t: Tempo | null | undefined): t is Tempo =>
  !!t && Number.isFinite(t.bpm) && t.bpm >= 30 && t.bpm <= 300 && Number.isFinite(t.first) && t.first >= 0 && t.confidence >= STEADY;

/** A beat on the montage's timeline. `bar`: it starts a bar of four. */
export type Mark = { at: number; bar: boolean };

/** The song's beats on the montage's timeline, from 0 to `length`. The song starts
 *  `offset` seconds in and loops (as the preview and export do). */
export function timelineBeats(t: Tempo, duration: number, offset: number, length: number): Mark[] {
  if (!Number.isFinite(duration) || duration <= 0 || !Number.isFinite(length) || length <= 0 || !Number.isFinite(offset)) return [];
  const beat = 60 / t.bpm;
  const out: Mark[] = [];
  for (let cycle = 0; cycle * duration - offset <= length; cycle++) {
    for (let k = 0; ; k++) {
      const song = t.first + k * beat;
      if (song >= duration) break;
      const at = song + cycle * duration - offset;
      if (at < -1e-9) continue;
      if (at > length + 1e-9) break;
      out.push({ at: Math.max(0, at), bar: (((k - t.barBeat) % 4) + 4) % 4 === 0 });
    }
    if (out.length > 20000) break;
  }
  return out;
}

/** Is `at` on one of the beats (within `tol` seconds)? */
export function onBeat(at: number, marks: Mark[], tol = 0.04): boolean {
  let lo = 0;
  let hi = marks.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const d = marks[mid].at - at;
    if (Math.abs(d) <= tol) return true;
    if (d < 0) lo = mid + 1;
    else hi = mid - 1;
  }
  return false;
}

/** The nearest beat to `at` within `tol`, or null. */
export function nearestBeat(at: number, marks: Mark[], tol: number): number | null {
  let best: number | null = null;
  for (const m of marks) {
    const d = Math.abs(m.at - at);
    if (d <= tol && (best === null || d < Math.abs(best - at))) best = m.at;
    if (m.at > at + tol) break;
  }
  return best;
}

/** Where to start the song for "At the loudest part": the bar where it gets loudest
 *  (the biggest rise into a loud stretch), so the montage opens on the drop.
 *  `levels` every `step` s, 0-255 (Hindsight's waveform). 0 if there's no clear one. */
export function loudestStart(levels: number[], step: number, duration: number, t: Tempo | null): number {
  if (!Number.isFinite(step) || step <= 0 || !Number.isFinite(duration) || duration < 20 || levels.length < 20) return 0;
  const per = Math.max(1, Math.round(1 / step));
  const secs: number[] = [];
  for (let i = 0; i < levels.length; i += per) {
    const part = levels.slice(i, i + per);
    secs.push(part.reduce((a, b) => a + b, 0) / part.length);
  }
  const win = 8;
  const mean = (a: number, b: number) => {
    const part = secs.slice(Math.max(0, a), Math.min(secs.length, b));
    return part.length ? part.reduce((x, y) => x + y, 0) / part.length : 0;
  };
  const loud = [...secs].sort((a, b) => a - b)[Math.floor(secs.length * 0.7)] ?? 0;
  let best = -1;
  let bestRise = 0;
  // Leave room after it: not in the last 15 s.
  for (let s = win; s < secs.length - Math.max(win, 15); s++) {
    const after = mean(s, s + win);
    if (after < loud) continue;
    const rise = after - mean(s - win, s);
    if (rise > bestRise) {
      bestRise = rise;
      best = s;
    }
  }
  if (best < 0 || bestRise < 8) return 0;
  // On the bar line nearest to it.
  if (steady(t)) {
    const bars = timelineBeats(t, duration, 0, duration).filter((m) => m.bar);
    let at = bars[0]?.at ?? 0;
    for (const b of bars) if (Math.abs(b.at - best) < Math.abs(at - best)) at = b.at;
    return Math.min(Math.max(0, at), duration - 0.001);
  }
  return Math.min(best, duration - 0.001);
}

/** `source`: which clip it's from. Two pieces of one clip never overlap once fitted. */
export type FitPiece = { start: number; end: number; length: number; at?: number; source?: string };
export type Fitted = { start: number; end: number; cutOnBeat: boolean; peakOnBeat: boolean };

/** Fit the clips to the beat: each one ends on a bar line (or every `barsPerCut`
 *  bars), so every cut lands on the beat, and where it can its big moment (`at`, in
 *  the clip) lands on a beat too. A clip only gets longer from its own footage, and
 *  its big moment stays in. A clip too short for even one bar is left as it is.
 *  `marks`: the beats on the timeline, long enough for the fitted montage. */
export function fitToBeats(pieces: FitPiece[], marks: Mark[], barsPerCut: 1 | 2): Fitted[] {
  const bars = marks.filter((m) => m.bar).map((m) => m.at);
  // Every other bar for the slower pace, counted from the first.
  const cuts = barsPerCut === 2 ? bars.filter((_, i) => i % 2 === 0) : bars;
  const beats = marks.map((m) => m.at);
  let cursor = 0;
  // Where each cut was before: aiming for it keeps the montage about as long as it was
  // (rounding each clip to the nearest bar on its own would add up).
  let was_at = 0;
  // Each fitted piece's footage, so a later piece of the same clip starts after it.
  const done: { source: string; from: number; end: number }[] = [];
  return pieces.map((p) => {
    const f = fit(p);
    if (p.source !== undefined) done.push({ source: p.source, from: p.start, end: f.end });
    return f;
  });
  function fit(p: FitPiece): Fitted {
    const was = { start: p.start, end: p.end, cutOnBeat: false, peakOnBeat: false };
    // Not before the end of an earlier piece of this clip (one that came before it in the clip).
    const floor = done.reduce((m, d) => (d.source === p.source && d.from <= p.start ? Math.max(m, d.end) : m), 0);
    if (![p.start, p.end, p.length].every(Number.isFinite) || p.end <= p.start || p.length <= 0) {
      cursor += Math.max(0, p.end - p.start);
      was_at += Math.max(0, p.end - p.start);
      return was;
    }
    was_at += p.end - p.start;
    const want = was_at;
    // Where this clip could end: a cut point at least a second on, within its footage.
    // Halfway between two: the later one (more of the clip).
    let c: number | null = null;
    for (const x of cuts) {
      const n = x - cursor;
      if (n < 1 - 1e-9 || n > p.length - floor + 1e-9) continue;
      if (c === null || Math.abs(x - want) <= Math.abs(c - want) + 1e-9) c = x;
    }
    if (c === null) {
      cursor += p.end - p.start;
      return was;
    }
    const n = Math.min(c - cursor, p.length);
    const peak = Math.min(p.length, Math.max(0, p.at ?? (p.start + p.end) / 2));
    const margin = Math.min(0.3, n / 4);
    // Starts that keep the big moment in, within the footage.
    let lo = Math.max(floor, peak + margin - n);
    let hi = Math.min(p.length - n, peak - margin);
    if (lo > hi) lo = hi = Math.min(Math.max(floor, p.start), p.length - n);
    // As before: the big moment the same share of the way in.
    const share = (peak - p.start) / (p.end - p.start);
    const s0 = Math.min(hi, Math.max(lo, peak - share * n));
    // The big moment on a beat: it plays at cursor + (peak - start).
    let s = s0;
    let peakOnBeat = false;
    for (const b of beats) {
      if (b < cursor || b > cursor + n) continue;
      const cand = cursor + peak - b;
      if (cand < lo - 1e-9 || cand > hi + 1e-9) continue;
      if (!peakOnBeat || Math.abs(cand - s0) < Math.abs(s - s0)) {
        s = cand;
        peakOnBeat = true;
      }
    }
    s = Math.min(Math.max(floor, s), p.length - n);
    const end = Math.min(p.length, s + n);
    cursor += end - s;
    return { start: s, end, cutOnBeat: true, peakOnBeat };
  }
}

/** Snap a trim so the cut after this clip lands on the nearest beat (within `tol` s).
 *  `cursor`: where the clip starts on the timeline. Returns the new start and end. */
export function snapTrim(cursor: number, start: number, end: number, length: number, edge: "start" | "end", marks: Mark[], tol: number): [number, number] {
  const cut = cursor + end - start;
  const b = nearestBeat(cut, marks, tol);
  if (b === null) return [start, end];
  const d = b - cut;
  if (edge === "end") {
    const e = end + d;
    return e >= start + 0.5 && e <= length ? [start, e] : [start, end];
  }
  const s = start - d;
  return s >= 0 && s <= end - 0.5 ? [s, end] : [start, end];
}
