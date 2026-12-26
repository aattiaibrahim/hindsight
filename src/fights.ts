/** Kills close together as one fight, for the timeline: at most 10 s apart, or further in a
 * long clip, so the counts above the fights never overlap. `at` is in order. */
export function fightsOf(at: number[], duration: number): number[][] {
  const near = Math.max(10, duration * 0.07);
  const out: number[][] = [];
  for (const t of at) {
    const last = out[out.length - 1];
    if (last && t - last[last.length - 1] <= near) last.push(t);
    else out.push([t]);
  }
  return out;
}
