import assert from "node:assert/strict";
import test from "node:test";
import { clipSpan, savedAt } from "../src/clipTime.ts";

test("a clip ends at the moment in its name, not when its file was finished", () => {
  const at = new Date(2026, 11, 24, 23, 32, 13).getTime();
  const name = "Valorant 12-24-2026 11-32-13 PM.mkv";
  assert.equal(savedAt({ name, modified: at + 4000 }), at);
  assert.deepEqual(clipSpan({ name, modified: at + 4000 }, 45), [at - 45_000, at]);
  assert.equal(savedAt({ name: "Valorant 12-24-2026 12-05-00 AM (fixed).mkv", modified: new Date(2026, 11, 24, 0, 5, 2).getTime() }), new Date(2026, 11, 24, 0, 5, 0).getTime());
  // A name that doesn't fit the file's date, or without a time: the file's date.
  assert.equal(savedAt({ name, modified: at + 3_600_000 }), at + 3_600_000);
  assert.equal(savedAt({ name: "Ace.mkv", modified: 5 }), 5);
});
