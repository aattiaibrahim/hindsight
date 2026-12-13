import assert from "node:assert/strict";
import test from "node:test";
import { daysLeft } from "../src/autoClipDays.ts";

const day = 86_400_000;
test("how long an auto clip has left", () => {
  const now = 100 * day;
  assert.equal(daysLeft(now, 7, now), "deleted in 7 days");
  assert.equal(daysLeft(now - 5.5 * day, 7, now), "deleted in 2 days");
  assert.equal(daysLeft(now - 6.5 * day, 7, now), "deleted in a day");
  assert.equal(daysLeft(now - 9 * day, 7, now), "deleted soon");
  assert.equal(daysLeft(now - 900 * day, 0, now), null);
});
