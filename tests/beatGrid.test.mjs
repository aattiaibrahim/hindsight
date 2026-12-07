import test from "node:test";
import assert from "node:assert/strict";
import { fitToBeats, loudestStart, onBeat, snapTrim, steady, timelineBeats } from "../src/beatGrid.ts";

// 120 BPM: a beat every 0.5 s, a bar every 2 s. The first beat at 0.25 s, bars from the second beat.
const T = { bpm: 120, first: 0.25, barBeat: 1, confidence: 4 };
const close = (a, b, tol = 1e-6) => assert.ok(Math.abs(a - b) <= tol, `${a} is not ${b}`);
const same = (a, b, msg) => { assert.equal(a.length, b.length, msg); a.forEach((x, i) => assert.ok(Math.abs(x - b[i]) < 1e-9, `${msg ?? ""} ${a} is not ${b}`)); };

test("only a clear beat counts as steady", () => {
  assert.ok(steady(T));
  assert.ok(!steady({ ...T, confidence: 1.2 }));
  assert.ok(!steady({ ...T, bpm: NaN }));
  assert.ok(!steady(null));
});

test("beats on the timeline follow the song start and its loop", () => {
  const m = timelineBeats(T, 60, 0, 3);
  assert.deepEqual(m.map((x) => x.at), [0.25, 0.75, 1.25, 1.75, 2.25, 2.75]);
  assert.deepEqual(m.filter((x) => x.bar).map((x) => x.at), [0.75, 2.75]);
  // Starting the song on a bar line puts a bar at 0.
  const s = timelineBeats(T, 60, 0.75, 4.1).filter((x) => x.bar).map((x) => x.at);
  assert.deepEqual(s, [0, 2, 4]);
  // A 10 s song that loops: after the loop the grid starts again from the song's start.
  const loop = timelineBeats(T, 10, 9, 2).map((x) => x.at);
  assert.deepEqual(loop, [0.25, 0.75, 1.25, 1.75]);
  assert.deepEqual(timelineBeats(T, 0, 0, 10), []);
});

test("every cut lands on a bar line, from the clip's own footage, with its moment kept in", () => {
  const marks = timelineBeats(T, 300, 0.75, 120); // bars at 0, 2, 4, ...
  const pieces = [
    { start: 10, end: 17.3, length: 30, at: 14 },
    { start: 0, end: 6.6, length: 6.6, at: 5 },
    { start: 20, end: 24.9, length: 25, at: 24.5 },
  ];
  const fit = fitToBeats(pieces, marks, 1);
  let cursor = 0;
  fit.forEach((f, i) => {
    const p = pieces[i];
    assert.ok(f.cutOnBeat);
    assert.ok(f.start >= 0 && f.end <= p.length + 1e-9, `footage ${i}`);
    assert.ok(f.start <= p.at && f.end >= p.at, `moment kept ${i}`);
    cursor += f.end - f.start;
    close(cursor % 2 < 1 ? cursor % 2 : (cursor % 2) - 2, 0);
  });
  // 7.3 s → 8 s (nearest bar), 6.6 s of footage → 6 s, 4.9 s → 4 s.
  close(fit[0].end - fit[0].start, 8);
  close(fit[1].end - fit[1].start, 6);
  close(fit[2].end - fit[2].start, 4);
  // The big moment lands on a beat.
  let at = 0;
  fit.forEach((f, i) => {
    if (f.peakOnBeat) assert.ok(onBeat(at + pieces[i].at - f.start, marks, 1e-6), `peak ${i}`);
    at += f.end - f.start;
  });
  assert.ok(fit[0].peakOnBeat);
});

test("the montage stays about as long as it was", () => {
  const marks = timelineBeats(T, 300, 0.75, 200); // a bar every 2 s
  // Ten 7 s moments: halfway between 6 and 8 s each time.
  const fit = fitToBeats(Array.from({ length: 10 }, () => ({ start: 10, end: 17, length: 40, at: 14 })), marks, 1);
  const total = fit.reduce((n, f) => n + f.end - f.start, 0);
  assert.ok(Math.abs(total - 70) <= 1, `${total}`);
  assert.ok(fit.every((f) => f.cutOnBeat));
});

test("every two bars for the slower pace", () => {
  const marks = timelineBeats(T, 300, 0.75, 120);
  const fit = fitToBeats([{ start: 0, end: 5, length: 20, at: 3 }, { start: 0, end: 5, length: 20, at: 3 }], marks, 2);
  close(fit[0].end - fit[0].start, 4);
  // 10 s in all, halfway between 8 and 12: either, as long as it lands every 2 bars.
  const both = fit[0].end - fit[0].start + fit[1].end - fit[1].start;
  assert.ok(both === 8 || both === 12, `${both}`);
});

test("a clip too short for a bar is left alone, and the next ones still land on the grid", () => {
  const marks = timelineBeats({ ...T, bpm: 60 }, 300, 0.25, 120); // beats every 1 s from 0, bars at 1, 5, 9, ...
  const fit = fitToBeats([{ start: 0, end: 0.8, length: 0.8 }, { start: 0, end: 10, length: 30, at: 5 }], marks, 1);
  assert.deepEqual(fit[0], { start: 0, end: 0.8, cutOnBeat: false, peakOnBeat: false });
  assert.ok(fit[1].cutOnBeat);
  close((0.8 + fit[1].end - fit[1].start) % 4, 1);
});

test("nothing to fit to: clips unchanged", () => {
  const p = [{ start: 1, end: 4, length: 10 }];
  assert.deepEqual(fitToBeats(p, [], 1), [{ start: 1, end: 4, cutOnBeat: false, peakOnBeat: false }]);
});

test("two pieces of one clip never overlap once fitted to the beat", () => {
  const marks = timelineBeats(T, 120, 0, 120);
  // Two short moments 2-3 s apart, cut every 2 bars: each is stretched to 4 s or more,
  // which used to pull the second back into the first's footage (the same seconds twice).
  for (const [start, at] of [[14, 15], [14, 15.8], [14.5, 16.3], [15, 16.8]]) {
    const pieces = [{ start: 10, end: 12, length: 60, at: 11, source: "a" }, { start, end: start + 2, length: 60, at, source: "a" }];
    const fit = fitToBeats(pieces, marks, 2);
    assert.ok(fit[1].start >= fit[0].end - 1e-9, `${start}: ${JSON.stringify(fit)}`);
    assert.ok(fit.every((f) => f.cutOnBeat));
  }
  // Without a source (or different ones), as before.
  const free = fitToBeats([{ start: 10, end: 12, length: 60, at: 11 }, { start: 14, end: 16, length: 60, at: 15 }], marks, 2);
  const apart = fitToBeats([{ start: 10, end: 12, length: 60, at: 11, source: "a" }, { start: 14, end: 16, length: 60, at: 15, source: "b" }], marks, 2);
  assert.deepEqual(free, apart);
});

test("dragging a trim snaps the cut to the nearest beat", () => {
  const marks = timelineBeats(T, 300, 0.75, 60); // beats at 0, 0.5, 1, ...
  same(snapTrim(10, 2, 5.4, 20, "end", marks, 0.15), [2, 5.5]);
  same(snapTrim(10, 2.1, 5, 20, "start", marks, 0.15), [2, 5]);
  same(snapTrim(10, 2, 5.25, 20, "end", marks, 0.15), [2, 5.25], "too far from a beat: left as dragged");
  same(snapTrim(10.1, 2, 2.55, 20, "end", marks, 0.15), [2, 2.55], "not under half a second");
});

test("the song starts at the bar where it gets loud", () => {
  // Quiet for 40 s, then loud: 20 levels a second.
  const levels = [...Array(800).fill(60), ...Array(1600).fill(200)];
  const at = loudestStart(levels, 0.05, 120, T);
  assert.ok(Math.abs(at - 40) <= 1, `${at}`);
  // On a bar line (bars at 0.75 + 2k).
  close(((at - 0.75) % 2 + 2) % 2, 0);
  // Without a beat: the second it rises.
  close(loudestStart(levels, 0.05, 120, null), 40);
  // All the same loudness: from the start.
  assert.equal(loudestStart(Array(2400).fill(150), 0.05, 120, T), 0);
});
