import assert from "node:assert/strict";
import test from "node:test";
import { clipSpan, joinFound, savedAt } from "../src/clipTime.ts";

test("a clip ends at the moment in its name, not when its file was finished", () => {
  const at = new Date(2026, 11, 24, 23, 32, 13).getTime();
  const name = "Valorant 12-24-2026 11-32-13 PM.mkv";
  assert.equal(savedAt({ name, modified: at + 4000 }), at + 870);
  assert.deepEqual(clipSpan({ name, modified: at + 4000 }, 45), [at - 44_130, at + 870]);
  assert.deepEqual(clipSpan({ name, modified: at + 4000 }, 45, at + 1200), [at - 43_800, at + 1200], "its exact end, when known");
  assert.equal(savedAt({ name: "Valorant 12-24-2026 12-05-00 AM (fixed).mkv", modified: new Date(2026, 11, 24, 0, 5, 2).getTime() }), new Date(2026, 11, 24, 0, 5, 0).getTime() + 870);
  // A name that doesn't fit the file's date, or without a time: the file's date.
  assert.equal(savedAt({ name, modified: at + 3_600_000 }), at + 3_600_000);
  assert.equal(savedAt({ name: "Ace.mkv", modified: 5 }), 5);
});

test("a combined clip's kills are where each clip plays, whatever was missing between them", () => {
  const found = (gold, ...at) => ({ matchId: "m", moments: at.map((t) => ({ at: t, kill: true, name: "", agent: "" })), gold });
  // 20 s, then 30 s recorded four minutes later; a kill past a part's end isn't in the clip.
  const apart = [[1_000_000, 20], [1_260_000, 30]];
  const f = joinFound(apart, [found([[0, 1]], 5, 24), found([[0, 2]], 7.5)], false);
  assert.deepEqual([f.moments.map((m) => m.at), f.gold], [[5, 27.5], []]);
  // Straight on from each other: the gold lead still fits, counted from the clip's start.
  assert.deepEqual(joinFound([[1_000_000, 20], [1_021_000, 30]], [found([[0, 1]]), found([[0, 2]])], false).gold, [[21, 2]]);
  assert.equal(joinFound([[1_000_000, 20], [1_021_000, 30]], [found([]), { ...found([[0, 2]]), began: -600 }], false).began, -579, "and so does when the game began");
  // One part in no known match; none of them in any.
  assert.deepEqual(joinFound(apart, [null, found([], 1)], false).moments.map((m) => m.at), [21]);
  assert.equal(joinFound(apart, [null, null], false), null);
});
