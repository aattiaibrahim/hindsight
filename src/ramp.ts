/**
 * Speed ramps at the joins, as the app sees them: the same curve as the exported
 * video (src-tauri/src/ramp.rs), for the new length and the live preview.
 */
export type JoinStyle = "cut" | "subtle" | "medium" | "strong";

export const RAMPS: Record<Exclude<JoinStyle, "cut">, { peak: number; side: number; label: string }> = {
  subtle: { peak: 3, side: 0.5, label: "Speed ramp, subtle" },
  medium: { peak: 5, side: 0.75, label: "Speed ramp, medium" },
  strong: { peak: 8, side: 1, label: "Speed ramp, strong" },
};

export type Sides = { len: number; a: number; b: number; peak: number };

/** A piece's ramps: `a` at its start (after a join), `b` at its end (before one). */
export function sides(len: number, rampIn: boolean, rampOut: boolean, style: JoinStyle): Sides {
  if (style === "cut") return { len, a: 0, b: 0, peak: 1 };
  const s = RAMPS[style];
  const limit = (len * 0.9) / (rampIn && rampOut ? 2 : 1);
  const each = (on: boolean) => {
    const r = on ? Math.min(s.side, limit) : 0;
    return r < 0.15 ? 0 : r;
  };
  return { len, a: each(rampIn), b: each(rampOut), peak: s.peak };
}

/** How long the piece plays, ramps included. */
export function outLen({ len, a, b, peak }: Sides) {
  const k = 1 - 1 / peak;
  return len - (a + b) * (k / 2);
}

/** Pieces of these lengths joined with this style: the clip's new length. */
export function joinedLen(lens: number[], style: JoinStyle) {
  return lens.reduce((n, l, i) => n + outLen(sides(l, i > 0, i < lens.length - 1, style)), 0);
}

/** The speed at `t` seconds into a piece (1 away from its ramps). */
export function speedAt(t: number, { len, a, b, peak }: Sides) {
  const k = 1 - 1 / peak;
  let slow = 1;
  if (a > 0 && t < a) slow = 1 - k * (0.5 + Math.cos((Math.PI * t) / a) / 2);
  else if (b > 0 && t > len - b) slow = 1 - k * (0.5 - Math.cos((Math.PI * (t - (len - b))) / b) / 2);
  return 1 / Math.max(slow, 1 / peak);
}

/**
 * A part sped through instead of cut out (src-tauri/src/ramp.rs Through): speeds up
 * smoothly, runs at its top speed, slows back down. Null when it's too short to bother
 * or not faster than normal (it plays normally).
 */
export type Through = { len: number; s: number; peak: number };
/** The speeds a part can be sped through at. */
export const SPEEDS = [2, 4, 8, 16];
/** The speed a part gets until you pick one: longer parts go faster. */
export function autoSpeed(len: number) {
  return len < 8 ? 2 : len < 20 ? 4 : len < 60 ? 8 : 16;
}

function throughOut(len: number, s: number, peak: number, t: number) {
  const k = 1 - 1 / peak;
  const up = s * (1 - k / 2);
  if (t < s) {
    const u = t / s;
    return s * (u - k * (u / 2 - Math.sin(Math.PI * u) / (2 * Math.PI)));
  }
  if (t < len - s) return up + (t - s) / peak;
  const w = (t - (len - s)) / s;
  return up + (len - 2 * s) / peak + s * (w - k * (w / 2 + Math.sin(Math.PI * w) / (2 * Math.PI)));
}

export function through(len: number, speed: number): Through | null {
  if (len < 1 || !(speed > 1)) return null;
  return { len, s: Math.min(0.6, len * 0.2), peak: Math.min(speed, 16) };
}

export function throughLen(t: Through) {
  return throughOut(t.len, t.s, t.peak, t.len);
}

/** The speed at `t` seconds into a sped-through part. */
export function throughSpeedAt(t: number, { len, s, peak }: Through) {
  const k = 1 - 1 / peak;
  let slow = 1 / peak;
  if (t < s) slow = 1 - (k * (1 - Math.cos((Math.PI * t) / s))) / 2;
  else if (t > len - s) slow = 1 - (k * (1 + Math.cos((Math.PI * (t - (len - s))) / s))) / 2;
  return 1 / Math.max(slow, 1 / peak);
}

/** Kept parts (some sped through) joined, with ramps at the joins between two normal parts.
 *  `fast`: a sped-through part's top speed, 0 for a normal one. */
export function segmentsLen(segs: { s: number; e: number; fast: number }[], style: JoinStyle) {
  return segs.reduce((n, g, i) => {
    const len = g.e - g.s;
    const t = through(len, g.fast);
    if (t) return n + throughLen(t);
    if (style === "cut") return n + len;
    const rin = i > 0 && !segs[i - 1].fast;
    const rout = i + 1 < segs.length && !segs[i + 1].fast;
    return n + outLen(sides(len, rin, rout, style));
  }, 0);
}

/** Where in a sped-through part (source seconds) it is `o` seconds after it started playing. */
export function throughSourceAt(o: number, th: Through) {
  let lo = 0;
  let hi = th.len;
  for (let i = 0; i < 40; i++) {
    const mid = (lo + hi) / 2;
    if (throughOut(th.len, th.s, th.peak, mid) < o) lo = mid;
    else hi = mid;
  }
  return lo;
}

/** How far into a sped-through part's playing time source second `t` is. */
export function throughOutAt(t: number, th: Through) {
  return throughOut(th.len, th.s, th.peak, t);
}
