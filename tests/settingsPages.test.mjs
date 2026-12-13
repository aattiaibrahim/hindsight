import assert from "node:assert/strict";
import test from "node:test";
import { PAGES, TABS, isPage, placeFrom } from "../src/settingsPages.ts";

test("a remembered settings section opens where its settings are now", () => {
  const old = { general: "recording", audio: "sound", library: "storage", sharing: "share", appearance: "look", integrations: "deck", advanced: "app" };
  for (const [was, now] of Object.entries(old)) assert.equal(placeFrom(was), now);
  for (const [id] of TABS) assert.equal(placeFrom(id), id);
  for (const id of Object.keys(PAGES)) assert.equal(placeFrom(id), id);
  for (const junk of [null, undefined, "", "nope", "toString", "__proto__"]) assert.equal(placeFrom(junk), "recording");
});

test("every page goes back to a real tab", () => {
  const tabs = TABS.map(([id]) => id);
  for (const [id, p] of Object.entries(PAGES)) {
    assert.ok(isPage(id) && !tabs.includes(id));
    assert.ok(tabs.includes(p.in));
  }
});
