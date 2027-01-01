import assert from "node:assert/strict";
import test from "node:test";
import { SENS_GAMES, fit, fullTurn, scopeIn, sensIn, typed } from "../src/aimMath.ts";

const g = (n) => SENS_GAMES.find((x) => x.folder === n);
const val = g("valorant"), cs = g("counter-strike"), siege = g("siege"), ow = g("overwatch");

test("the same aim in other games", () => {
  const all = Object.fromEntries(SENS_GAMES.map((x) => [x.folder, sensIn(x, val, 0.35).value]));
  assert.deepEqual(all, { valorant: "0.350", "counter-strike": "1.11", overwatch: "3.71", siege: "4", apex: "1.11", "call of duty": "3.71", fortnite: "4.4", deadlock: "0.56", "marvel rivals": "1.40" });
  assert.equal(sensIn(val, cs, 1).value, "0.314");
  assert.equal(fullTurn(val, 0.35, 800).toFixed(1), "46.7");
});

test("says when a game can't go that exact", () => {
  assert.deepEqual(sensIn(siege, val, 0.35), { value: "4", exact: "4.28" });
  assert.deepEqual(fit(0.2, { digits: 0 }), { value: "1", exact: "0.2" });
  assert.deepEqual(fit(140, { digits: 0, max: 100 }), { value: "100", exact: "140" });
});

test("scopes keep how much slower or faster you like them", () => {
  assert.equal(scopeIn(cs.scopes[0], val, 1).value, "0.82");
  assert.equal(scopeIn(siege.scopes[0], val, 0.9).value, "45");
  assert.equal(scopeIn(val.scopes[0], ow, 37.89).value, "1.00");
  // From a game without confirmed scopes: matched to unscoped aim.
  assert.equal(scopeIn(ow.scopes[1], g("apex"), 0.5).value, "51.47");
  assert.deepEqual(["0,35", " 800 ", "", "0", "-1", "abc", "Infinity"].map(typed), [0.35, 800, null, null, null, null, null]);
});
