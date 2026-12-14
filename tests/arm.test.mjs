import assert from "node:assert/strict";
import test from "node:test";
import { Arm, armLayout } from "../src/arm.ts";

// About how wide each button is with its name (11.5 or 12 px text, an icon and padding).
const CHARS = { full: { explorer: 16, share: 5, spoiler: 13, tags: 4, keep: 10, delete: 9 }, short: { explorer: 8, share: 5, spoiler: 7, tags: 4, keep: 10, delete: 9 } };
const boxOf = (l, k, i) => {
  const s = l.spots[i];
  const bw = l.names === "none" ? l.size : CHARS[l.names][k] * 6.1 + 38;
  const x = s.side < 0 ? s.x - bw : s.side > 0 ? s.x : s.x - bw / 2;
  return { k, x, y: s.y - l.size / 2, r: x + bw, b: s.y + l.size / 2 };
};
const lists = [
  ["explorer", "share", "spoiler", "tags", "delete"],
  ["explorer", "share", "spoiler", "tags", "keep", "delete"],
  ["explorer", "share", "spoiler", "tags"],
];

test("the arm's buttons stay on the picture, off each other and off the ring, at every clip size", () => {
  for (const keys of lists)
    for (let w = 160; w <= 900; w += 5) {
      const h = (w * 9) / 16;
      const l = armLayout(w, h, keys);
      const boxes = keys.map((k, i) => boxOf(l, k, i));
      for (const a of boxes) {
        assert.ok(a.x >= 0 && a.y >= 0 && a.r <= w && a.b <= h, `${a.k} leaves a ${w} wide card`);
        const dx = Math.max(a.x - l.cx, 0, l.cx - a.r);
        const dy = Math.max(a.y - l.cy, 0, l.cy - a.b);
        assert.ok(Math.hypot(dx, dy) > l.ring * 0.94, `${a.k} is on the ring of a ${w} wide card`);
        for (const b of boxes) if (a !== b) assert.ok(a.r <= b.x || b.r <= a.x || a.b <= b.y || b.b <= a.y, `${a.k} is on ${b.k} (${w} wide)`);
      }
    }
});

test("the arm gets where it's going and stays in one piece", () => {
  const arm = new Arm(-18, 260, 1);
  for (let i = 0; i < 600; i++) arm.step(215, 110, 0.7, i / 120, true);
  assert.ok(Math.hypot(arm.x - 215, arm.y - 110) < 1);
  assert.ok(Math.abs(arm.angle - 0.7) < 0.02);
  for (let i = 0; i < 2000; i++) arm.step(i % 2 ? -900 : 900, 110, i, i / 120, false);
  assert.ok(Number.isFinite(arm.x) && Number.isFinite(arm.angle));
});
