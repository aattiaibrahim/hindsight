import test from "node:test";
import assert from "node:assert/strict";
import { frozenFor, isFixed, replaysFor } from "../src/replayPairs.ts";

const now = 1_800_000_000_000;
const clip = (folder, name, hoursAgo) => ({ path: `C:\\V\\${folder}\\${name}.mkv`, folder, modified: now - hoursAgo * 3_600_000 });
const froze = clip("Valorant", "froze", 10);
const replay = clip("Valorant", "replay", 1);
const names = (l) => l.map((c) => c.path.split("\\").pop());

test("a frozen clip's replay: newer, same game, not frozen itself", () => {
  const clips = [froze, replay, clip("Valorant", "older", 20), clip("Valorant", "froze2", 2), clip("CS2", "other", 1), clip("Valorant", "froze2 (fixed)", 2)];
  assert.deepEqual(names(replaysFor(froze.path, clips, ["froze.mkv", "froze2.mkv"])), ["replay.mkv"]);
  assert.deepEqual(replaysFor("C:\\gone.mkv", clips, []), []);
});

test("a new recording's frozen clips: recent, same game, not fixed yet", () => {
  const frozen = ["froze.mkv", "old.mkv", "cs.mkv", "done.mkv"];
  const clips = [froze, replay, clip("Valorant", "old", 24 * 20), clip("CS2", "cs", 5), clip("Valorant", "done", 5), clip("Valorant", "done (fixed)", 5)];
  assert.deepEqual(names(frozenFor(replay.path, clips, frozen, now)), ["froze.mkv"]);
  assert.deepEqual(frozenFor(froze.path, clips, frozen, now), [], "it froze too");
  assert.ok(isFixed("D:\\x\\done.mp4", clips));
});
