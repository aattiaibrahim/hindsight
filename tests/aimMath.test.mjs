import assert from "node:assert/strict";
import test from "node:test";
import { SENS_GAMES, fit, fullTurn, scopeIn, sensIn, typed, withFov, withMultiplier } from "../src/aimMath.ts";

const g = (n) => SENS_GAMES.find((x) => x.folder === n);
const val = g("valorant"), cs = g("counter-strike"), siege = g("siege"), ow = g("overwatch");

test("the same aim in other games", () => {
  const all = Object.fromEntries(SENS_GAMES.slice(0, 9).map((x) => [x.folder, sensIn(x, val, 0.35).value]));
  assert.deepEqual(all, { valorant: "0.350", "counter-strike": "1.11", overwatch: "3.71", siege: "4", apex: "1.11", "call of duty": "3.71", fortnite: "4.4", deadlock: "0.56", "marvel rivals": "1.40" });
  assert.equal(sensIn(val, cs, 1).value, "0.314");
  assert.equal(fullTurn(val, 0.35, 800).toFixed(1), "46.7");
});

// What the converters these came from show.
test("games whose slider isn't even, or that go by field of view", () => {
  const sm = withFov(g("space marine")), bf = g("battlefield 6"), rust = g("rust");
  assert.deepEqual([10, 20].map((s) => sensIn(cs, sm, s).value), ["3.80", "15.19"]);
  assert.equal(sensIn(val, sm, 20).value, "4.773");
  assert.equal(sensIn(sm, cs, 3.797).value, "10.0");
  assert.equal(sensIn(cs, withFov(g("space marine"), 1.2), 20).value, "18.22");
  assert.equal(sensIn(bf, cs, 1).exact, "11.3");
  assert.equal(fullTurn(bf, 15, 800).toFixed(1), "40.3");
  assert.equal(sensIn(bf, cs, 0.05).exact, "0");
  assert.equal(sensIn(cs, withFov(rust), 1).value, "6.14");
  assert.equal(sensIn(cs, withFov(rust, 75), 1).value, "5.11");
  assert.equal(sensIn(cs, g("hunt"), 1).value, "1.95");
  assert.equal(sensIn(cs, g("marathon"), 20).value, "3.00");
});

test("says when a game can't go that exact", () => {
  assert.deepEqual(sensIn(siege, val, 0.35), { value: "4", exact: "4.28" });
  assert.deepEqual(fit(0.2, { digits: 0 }), { value: "1", exact: "0.2" });
  assert.deepEqual(fit(140, { digits: 0, max: 100 }), { value: "100", exact: "140" });
});

test("Siege's multiplier and its nine scopes", () => {
  const mine = withMultiplier(siege, 0.00223);
  assert.equal(sensIn(val, mine, 26).value, "0.237");
  assert.deepEqual(sensIn(mine, val, 0.35), { value: "38" });
  assert.equal(withMultiplier(val, 0.00223), val);
  const scoped = [48, 98, 100, 83, 103, 87, 94, 94, 94];
  // Widowmaker takes after the 2.5x, Ashe after the 2x.
  assert.deepEqual(ow.scopes.map((s) => scopeIn(s, mine, scoped).value), ["62.90", "100.00"]);
  assert.deepEqual(siege.scopes.map((s) => scopeIn(s, ow, [37.89, 25.735]).value), ["25", "25", "25", "50", "50", "50", "50", "50", "50"]);
});

test("scopes keep how much slower or faster you like them", () => {
  assert.equal(scopeIn(cs.scopes[0], val, [1]).value, "0.82");
  assert.equal(scopeIn(siege.scopes[0], val, [0.9]).value, "45");
  assert.equal(scopeIn(val.scopes[0], ow, [37.89, 60]).value, "1.00");
  // From a game without confirmed scopes: matched to unscoped aim.
  assert.equal(scopeIn(ow.scopes[1], g("apex"), [0.5]).value, "51.47");
  assert.deepEqual(["0,35", " 800 ", "", "0", "-1", "abc", "Infinity"].map(typed), [0.35, 800, null, null, null, null, null]);
});
