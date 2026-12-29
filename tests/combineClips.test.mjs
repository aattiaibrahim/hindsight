import assert from "node:assert/strict";
import test from "node:test";
import { dropAt, follows, movedTo, oldestFirst } from "../src/combineClips.ts";

const clip = (folder, file, modified = 0) => ({ path: `C:\\clips\\${folder}\\${file}`, folder, modified });

test("a clip that carries on from another is matched to it, in its own game", () => {
  const a = clip("Valorant", "A clip.mkv", 1), b = clip("Valorant", "B.mkv", 2), other = clip("CS2", "A clip.mkv", 3);
  const notes = { "b.mkv": "A clip.mkv", "a clip.mkv": "gone.mkv" };
  assert.deepEqual([...follows([b, other, a], notes)], [[b.path, a]]);
  assert.equal(follows([b, other], notes).size, 0, "the first one was deleted");
  assert.equal(follows([a, b], {}).size, 0);
});

test("the oldest goes first", () => {
  assert.deepEqual(oldestFirst([{ modified: 3 }, { modified: 1 }, { modified: 2 }]).map((c) => c.modified), [1, 2, 3]);
});

test("dragging passes a clip at its middle and doesn't jump back", () => {
  const wide = [{ left: 0, width: 200 }, { left: 200, width: 50 }];
  assert.equal(dropAt(wide, 1, 150), 1);
  assert.equal(dropAt(wide, 1, 90), 0);
  // The narrow one is now first and the pointer is over the wide one: it stays.
  assert.equal(dropAt([{ left: 0, width: 50 }, { left: 50, width: 200 }], 0, 90), 0);
  assert.equal(dropAt([{ left: 0, width: 50 }, { left: 50, width: 50 }, { left: 100, width: 50 }], 0, 140), 2);
  assert.deepEqual(movedTo(["a", "b", "c"], 0, 2), ["b", "c", "a"]);
  assert.deepEqual(movedTo(["a", "b", "c"], 0, -1), ["a", "b", "c"]);
});
