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

export function useFlowPct(target: number | null | undefined): number | null {
  const want = target == null || !Number.isFinite(target) ? null : Math.max(0, Math.min(100, target));
  const [shown, setShown] = useState<number | null>(want);
  const s = useRef({ shown: want ?? 0, real: want ?? 0, rate: 0, at: 0, timer: 0 });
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
      Object.assign(st, { shown: from, real: want, rate: 0, at: now });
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
      const cap = st.real >= 100 ? 100 : finishing ? 99.9 : Math.min(99, st.real + 4);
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
      if (st.real >= 100) speed = Math.max(speed, 40);
      st.shown = Math.min(cap, st.shown + speed * dt);
      setShown(Math.min(st.real >= 100 ? 100 : 99, Math.floor(st.shown)));
      if (st.shown < cap - 0.01 && speed > 0.02) st.timer = window.setTimeout(tick, 33);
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

/**
 * The save button's fill: one smooth glide instead of a count. A spring follows a
 * target, so its speed never jumps: an eased curve gets it moving before ffmpeg's first
 * report, then it stays a little ahead of the real value (never past 95 until done),
 * and once done it settles at 100. A timer, not animation frames, so it keeps going
 * with the window in the background. null in, null out; it starts over at 0 per save.
 */
export function useGlidePct(target: number | null | undefined): number | null {
  const want = target == null || !Number.isFinite(target) ? null : Math.max(0, Math.min(100, target));
  const real = useRef(want);
  real.current = want;
  const [shown, setShown] = useState<number | null>(null);
  const running = want != null;
  useEffect(() => {
    if (!running) {
      setShown(null);
      return;
    }
    const start = performance.now();
    let last = start, x = 0, v = 0, timer = 0;
    const tick = () => {
      const now = performance.now();
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      const r = real.current ?? 100;
      const done = r >= 100;
      const early = 60 * (1 - Math.pow(1 - Math.min(1, (now - start) / 1800), 3));
      const goal = done ? 100 : Math.min(95, Math.max(early, r + 8));
      // Critically damped: no overshoot; quicker to settle once the save is done.
      const k = done ? 45 : 20;
      v += (k * (goal - x) - 2 * Math.sqrt(k) * v) * dt;
      x += v * dt;
      if (done && x > 99.5) return setShown(100);
      setShown(Math.max(0, Math.min(100, x)));
      timer = window.setTimeout(tick, 16);
    };
    setShown(0);
    timer = window.setTimeout(tick, 16);
    return () => window.clearTimeout(timer);
  }, [running]);
  return want == null ? null : (shown ?? 0);
}
