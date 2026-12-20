import { useEffect, useRef, useState } from "react";

/**
 * A percentage that counts up one at a time instead of jumping (ffmpeg and uploads
 * report in uneven steps: 12% -> 19% -> 31%). It never runs ahead of the real value:
 * it catches up quickly after a big step (about 0.4 s, at most one number a frame) and
 * gently after a small one. A new job that starts lower, or the first value seen,
 * shows straight away. null in, null out.
 */
export function useSmoothPct(target: number | null | undefined): number | null {
  const want = target == null || !Number.isFinite(target) ? null : Math.max(0, Math.min(100, Math.floor(target)));
  const [shown, setShown] = useState<number | null>(want);
  const now = useRef(shown);
  now.current = shown;
  useEffect(() => {
    const cur = now.current;
    if (want == null || cur == null || want <= cur) {
      if (want !== cur) setShown(want);
      return;
    }
    // A timer, not animation frames: it keeps counting while the window is in the
    // background (where frames stop).
    let timer = 0;
    let v = cur;
    // Time per number: 400 ms spread over the gap, between about a frame and 60 ms.
    const wait = () => Math.max(16, Math.min(60, 400 / (want - v)));
    const tick = () => {
      v += 1;
      setShown(v);
      if (v < want) timer = window.setTimeout(tick, wait());
    };
    timer = window.setTimeout(tick, wait());
    return () => window.clearTimeout(timer);
  }, [want]);
  // Never show more than the real value, even for the frame before the effect runs.
  return shown == null || want == null ? want : Math.min(shown, want);
}

/**
 * A trim's percentage, moving all the time instead of jump-and-wait. ffmpeg reports
 * every half second or more in uneven steps; this learns how fast the save is going
 * and keeps counting at that speed in between, at most 4 ahead of the last report
 * (slowing as it gets there) and never past 99 until the save is done. A gap after
 * a big step closes in about 0.7 s. null in, null out; a lower value starts over.
 * From 90 (ffmpeg is done: the file is being checked and put in place, which reports
 * nothing) it keeps going towards 99, quickly at first and then slower and slower.
 */
/** edit-progress at this or above: ffmpeg is done (lib.rs progress_to). */
const FINISHING = 90;

/** minSecs: a save never looks quicker than this (a fast one still slides across instead of
 * blinking to 100). fine: return the exact value, for a fill that slides instead of stepping. */
export function useFlowPct(target: number | null | undefined, { minSecs = 0, fine = false } = {}): number | null {
  const want = target == null || !Number.isFinite(target) ? null : Math.max(0, Math.min(100, target));
  const [shown, setShown] = useState<number | null>(want);
  const s = useRef({ shown: want ?? 0, real: want ?? 0, rate: 0, at: 0, start: performance.now(), timer: 0 });
  useEffect(() => {
    const st = s.current;
    window.clearTimeout(st.timer);
    if (want == null) {
      st.rate = 0;
      setShown(null);
      return;
    }
    const now = performance.now();
    if (want < st.real || shown == null) {
      // A new save: its first report counts up from 0 rather than jumping there. (Far
      // along already: a save you came back to, which carries on from where it is.)
      const from = want < 25 ? 0 : want;
      Object.assign(st, { shown: from, real: want, rate: 0, at: now, start: now });
      setShown(Math.floor(from));
    } else if (want > st.real) {
      const r = (want - st.real) / Math.max(0.05, (now - st.at) / 1000);
      st.rate = st.rate ? st.rate * 0.6 + r * 0.4 : r;
      st.real = want;
      st.at = now;
    }
    // A timer, not animation frames: it keeps counting with the window in the background.
    let last = now;
    const tick = () => {
      const t = performance.now();
      const dt = Math.min(0.1, (t - last) / 1000);
      last = t;
      const finishing = st.real >= FINISHING && st.real < 100;
      const byTime = minSecs ? (100 * (t - st.start)) / 1000 / minSecs : 100;
      const cap = Math.min(byTime, st.real >= 100 ? 100 : finishing ? 99.9 : Math.min(99, st.real + (minSecs ? 12 : 4)));
      const gap = st.real - st.shown;
      let speed = Math.max(st.rate * 0.9, gap > 0 ? gap / 0.7 : 0);
      if (st.shown > st.real) speed *= Math.exp(-(st.shown - st.real) * 0.9);
      // Putting the file in place (seconds on a NAS): 90 -> 95 in about 3 s, 98 by 7 s,
      // 99 by 10 s, so it's still visibly moving for a slow swap.
      if (finishing && st.shown >= st.real) speed = (99.9 - st.shown) / 4;
      // Nothing reported yet (on a NAS the clip is read for a second or two first):
      // creep towards the cap so it's visibly under way.
      if (st.real === 0) speed = (cap - st.shown) / 1.2;
      // Done: the rest of the way in a moment.
      if (st.real >= 100) speed = Math.max(speed, 40, (100 - st.shown) / 0.5);
      // With minSecs, never rush: a quick save slides across instead of leaping to 100.
      if (minSecs) speed = Math.min(speed, 130 / minSecs);
      st.shown = Math.min(cap, st.shown + speed * dt);
      const v = Math.min(st.real >= 100 ? 100 : 99, st.shown);
      setShown(fine ? v : Math.floor(v));
      // Held back only by minSecs: keep ticking, the time line moves on.
      if ((st.shown < cap - 0.01 && speed > 0.02) || (cap === byTime && st.shown < 99.99)) st.timer = window.setTimeout(tick, 33);
    };
    st.timer = window.setTimeout(tick, 33);
    return () => window.clearTimeout(st.timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [want]);
  return want == null ? null : shown;
}

/** The same, as an element: for lists, where a hook per item can't be called. */
export function SmoothPct({ value }: { value: number }) {
  return <>{useSmoothPct(value)}</>;
}
