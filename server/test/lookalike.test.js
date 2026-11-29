// The same clip under another name, on the NAS: found by its pictures, never by its
// name, and two different clips of the same length aren't called the same.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { joinSets, Lookalikes, MOMENTS, momentsFor, pairsOf, sameLength, samePictures } from "../src/lookalike.js";

const N = 32 * 18;
const frame = (seed) => Buffer.from(Array.from({ length: N }, (_, i) => ((Math.imul(i, 2654435761) ^ Math.imul(seed, 40503)) >>> 7) & 255));
const clip = (seeds) => seeds.map((s, i) => [MOMENTS[i], frame(s)]);

test("the same pictures match, a little off or with one odd frame", () => {
  const a = clip([1, 2, 3, 4, 5, 6]);
  const b = a.map(([t, f]) => [t, Buffer.from(f.map((x) => Math.min(255, x + 3)))]);
  assert.equal(samePictures(a, b), true);
  const c = a.map(([t, f], i) => [t, i === 2 ? frame(99) : f]);
  assert.equal(samePictures(a, c), true);
});

test("different clips don't, nor half the same, nor black screens", () => {
  assert.equal(samePictures(clip([1, 2, 3, 4, 5, 6]), clip([11, 12, 13, 14, 15, 16])), false);
  assert.equal(samePictures(clip([1, 2, 3, 4, 5, 6]), clip([1, 2, 3, 14, 15, 16])), false);
  const black = MOMENTS.slice(0, 6).map((t) => [t, Buffer.alloc(N)]);
  assert.equal(samePictures(black, black), false);
});

test("different dark scenes don't match, the same dark clip does", () => {
  const dark = (seed) => Buffer.from(frame(seed).map((x) => x % 24));
  const a = MOMENTS.slice(0, 8).map((t, i) => [t, dark(i + 1)]);
  const b = MOMENTS.slice(0, 8).map((t, i) => [t, dark(i + 40)]);
  assert.equal(samePictures(a, b), false);
  assert.equal(samePictures(a, a.map(([t, f]) => [t, Buffer.from(f.map((x) => x + 1))])), true);
});

test("only clips of the same length are paired, and pairs join into sets", () => {
  assert.equal(sameLength(120, 120.4), true);
  assert.equal(sameLength(120, 121), false);
  assert.deepEqual(momentsFor(7), [1, 3, 6]);
  const pairs = pairsOf([
    { rel: "A/a.mp4", duration: 120 },
    { rel: "B/b.mp4", duration: 120.3 },
    { rel: "C/c.mp4", duration: 60 },
    { rel: "D/d.mp4", duration: 1 },
    { rel: "E/e.mp4", duration: 120.2 },
  ]);
  assert.deepEqual(pairs.map(([x, y]) => [x.rel, y.rel].sort()).sort(), [["A/a.mp4", "B/b.mp4"], ["A/a.mp4", "E/e.mp4"], ["B/b.mp4", "E/e.mp4"]].sort());
  assert.deepEqual(joinSets([["a", "b"], ["b", "c"], ["x", "y"]]), [["a", "b", "c"], ["x", "y"]]);
});

const FFMPEG = process.env.FFMPEG || "ffmpeg";
const hasFfmpeg = spawnSync(FFMPEG, ["-version"]).status === 0;

test("a renamed re-encode is found in another folder; another clip of the same length isn't", { skip: !hasFfmpeg && "no ffmpeg" }, async () => {
  const root = await mkdtemp(path.join(tmpdir(), "lookalike-"));
  try {
    for (const d of ["Valorant", "Medal", "Other"]) await mkdir(path.join(root, d));
    const make = (args, out) => assert.equal(spawnSync(FFMPEG, ["-hide_banner", "-loglevel", "error", "-y", ...args, path.join(root, out)]).status, 0);
    // A moving picture (mandelbrot zooms), 12 seconds; the other clip starts elsewhere.
    make(["-f", "lavfi", "-i", "mandelbrot=s=320x180:rate=30", "-t", "12", "-c:v", "mpeg4", "-q:v", "3"], "Valorant/Valorant 2026-11-28 10-00-00.mp4");
    make(["-i", path.join(root, "Valorant/Valorant 2026-11-28 10-00-00.mp4"), "-vf", "scale=160:90", "-c:v", "mpeg4", "-q:v", "20"], "Medal/MedalTVValorant20261128100000.mp4");
    make(["-f", "lavfi", "-i", "testsrc2=s=320x180:rate=30", "-t", "12", "-c:v", "mpeg4", "-q:v", "3"], "Other/Something else.mp4");
    const clips = [
      { rel: "Valorant/Valorant 2026-11-28 10-00-00.mp4", duration: 12 },
      { rel: "Medal/MedalTVValorant20261128100000.mp4", duration: 12 },
      { rel: "Other/Something else.mp4", duration: 12 },
    ];
    const meta = new Map(clips.map((c) => [c.rel, { duration: c.duration }]));
    const l = new Lookalikes({ library: { root, clips }, cacheDir: root, meta: (c) => meta.get(c.rel) });
    await l.init();
    await l.run();
    assert.deepEqual(l.status().sets, [["Medal/MedalTVValorant20261128100000.mp4", "Valorant/Valorant 2026-11-28 10-00-00.mp4"]]);
    // A second look reads nothing again (all cached) and finds the same.
    const again = new Lookalikes({ library: { root, clips }, cacheDir: root, meta: (c) => meta.get(c.rel), read: () => assert.fail("read again") });
    await again.init();
    await again.run();
    assert.equal(again.status().sets.length, 1);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
