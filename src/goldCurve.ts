/** A smooth line through every point, never past them: between two it only rises or only falls,
 *  so it can't show a lead nobody had (a monotone cubic). */
export function goldCurve(points: [number, number][]) {
  const n = points.length;
  const step = points.slice(1).map(([t, g], i) => (g - points[i][1]) / Math.max(t - points[i][0], 0.001));
  const slope = points.map((_, i) => {
    const [a, b] = [step[i - 1] ?? step[i], step[i] ?? step[i - 1]];
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
  });
  return {
    /** The lead at `t`; before the first point or after the last, theirs. */
    at(t: number): number {
      if (t <= points[0][0]) return points[0][1];
      if (t >= points[n - 1][0]) return points[n - 1][1];
      const i = points.findIndex(([p]) => p > t) - 1;
      const [[t0, a], [t1, b]] = [points[i], points[i + 1]];
      const [h, s] = [t1 - t0, (t - t0) / (t1 - t0)];
      return (1 + 2 * s) * (1 - s) ** 2 * a + s * (1 - s) ** 2 * h * slope[i] + s * s * (3 - 2 * s) * b + s * s * (s - 1) * h * slope[i + 1];
    },
    /** As an SVG path, each point placed by `x` and `y` (both straight scales). */
    path(x: (t: number) => number, y: (g: number) => number): string {
      const p = (t: number, g: number) => `${x(t).toFixed(1)},${y(g).toFixed(1)}`;
      return points.slice(1).reduce((d, [t, g], i) => {
        const [t0, g0] = points[i];
        const h = (t - t0) / 3;
        return `${d}C${p(t0 + h, g0 + slope[i] * h)} ${p(t - h, g - slope[i + 1] * h)} ${p(t, g)}`;
      }, `M${p(...points[0])}`);
    },
  };
}
