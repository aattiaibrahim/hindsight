import assert from "node:assert/strict";
import test from "node:test";
import { best, byDay, clipsByMatch, lastDays, result, totals } from "../src/valStats.ts";

const at = (d, h) => new Date(2026, 11, d, h).getTime();
const m = (id, d, h, won, lost, kda, more = {}) => ({ id, owner: "me#1", startedMs: at(d, h), endedMs: at(d, h) + 20 * 60_000, map: "Bind", mode: "", agent: "Hush", kda, hs: 40, score: 2000, won, lost, ...more });
const list = [m("a", 24, 23, 5, 4, [13, 6, 3]), m("b", 24, 20, 4, 5, [8, 7, 2], { hs: null, agent: "Reyna" }), m("c", 21, 9, 5, 5, [9, 0, 0])];

test("adds matches up, a draw as neither won nor lost", () => {
  assert.deepEqual(totals(list), { games: 3, won: 1, lost: 1, win: 50, kd: "2.31", kda: "2.69", hs: 40, cs: null, place: null, firsts: 0, acs: 214 });
  assert.deepEqual(totals([]), { games: 0, won: 0, lost: 0, win: null, kd: "0.00", kda: "0.00", hs: null, cs: null, place: null, firsts: 0, acs: 0 });
  assert.deepEqual(best(list, "agent").map((x) => [x.name, x.win]), [["Hush", 100], ["Reyna", 0]]);
});

test("a match with no known result, or left early, is neither won nor lost", () => {
  const odd = [m("d", 24, 12, null, null, [], { cs: 100 }), m("e", 24, 13, 3, 1, [2, 1], { unfinished: true, agents: ["Ash", "Mira"] })];
  assert.deepEqual(odd.map(result), ["", "Unfinished"]);
  assert.deepEqual([totals(odd).win, totals(odd).kd, totals(odd).cs], [null, "2.00", 100]);
  assert.deepEqual(best(odd, "agent", "games").map((x) => x.name).sort(), ["Ash", "Hush", "Mira"]);
});

test("TFT places average out, and a top 4 is a win", () => {
  const tft = [m("f", 24, 12, 1, 0, [], { place: 1 }), m("g", 24, 13, 0, 1, [], { place: 6 }), m("h", 24, 14, 1, 0, [], { place: 4 })];
  const { place, firsts, win } = totals(tft);
  assert.deepEqual([place, firsts, win], ["3.7", 1, 67]);
});

test("days off show in the chart, and not in the list", () => {
  assert.deepEqual(byDay(list).map(([, l]) => l.map((x) => x.id)), [["a", "b"], ["c"]]);
  assert.deepEqual(lastDays(list).map((d) => [new Date(d.day).getDate(), d.games]), [[21, 1], [22, 0], [23, 0], [24, 2]]);
  assert.equal(lastDays(list, 2).length, 2);
  assert.deepEqual(lastDays([]), []);
});

test("a clip goes to the match it was saved in", () => {
  const clip = (path, ms) => ({ path, name: path, modified: ms });
  const got = clipsByMatch(list, [clip("in a", at(24, 23) + 600_000), clip("between", at(24, 22)), clip("in b", at(24, 20) + 300_000)]);
  assert.deepEqual(Object.fromEntries(Object.entries(got).map(([k, v]) => [k, v.map((c) => c.path)])), { a: ["in a"], b: ["in b"] });
});
