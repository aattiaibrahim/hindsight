import assert from "node:assert/strict";
import test from "node:test";
import { clipTitle, clipWhen } from "../src/miniClip.ts";

test("a clip Hindsight named shows as its game; a name of its own stays", () => {
  assert.deepEqual(clipTitle("League of Legends 12-13-2026 3-54-14 AM.mp4", "League of Legends"), { title: "League of Legends", own: false });
  assert.deepEqual(clipTitle("Valorant 2026-11-22 14-05-33", "VALORANT"), { title: "VALORANT", own: false });
  assert.deepEqual(clipTitle("Mirage AWP flick.mp4", "Counter-Strike 2"), { title: "Mirage AWP flick", own: true });
  assert.equal(clipTitle("Valorant ace 12-13-2026.mkv", "Valorant").title, "Valorant ace 12-13-2026");
  assert.equal(clipTitle("2026-11-22 Valorant", "Valorant").own, true);
});

test("when a clip was saved", () => {
  const now = new Date(2026, 11, 13, 9, 0).getTime();
  const at = (...a) => clipWhen(new Date(...a).getTime(), now);
  assert.equal(at(2026, 11, 13, 9, 0), "just now");
  assert.equal(at(2026, 11, 13, 8, 48), "12 min ago");
  assert.match(at(2026, 11, 13, 3, 54), /^Today, /);
  assert.match(at(2026, 11, 12, 23, 2), /^Yesterday, /);
  assert.doesNotMatch(at(2026, 11, 4, 3, 54), /Today|Yesterday|2026/);
  assert.match(at(2025, 11, 4, 3, 54), /2025/);
});
