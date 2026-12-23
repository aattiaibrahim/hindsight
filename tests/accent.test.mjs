import test from "node:test";
import assert from "node:assert/strict";
import { parseHex, textOn } from "../src/accent.ts";

test("a typed colour is read, half-typed ones aren't", () => {
  assert.equal(parseHex(" 6CB8FF "), "#6cb8ff");
  assert.equal(parseHex("#6cb"), null, "still typing");
  assert.equal(parseHex("#6cb", true), "#66ccbb");
  for (const bad of ["", "#", "#12345", "#1234567", "red", "#ggg000"]) assert.equal(parseHex(bad, true), null, bad);
});

test("text on the colour is readable", () => {
  assert.equal(textOn("#ffffff"), "#000000");
  assert.equal(textOn("#ffd23f"), "#000000");
  assert.equal(textOn("#101040"), "#ffffff");
  assert.equal(textOn("#7a1fa2"), "#ffffff");
});
