import test from "node:test";
import assert from "node:assert/strict";
import { wholeSaves } from "../src/trimRules.ts";

const pad = (n) => String(n).padStart(2, "0");
const clip = (name, seconds, ext = "mp4") => ({ path: `C:\\V\\Game\\${name}.${ext}`, name, seconds });
const many = (n, seconds, at = 0) => Array.from({ length: n }, (_, i) => clip(`Game 2025-01-02 03-${pad(at + i)}-00`, seconds(i)));
const whole = (clips, saves = [], buffer) => clips.filter((c) => wholeSaves(clips, new Set(saves), buffer).has(c.path)).length;

test("your buffer length says nothing about another app's clips", () => {
  assert.equal(whole([clip("Game 05-02-2025 2-40-31 PM", 125.9)], [], 130), 0);
  assert.equal(whole([clip("Game 12-23-2026 9-24-00 PM", 130.1, "mkv")], [], 130), 1);
  assert.equal(whole([clip("Game 2025-01-02 03-04-05", 119)], [], 130), 1, "a usual length");
});

test("an app's save length shows by how many clips share it", () => {
  const trims = many(10, (i) => 12 + i * 1.7, 40);
  assert.equal(whole([...many(4, (i) => 85 + i * 0.1), ...trims]), 4);
  assert.equal(whole([...many(3, () => 85), ...trims]), 0, "three may be chance");
  assert.equal(whole([...many(20, () => 30), ...trims]), 20);
  assert.equal(whole([...many(9, () => 30), ...trims]), 0, "short ones need more");
  assert.equal(whole([...many(10, () => 30), ...many(45, (i) => 70 + i * 0.9, 10)]), 0, "a small part of what it made: a habit");
  const two = [...many(2, () => 85), clip("Game 01-02-2025 3-04-05 PM", 85), clip("Game 01-03-2025 3-04-05 PM", 85)];
  assert.equal(whole(two), 0, "two apps' clips aren't counted together");
});

test("edits, recordings and noted saves", () => {
  assert.equal(whole([clip("Edits 2025-09-01 02-01-10", 120)]), 0);
  assert.equal(whole([clip("Game Recording 2026-01-01", 700, "mkv")]), 1);
  assert.equal(whole([clip("Screen Recording 2025-01-01", 70)]), 0);
  assert.equal(whole([clip("Game 1", 77, "mkv")], ["game 1.mkv"], 120), 1, "saved before the buffer was full");
  assert.equal(whole([clip("Game 1", 0)]), 1, "length not known yet");
});
