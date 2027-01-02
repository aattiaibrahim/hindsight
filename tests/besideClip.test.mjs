import test from "node:test";
import assert from "node:assert/strict";
import { besideClip } from "../src/besideClip.ts";

const all = ["a", "b", "c", "d"].map((n) => `C:\\V\\Siege\\${n}.mkv`);
const [a, b, c, d] = all;

test("previous and next follow the list the clip was opened from", () => {
  assert.deepEqual(besideClip(b, [d, b, a], all), [d, a]);
  assert.deepEqual(besideClip(d, [d, b, a], all), [null, b]);
  assert.deepEqual(besideClip(a, [d, b, a], all), [b, null]);
  assert.deepEqual(besideClip(b, [], all), [a, c], "opened from elsewhere: every clip");
  assert.deepEqual(besideClip(null, all, all), [null, null]);
});

test("clips that are gone are skipped, and moved ones found again", () => {
  assert.deepEqual(besideClip(b, [a, b, c, d], [a, b, d]), [a, d]);
  const nas = "\\\\nas\\clips\\Siege\\b.mp4";
  assert.deepEqual(besideClip(nas, all, [a, nas, c, d]), [a, c], "the open one moved to the NAS");
  assert.deepEqual(besideClip(a, all, [a, nas, c, d]), [null, nas], "the next one did");
});
