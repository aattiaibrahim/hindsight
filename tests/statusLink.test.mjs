import assert from "node:assert/strict";
import test from "node:test";
import { statusLink } from "../src/statusLink.ts";

const now = 1_000_000_000_000;
const hour = 3_600_000;
const u = (host, at, expires = null) => ({ host, url: `https://${host}.example/${at}.mp4`, at, bytes: 1, expires });

test("a link that lasts wins over a newer one that runs out", () => {
  const keeps = u("catbox", 1);
  assert.equal(statusLink([keeps, u("litterbox", 2, now + 72 * hour)], now), keeps);
});

test("the newest of the same kind wins", () => {
  const b = u("streamable", 5);
  assert.equal(statusLink([u("catbox", 1), b], now), b);
});

test("Discord's links, run out ones and no links give nothing", () => {
  assert.equal(statusLink([u("discord", 1), u("litterbox", 2, now - 1), u("litterbox", 3, now + hour / 2)], now), null);
  assert.equal(statusLink(undefined, now), null);
});
