import test from "node:test";
import assert from "node:assert/strict";
import { beatOffset, beatsFromWaveform, findBeatCandidates, waveformPeak } from "../src/beatCandidates.ts";

test("suggests distinct onsets and does not invent beats in silence", () => {
  const samples = new Float32Array(100);
  for (const n of [20, 40, 60]) samples[n] = 0.9;
  assert.deepEqual(findBeatCandidates(samples, 20), [1, 2, 3]);
  assert.deepEqual(findBeatCandidates(new Float32Array(100), 20), []);
  assert.deepEqual(findBeatCandidates(samples, 0), []);
});
test("aligns the selected clip moment with the selected song beat", () => {
  assert.equal(beatOffset(2, 5, 12), 3);
  assert.equal(beatOffset(5, 2, 12), null);
  assert.equal(beatOffset(0, 12, 12), null);
  assert.equal(beatOffset(-1, 2, 12), null);
  assert.equal(beatOffset(NaN, 2, 12), null);
});
test("handles Hindsight waveform levels and ignores invalid data", () => {
  const levels = Array(120).fill(0);
  levels[20] = 240; levels[40] = 240; levels[100] = 240;
  assert.deepEqual(beatsFromWaveform(levels, 0.05, 4), [1, 2]);
  assert.deepEqual(beatsFromWaveform(levels, 0, 4), []);
  assert.deepEqual(beatsFromWaveform(levels, 0.05, 0), []);
});
test("timeline waveform follows song offset and wraps at the end", () => {
  const levels = [10, 20, 30, 40];
  assert.equal(waveformPeak(levels, 1, 4, 2, 3), 30);
  assert.equal(waveformPeak(levels, 1, 4, 4, 5), 10);
  assert.equal(waveformPeak(levels, 1, 4, 3, 5), 40);
  assert.equal(waveformPeak(levels, 0, 4, 0, 1), 0);
});
