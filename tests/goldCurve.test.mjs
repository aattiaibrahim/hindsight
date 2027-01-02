import test from "node:test";
import assert from "node:assert/strict";
import { goldCurve } from "../src/goldCurve.ts";

test("the gold line passes every point and never goes past them", () => {
  const points = [[-50, 250], [-20, 1020], [10, 1020], [45, -400], [70, -390], [100, 900]];
  const c = goldCurve(points);
  for (const [t, g] of points) assert.ok(Math.abs(c.at(t) - g) < 1e-9);
  for (let i = 1; i < points.length; i++) {
    const [[a, x], [b, y]] = [points[i - 1], points[i]];
    for (let s = 0; s <= 1; s += 0.05) {
      const g = c.at(a + (b - a) * s);
      assert.ok(g >= Math.min(x, y) - 1e-6 && g <= Math.max(x, y) + 1e-6, `${g} between ${x} and ${y}`);
    }
  }
  assert.deepEqual([c.at(-999), c.at(999)], [250, 900]);
  const d = c.path((t) => t, (g) => g);
  assert.ok(d.startsWith("M-50.0,250.0C") && d.endsWith(" 100.0,900.0") && !d.includes("NaN"));
  assert.ok(!goldCurve([[0, 1], [0, 2]]).path((t) => t, (g) => g).includes("NaN"), "two points at once");
});
