import test from "node:test";
import assert from "node:assert/strict";
import { fightsOf } from "../src/fights.ts";

test("kills close together are one fight, further apart in a long clip", () => {
  assert.deepEqual(fightsOf([74.4, 79.2, 80.2, 105.2, 107], 130), [[74.4, 79.2, 80.2], [105.2, 107]]);
  assert.deepEqual(fightsOf([10, 40], 600), [[10, 40]]);
  assert.deepEqual(fightsOf([], 130), []);
});
