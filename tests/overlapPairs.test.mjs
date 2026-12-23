import test from "node:test";
import assert from "node:assert/strict";
import { overlapPairs } from "../src/overlapPairs.ts";

const clip = (name) => ({ path: `C:\\V\\${name}.mkv`, name });
const clips = ["a", "b", "c"].map(clip);
const set = (x, y, lead, lens) => ({ kind: "overlap", paths: [clip(x).path, clip(y).path], overlap: { lead, lens, joins: true } });
const none = () => false;

test("which clip is inside the other", () => {
  const inside = (lead, lens) => overlapPairs([set("a", "b", lead, lens)], clips, none, [])[0].inside?.name;
  assert.equal(inside(10, [60, 30]), "b");
  assert.equal(inside(0, [30, 60]), "a", "they start together: the short one");
  assert.equal(inside(0, [60, 30]), "b");
  assert.equal(inside(19, [35, 51]), undefined, "each has something of its own");
  assert.equal(overlapPairs([set("a", "b", 19, [35, 51])], clips, none, [])[0].shared, 16);
});

test("pairs that are gone, kept or about to lose their longer clip aren't shown", () => {
  const s = [set("a", "b", 10, [60, 30])];
  assert.equal(overlapPairs(s, clips, none, []).length, 1);
  assert.equal(overlapPairs(s, clips.slice(1), none, []).length, 0);
  assert.equal(overlapPairs(s, clips, () => true, []).length, 0);
  assert.equal(overlapPairs(s, clips, none, [clip("a").path]).length, 0);
  assert.equal(overlapPairs([{ kind: "copy", paths: s[0].paths }], clips, none, []).length, 0);
});
