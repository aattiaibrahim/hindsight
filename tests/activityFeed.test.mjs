import test from "node:test";
import assert from "node:assert/strict";
import { clipActivity, dayHeading, feed, mergeNasLog, nasActivity, noteVersion, updateActivity } from "../src/activityFeed.ts";

const H = 3600_000;
const NOW = Date.parse("2026-12-08T20:00:00");
const clip = (path, folder, hoursAgo, location = "local") => ({ path, name: path, folder, size: 1, modified: NOW - hoursAgo * H, external: false, location, onNas: false, source: "Hindsight" });

test("a game session's clips are one line, newest first", () => {
  const list = clipActivity(
    [clip("a", "VALORANT", 1), clip("b", "VALORANT", 1.5), clip("c", "VALORANT", 3), clip("d", "League", 2), clip("e", "VALORANT", 30)],
    NOW,
  );
  assert.deepEqual(
    list.map((a) => [a.title, a.clip.path]),
    [
      ["3 clips saved · VALORANT", "a"],
      ["Clip saved · League", "d"],
      ["Clip saved · VALORANT", "e"],
    ],
  );
});

test("other recorders' clips and clips older than a month aren't in the feed", () => {
  const list = clipActivity([clip("a", "Medal", 1, "linked"), clip("b", "VALORANT", 31 * 24), clip("c", "VALORANT", 2, "nas")], NOW);
  assert.deepEqual(list.map((a) => a.clip.path), ["c"]);
});

test("the NAS log keeps what the app forgot, without repeats, newest first", () => {
  const kept = [{ at: NOW - 5 * H, kind: "ok", text: "Copied 3 clips to the NAS" }, { at: NOW - 40 * 24 * H, kind: "ok", text: "too old" }];
  const now = [{ at: NOW - H, kind: "bad", text: "Lost the connection to the NAS" }, { at: NOW - 5 * H, kind: "ok", text: "Copied 3 clips to the NAS" }];
  const log = mergeNasLog(kept, now, NOW);
  assert.deepEqual(log.map((e) => e.text), ["Lost the connection to the NAS", "Copied 3 clips to the NAS"]);
  assert.deepEqual(nasActivity(log).map((a) => a.kind), ["nas-bad", "nas-ok"]);
});

test("a line the app repeated (its time moved) is one line", () => {
  const kept = [{ at: NOW - 3 * H, kind: "bad", text: "Lost the connection to the NAS" }];
  const now = [{ at: NOW - H, kind: "bad", text: "Lost the connection to the NAS" }, { at: NOW - 2 * H, kind: "ok", text: "Connected to the NAS" }, { at: NOW - 4 * H, kind: "bad", text: "Lost the connection to the NAS" }];
  assert.deepEqual(mergeNasLog(kept, now, NOW).map((e) => e.at), [NOW - H, NOW - 2 * H, NOW - 3 * H]);
});

test("a version is noted once, when it first runs", () => {
  const first = noteVersion({}, "0.1.190", NOW);
  assert.deepEqual(first, { "0.1.190": NOW });
  assert.equal(noteVersion(first, "0.1.190", NOW + H), first);
  const ups = updateActivity({ "0.1.189": NOW - 24 * H, "0.1.190": NOW }, (v) => (v === "0.1.190" ? "Notifications as a feed" : undefined));
  assert.deepEqual(feed(ups).map((a) => [a.title, a.detail]), [
    ["Updated to 0.1.190", "Notifications as a feed"],
    ["Updated to 0.1.189", undefined],
  ]);
});

test("day headings", () => {
  assert.equal(dayHeading(NOW - H, NOW), "Today");
  assert.equal(dayHeading(NOW - 24 * H, NOW), "Yesterday");
  assert.notEqual(dayHeading(NOW - 72 * H, NOW), "Yesterday");
});

test("a line that names one of your games gets its logo", () => {
  const at = (text, game) => ({ at: NOW, kind: "ok", text, game });
  const games = nasActivity([at("Copied League of Legends 12-29-2026 12-37-25 AM.mkv to the NAS"), at("Paused while you play VALORANT", "VALORANT"), at("Copied 3 clips to the NAS"), at("Freed up space: Overwatch 2 2026.mkv")], ["Overwatch", "League of Legends", "Overwatch 2"]).map((a) => a.game);
  assert.deepEqual(games, ["League of Legends", "VALORANT", undefined, "Overwatch 2"]);
});
