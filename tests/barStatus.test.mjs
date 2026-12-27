import assert from "node:assert/strict";
import { test } from "node:test";
import { bufferWord, nasWord } from "../src/barStatus.ts";

test("the side menu says a word or two while all is well, and names a problem", () => {
  const on = { enabled: true, running: true, lastError: null, audioError: null };
  assert.deepEqual(bufferWord(on), { text: "Ready", look: "on" });
  assert.equal(bufferWord(null).text, "Starting…");
  assert.equal(bufferWord({ ...on, enabled: false, running: false, lastError: "old" }).text, "Replay off");
  assert.equal(bufferWord({ ...on, running: false }).text, "Starting…");
  assert.equal(bufferWord({ ...on, running: false, lastError: "x" }).look, "err");
  assert.equal(bufferWord({ ...on, audioError: "x" }).text, "Sound problem: see why");
});

test("the NAS shows up in the side menu only when there's something to say", () => {
  const ok = { enabled: true, reachable: true, pending: 0, copying: null, lastError: null, doneFiles: 0, totalFiles: 0 };
  assert.equal(nasWord(ok), null);
  assert.equal(nasWord({ ...ok, enabled: false, reachable: false }), null);
  assert.equal(nasWord({ ...ok, copying: "a.mkv", doneFiles: 1, totalFiles: 5 }), "Copying 2 of 5");
  assert.equal(nasWord({ ...ok, copying: "a.mkv" }), "Copying…");
  assert.equal(nasWord({ ...ok, copying: "a.mkv", freeing: true, freeDone: 2, freeTotal: 9 }), "Freeing up space 3 of 9");
  assert.equal(nasWord({ ...ok, pending: 3, paused: true }), "3 to copy later");
  assert.equal(nasWord({ ...ok, lastError: "x" }), "NAS problem: see why");
  assert.equal(nasWord({ ...ok, reachable: false }), "Can't reach the NAS");
});
