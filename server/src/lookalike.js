// The same clip under another name, on the NAS itself (the desktop app does the
// same for clips on the PC: src-tauri/src/lookalike.rs, same rules). A Medal copy
// of a Hindsight clip, a renamed export, a compressed copy: they differ by name and
// byte for byte, but show the same pictures at the same moments.
//
// - Only clips of the same length (within half a second) are compared, so most
//   clips are never read.
// - Each is looked at with a tiny grey frame at set moments (1 s, 3 s, 6 s, ...),
//   one ffmpeg run per clip, kept in the cache (read again only if the file changes).
// - The same clip only when at least three moments have something on screen and
//   four in five of those match; black screens and fades say nothing.
// - It only reads and lists. Removing a copy is the desktop app's Cleanup, through
//   the trash (cleanup.js).

import { spawn } from "node:child_process";
import { readFile, rename, stat, writeFile } from "node:fs/promises";
import { setPriority } from "node:os";
import path from "node:path";

const W = 32;
const H = 18;
const N = W * H;
/** Mean grey difference (0-255) under which two tiny frames are the same picture. */
const SAME = 12;
/** Frames flatter than this (black, a fade, a plain loading screen) say nothing. */
const FLAT = 6;
/** And the same picture has the same shapes in the same places (correlation): two
 *  different dark scenes are close in brightness but don't line up (about 0). */
const SHAPES = 0.6;
export const MOMENTS = [1, 3, 6, 10, 15, 21, 28, 36, 45, 60, 80, 110];
const FFMPEG = () => process.env.FFMPEG || "ffmpeg";

export const sameLength = (a, b) => a > 0 && b > 0 && Math.abs(a - b) <= Math.max(0.5, Math.max(a, b) * 0.005);
export const momentsFor = (duration) => MOMENTS.filter((t) => t < duration - 0.5);

function diff(a, b) {
  let s = 0;
  for (let i = 0; i < N; i++) s += Math.abs(a[i] - b[i]);
  return s / N;
}

function mean(a) {
  let m = 0;
  for (let i = 0; i < a.length; i++) m += a[i];
  return m / a.length;
}

function spread(a) {
  const m = mean(a);
  let v = 0;
  for (let i = 0; i < a.length; i++) v += (a[i] - m) ** 2;
  return Math.sqrt(v / a.length);
}

/** How well the light and dark of two frames line up: 1 the same shapes, 0 unrelated. */
function correlation(a, b) {
  const ma = mean(a), mb = mean(b), sa = spread(a), sb = spread(b);
  if (!sa || !sb) return 0;
  let c = 0;
  for (let i = 0; i < N; i++) c += (a[i] - ma) * (b[i] - mb);
  return c / N / sa / sb;
}

/** Two clips' frames ([[moment, bytes]]): the same pictures at the moments both have. */
export function samePictures(a, b) {
  let telling = 0;
  let alike = 0;
  for (const [t, fa] of a) {
    const fb = b.find(([u]) => Math.abs(u - t) < 0.01)?.[1];
    if (!fb) continue;
    if (spread(fa) < FLAT && spread(fb) < FLAT) continue;
    telling++;
    if (diff(fa, fb) < SAME && correlation(fa, fb) >= SHAPES) alike++;
  }
  return telling >= 3 && alike * 5 >= telling * 4;
}

/** The tiny grey frames at `times`: each its own seek, stacked into one picture by one ffmpeg run. */
export function framesAt(file, times) {
  return new Promise((resolve, reject) => {
    if (!times.length) return resolve([]);
    const args = ["-hide_banner", "-nostats", "-loglevel", "error"];
    for (const t of times) args.push("-ss", t.toFixed(3), "-an", "-sn", "-i", file);
    const one = (i) => `[${i}:v:0]scale=${W}:${H}:flags=area,format=gray,setpts=PTS-STARTPTS[a${i}]`;
    const graph =
      times.length === 1
        ? one(0).replace("[a0]", "[o]")
        : `${times.map((_, i) => one(i)).join(";")};${times.map((_, i) => `[a${i}]`).join("")}vstack=inputs=${times.length}[o]`;
    args.push("-filter_complex", graph, "-map", "[o]", "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1");
    const p = spawn(FFMPEG(), args, { stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
    // In the background: anything else the NAS is doing goes first.
    try {
      setPriority(p.pid, 15);
    } catch {}
    const out = [];
    let err = "";
    p.stdout.on("data", (d) => out.push(d));
    p.stderr.on("data", (d) => (err = (err + d).slice(-1000)));
    p.on("error", reject);
    p.on("close", (code) => {
      const buf = Buffer.concat(out);
      if (code !== 0 || buf.length !== N * times.length) return reject(new Error(err.trim().split("\n").pop() || `ffmpeg exited ${code}`));
      resolve(times.map((t, i) => [t, buf.subarray(i * N, (i + 1) * N)]));
    });
  });
}

/** Pairs of clips ({ rel, duration }) worth comparing: the same length. */
export function pairsOf(clips) {
  const list = clips.filter((c) => c.duration > 2).sort((a, b) => a.duration - b.duration);
  const out = [];
  for (let i = 0; i < list.length; i++) {
    for (let j = i + 1; j < list.length && sameLength(list[i].duration, list[j].duration); j++) {
      if (list[i].rel.toLowerCase() !== list[j].rel.toLowerCase()) out.push([list[i], list[j]]);
    }
  }
  return out;
}

/** Matching pairs joined into sets (a clip saved three times is one set), each sorted. */
export function joinSets(pairs) {
  const sets = [];
  for (const [a, b] of pairs) {
    const s = sets.find((x) => x.includes(a) || x.includes(b));
    if (!s) sets.push([a, b]);
    else for (const p of [a, b]) if (!s.includes(p)) s.push(p);
  }
  return sets.map((s) => s.sort());
}

export class Lookalikes {
  /** `meta(clip)`: what's known about a clip ({ duration }) from media.js. */
  constructor({ library, cacheDir, meta, read = framesAt }) {
    this.library = library;
    this.meta = meta;
    this.read = read;
    this.file = path.join(cacheDir, "lookalikes.json");
    this.cache = {};
    this.state = { running: false, done: 0, total: 0, sets: [], checkedAt: null, lastError: null };
  }

  async init() {
    try {
      this.cache = JSON.parse(await readFile(this.file, "utf8"));
    } catch {
      this.cache = {};
    }
  }

  async save() {
    const tmp = `${this.file}.tmp`;
    await writeFile(tmp, JSON.stringify(this.cache));
    await rename(tmp, this.file);
  }

  status() {
    return { ...this.state, sets: this.state.sets.map((s) => [...s]) };
  }

  /** Look again in the background (if it isn't already). */
  start() {
    if (this.state.running) return this.status();
    this.state = { ...this.state, running: true, done: 0, total: 0, lastError: null };
    this.run()
      .catch((e) => (this.state.lastError = String(e.message || e)))
      .finally(() => {
        this.state.running = false;
        this.state.checkedAt = Date.now();
      });
    return this.status();
  }

  async run() {
    const clips = this.library.clips.map((c) => ({ rel: c.rel, duration: Number(this.meta(c)?.duration) || 0 }));
    const pairs = pairsOf(clips);
    const need = [...new Map(pairs.flat().map((c) => [c.rel, c])).values()];
    const fileOf = (rel) => path.join(this.library.root, ...rel.split("/"));
    // Each clip's frames, read once while its size and date stay the same.
    const todo = [];
    for (const c of need) {
      let st;
      try {
        st = await stat(fileOf(c.rel));
      } catch {
        continue;
      }
      const e = this.cache[c.rel];
      if (!e || e.size !== st.size || e.modified !== st.mtimeMs) todo.push({ ...c, size: st.size, modified: st.mtimeMs });
    }
    this.state.total = todo.length;
    for (const c of todo) {
      let frames = [];
      try {
        frames = (await this.read(fileOf(c.rel), momentsFor(c.duration))).map(([t, b]) => [t, Buffer.from(b).toString("base64")]);
      } catch {
        // Unreadable (damaged, or still being copied): no frames, so it matches nothing.
      }
      this.cache[c.rel] = { size: c.size, modified: c.modified, frames };
      this.state.done++;
      if (this.state.done % 10 === 0) await this.save().catch(() => {});
    }
    await this.save().catch(() => {});
    // Keep the cache to clips still there.
    const here = new Set(this.library.clips.map((c) => c.rel));
    for (const k of Object.keys(this.cache)) if (!here.has(k)) delete this.cache[k];
    const framesOf = (rel) => (this.cache[rel]?.frames ?? []).map(([t, b]) => [t, Buffer.from(b, "base64")]);
    const matched = pairs.filter(([a, b]) => {
      const fa = framesOf(a.rel);
      const fb = framesOf(b.rel);
      return fa.length && fb.length && samePictures(fa, fb);
    });
    this.state.sets = joinSets(matched.map(([a, b]) => [a.rel, b.rel]));
  }
}
