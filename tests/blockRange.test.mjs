import assert from "node:assert/strict";
import test from "node:test";
import { blockRange, KEEP, NEAR } from "../src/blockRange.ts";

const VIEW = 840;
/** 400 days, 205 px each and 22 px apart. */
const layout = Array.from({ length: 400 }, (_, i) => ({ top: i * 227, h: 205 }));

/** Redraws until nothing changes. Each day built above the screen moves the page by `shift` px, as the browser does. */
function redraws(y, was, shift, keepBy) {
  for (let n = 0; n < 50; n++) {
    const now = blockRange(layout, y, VIEW, was, keepBy);
    if (now === was) return { n, y, range: now };
    y += (was[0] - now[0]) * shift;
    was = now;
  }
  return { n: 50 };
}

/** The most redraws one step takes, scrolling down or up a pixel at a time. */
function worst(dir, shift, keepBy) {
  let range = [0, 0];
  let y = dir > 0 ? 3000 : 9000;
  range = blockRange(layout, y, VIEW, range, keepBy);
  let most = 0;
  for (let i = 0; i < 3000; i++) {
    const r = redraws(y + dir, range, shift, keepBy);
    most = Math.max(most, r.n);
    if (r.n >= 50) return 50;
    ({ y, range } = r);
  }
  return most;
}

test("a day built or dropped never undoes itself, whatever it moves the page by", () => {
  for (const shift of [-40, -4, -1, 1, 4, 40])
    for (const dir of [1, -1]) assert.ok(worst(dir, shift) <= 3, `shift ${shift}, direction ${dir}: ${worst(dir, shift)} redraws`);
});

test("with one limit for building and dropping, it does loop (so the test above means something)", () => {
  assert.equal(worst(1, 1, 0), 50);
});

test("everything near the screen is built, and what's far away isn't", () => {
  let range = [0, 0];
  for (const y of [0, 500, 40_000, 39_000, 90_000, 12]) {
    range = blockRange(layout, y, VIEW, range);
    layout.forEach((l, i) => {
      const gap = Math.max(l.top - (y + VIEW), y - (l.top + l.h));
      const built = i >= range[0] && i <= range[1];
      if (gap < NEAR) assert.ok(built, `day ${i} at ${y}`);
      if (gap > NEAR + KEEP) assert.ok(!built, `day ${i} at ${y}`);
    });
  }
  assert.deepEqual(blockRange([], 0, VIEW, [0, 0]), [0, 0]);
});
