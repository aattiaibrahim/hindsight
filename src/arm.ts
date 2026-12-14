/** The bionic arm over a clip you point at (ArmMenu.tsx): where its buttons go, how it moves and how it's drawn. */

export type ArmKey = "explorer" | "share" | "spoiler" | "tags" | "keep" | "delete";
/** side: -1 left of the ring (x is the button's right edge), 1 right of it (its left edge), 0 above or below it (its middle) */
export type ArmSpot = { x: number; y: number; side: -1 | 0 | 1 };
export type ArmLayout = {
  /** Everything's size next to a 430-pixel-wide card */
  scale: number;
  cx: number;
  cy: number;
  ring: number;
  /** Room for each button's name: all of it, a short one, or only its icon */
  names: "full" | "short" | "none";
  /** Button height (and width, without names) */
  size: number;
  spots: ArmSpot[];
};

const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

/** Delete goes under the ring and Keep whole above it; the rest fill the sides, left then right. */
export function armLayout(w: number, h: number, keys: readonly ArmKey[]): ArmLayout {
  const scale = clamp(w / 430, 0.45, 1.15);
  const names = w >= 400 ? "full" : w >= 290 ? "short" : "none";
  const size = names === "full" ? 28 : names === "short" ? 24 : clamp(Math.round(w * 0.115), 20, 26);
  const ring = 31 * scale;
  const cx = w / 2;
  const rows = [h * (keys.includes("keep") ? 0.28 : 0.22), h * 0.66];
  const out = names === "none" ? w * 0.26 - size / 2 : ring + 16 * scale + 6;
  let n = 0;
  const spots = keys.map((k): ArmSpot => {
    if (k === "delete") return { x: cx, y: h - size / 2 - Math.max(3, h * 0.05), side: 0 };
    if (k === "keep") return { x: cx, y: size / 2 + Math.max(2, h * 0.03), side: 0 };
    const side = n % 2 ? 1 : -1;
    const y = rows[Math.min(1, n >> 1)];
    n++;
    return { x: cx + side * out, y, side };
  });
  return { scale, cx, cy: h * 0.46, ring, names, size, spots };
}

const wrap = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));
/** Moves in steps of this many seconds, so it's the same on a 60 Hz and a 480 Hz screen. */
export const ARM_STEP = 1 / 120;
const N = 26;

/** The head is on a spring; the hose behind it is a chain of points pulled along. */
export class Arm {
  x: number;
  y: number;
  angle = -1.2;
  lit = 0;
  root: { x: number; y: number };
  private s: number;
  private vx = 0;
  private vy = 0;
  private va = 0;
  private link = 10;
  private p: { x: number; y: number; px: number; py: number }[];

  constructor(x: number, y: number, scale: number) {
    this.x = x;
    this.y = y;
    this.root = { x, y };
    this.s = scale;
    this.p = Array.from({ length: N }, () => ({ x, y, px: x, py: y }));
  }

  /** One ARM_STEP towards a place and a direction to look in. */
  step(tx: number, ty: number, angle: number, t: number, lit: boolean) {
    const dt = ARM_STEP;
    const S = this.s;
    this.vx += ((tx - this.x) * 70 - this.vx * 12) * dt;
    this.vy += ((ty - this.y) * 70 - this.vy * 12) * dt;
    this.x += this.vx * dt;
    this.y += this.vy * dt;
    this.va += (wrap(angle - this.angle) * 150 - this.va * 15) * dt;
    this.angle += this.va * dt;
    this.lit += ((lit ? 1 : 0) - this.lit) * 0.1;
    const P = this.p;
    const reach = Math.hypot(this.x - this.root.x, this.y - this.root.y);
    this.link += (Math.max(reach * 1.16, 60 * S) / (N - 1) - this.link) * 0.08;
    for (let i = 1; i < N - 2; i++) {
      const q = P[i];
      const vx = (q.x - q.px) * 0.93;
      const vy = (q.y - q.py) * 0.93;
      q.px = q.x;
      q.py = q.y;
      q.x += vx + Math.sin(t * 1.3 + i * 0.45) * 0.012 * S;
      q.y += vy + (Math.cos(t * 1.1 + i * 0.4) * 0.016 + 0.006) * S;
    }
    const c = Math.cos(this.angle);
    const s = Math.sin(this.angle);
    const end = P[N - 1];
    const neck = P[N - 2];
    for (let k = 0; k < 14; k++) {
      P[0].x = this.root.x;
      P[0].y = this.root.y;
      end.x = this.x - c * 9 * S;
      end.y = this.y - s * 9 * S;
      neck.x = end.x - c * this.link;
      neck.y = end.y - s * this.link;
      for (let i = 0; i < N - 2; i++) this.pull(i, 1, this.link, false);
      // Doesn't fold sharply: points two and four apart stay about that far apart.
      for (let i = 0; i + 2 < N; i++) this.pull(i, 2, this.link * 1.88, true);
      for (let i = 0; i + 4 < N; i++) this.pull(i, 4, this.link * 3.3, true);
    }
  }

  /** Two points this far apart (or at least this far); the root and the neck stay put. */
  private pull(i: number, gap: number, want: number, atLeast: boolean) {
    const a = this.p[i];
    const b = this.p[i + gap];
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const l = Math.hypot(dx, dy) || 1e-4;
    if (atLeast && l >= want) return;
    const f = (l - want) / l;
    const moveA = i > 0 && i < N - 2;
    const moveB = i + gap < N - 2;
    if (moveA) {
      a.x += dx * f * (moveB ? 0.5 : 1);
      a.y += dy * f * (moveB ? 0.5 : 1);
    }
    if (moveB) {
      b.x -= dx * f * (moveA ? 0.5 : 1);
      b.y -= dy * f * (moveA ? 0.5 : 1);
    }
  }

  /** A smooth curve through the points. */
  private at(u: number): [number, number] {
    const P = this.p;
    const f = u * (N - 1);
    const i = Math.min(N - 2, Math.floor(f));
    const r = f - i;
    const q = [P[Math.max(0, i - 1)], P[i], P[i + 1], P[Math.min(N - 1, i + 2)]];
    const h = (a: number, b: number, c: number, d: number) => 0.5 * (2 * b + (c - a) * r + (2 * a - 5 * b + 4 * c - d) * r * r + (3 * b - a - 3 * c + d) * r * r * r);
    return [h(q[0].x, q[1].x, q[2].x, q[3].x), h(q[0].y, q[1].y, q[2].y, q[3].y)];
  }

  draw(g: CanvasRenderingContext2D) {
    const S = this.s;
    const M = 90;
    const q = Array.from({ length: M + 1 }, (_, i) => this.at(i / M));
    const width = (i: number) => (5.5 + (4.5 * i) / M) * S;
    g.save();
    g.lineCap = "round";
    for (const [colour, extra] of [["#071119", 2.4 * S], ["#22313b", 0]] as const) {
      g.strokeStyle = colour;
      for (let i = 0; i < M; i++) {
        g.lineWidth = width(i) + extra;
        g.beginPath();
        g.moveTo(q[i][0], q[i][1]);
        g.lineTo(q[i + 1][0], q[i + 1][1]);
        g.stroke();
      }
    }
    g.lineCap = "butt";
    for (let i = 1; i < M; i += 2) {
      const dx = q[i + 1][0] - q[i - 1][0];
      const dy = q[i + 1][1] - q[i - 1][1];
      const l = Math.hypot(dx, dy) || 1;
      const band = i % 12 === 1;
      const half = width(i) / 2 + (band ? 1.6 * S : 0);
      g.strokeStyle = band ? "#0a151d" : "#3c4f5b";
      g.lineWidth = (band ? 3 : 1.1) * S;
      g.beginPath();
      g.moveTo(q[i][0] - (dy / l) * half, q[i][1] + (dx / l) * half);
      g.lineTo(q[i][0] + (dy / l) * half, q[i][1] - (dx / l) * half);
      g.stroke();
    }
    g.translate(this.x, this.y);
    g.rotate(this.angle);
    g.scale(S, S);
    const shape = (colour: string, ...at: [number, number][]) => {
      g.fillStyle = colour;
      g.beginPath();
      at.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)));
      g.closePath();
      g.fill();
    };
    const dot = (colour: string, x: number, r: number) => {
      g.fillStyle = colour;
      g.beginPath();
      g.arc(x, 0, r, 0, 7);
      g.fill();
    };
    shape("#071119", [-13, -6], [-5, -10], [7, -9], [10, 0], [7, 9], [-5, 10], [-13, 6]);
    shape("#2b3b46", [-11, -4.5], [-4, -8], [5, -7], [8, 0], [5, 7], [-4, 8], [-11, 4.5]);
    shape("#50626e", [-8, -4], [-3, -6.5], [3, -6], [0, -2.5]);
    g.globalAlpha = 0.14 + 0.14 * this.lit;
    dot("#ff9a3c", 17, 11 + 4 * this.lit);
    g.globalAlpha = 1;
    // Its claw closes on what it looks at.
    const open = 2.2 * (1 - this.lit);
    for (const m of [-1, 1]) shape("#14212b", [3, m * 8.5], [12, m * (7 + open)], [19, m * (2.2 + open)], [14, m * (3 + open)], [6, m * 3]);
    dot("#ff9a3c", 15, 3 + this.lit);
    dot("#fff0cf", 15.5, 1.5 + 0.6 * this.lit);
    g.restore();
  }
}

/** The glass ring around the head. */
export function drawRing(g: CanvasRenderingContext2D, x: number, y: number, r: number, alpha: number, tilt: number) {
  if (alpha <= 0) return;
  g.save();
  g.globalAlpha = alpha;
  g.translate(x, y);
  g.rotate(tilt);
  g.beginPath();
  g.ellipse(0, 0, r * 1.06, r * 0.94, 0, 0, 7);
  g.fillStyle = "#ffffff14";
  g.fill();
  g.strokeStyle = "#e8f5ffd0";
  g.lineWidth = 1.6;
  g.stroke();
  g.beginPath();
  g.ellipse(0, 0, r * 1.06 - 3.5, r * 0.94 - 3.5, 0, 3.6, 4.7);
  g.strokeStyle = "#ffffff90";
  g.lineWidth = 1.2;
  g.stroke();
  g.restore();
}

/** The little three-part fan by each button. It spins faster on the one you point at. */
export function drawFan(g: CanvasRenderingContext2D, x: number, y: number, r: number, alpha: number, turn: number) {
  g.save();
  g.globalAlpha = alpha;
  g.translate(x, y);
  g.rotate(turn);
  g.fillStyle = "#08131c";
  for (let i = 0; i < 3; i++) {
    g.rotate((Math.PI * 2) / 3);
    g.beginPath();
    g.arc(r * 0.6, 0, r * 0.55, 0, 7);
    g.fill();
  }
  g.restore();
}
