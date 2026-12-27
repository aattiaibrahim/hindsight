import test from "node:test";
import assert from "node:assert/strict";
import { fightsOf } from "../src/fights.ts";

test("kills too close for an icon each share one, on the first", () => {
  const at = (list, duration) => fightsOf(list.map((t) => ({ at: t })), duration).map((f) => f.map((m) => m.at));
  assert.deepEqual(at([3.5, 18.6, 19.4], 26), [[3.5], [18.6, 19.4]]);
  // A long run of kills doesn't melt into one icon: the next starts once there's room.
  assert.deepEqual(at([10, 15, 20, 25], 100), [[10, 15], [20, 25]]);
  assert.deepEqual(at([], 130), []);
});
