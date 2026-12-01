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

/** The same, as an element: for lists, where a hook per item can't be called. */
export function SmoothPct({ value }: { value: number }) {
  return <>{useSmoothPct(value)}</>;
}
