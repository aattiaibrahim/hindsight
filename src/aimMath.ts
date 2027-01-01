/** Aim sensitivity between games: the same mouse movement turns you as far in each. */

type Scope = {
  /** What the setting is for, as shown. */
  label: string;
  /** The setting where small movements at the crosshair feel as they do unscoped. */
  same: number;
  /** About how far it zooms in: a scope takes after the nearest one in your game. */
  zoom: number;
  digits: number;
  max?: number;
};

export type SensGame = {
  name: string;
  /** In the game's clips folder's name, lower case: for its logo. */
  folder: string;
  /** Degrees turned per mouse count at sensitivity 1. */
  yaw: number;
  /** Its slider isn't even: degrees are yaw × sensitivity^power + base. */
  power?: number;
  base?: number;
  /** Its field of view changes its aim: `yaw` is for each 1 of it, and this is where it starts. */
  fov?: number;
  digits: number;
  max?: number;
  unit?: string;
  /** None: its scopes' numbers couldn't be confirmed. */
  scopes?: Scope[];
};

/** Siege's settings file scales its sliders; its sensitivities here are at this. */
export const SIEGE_MULTIPLIER = 0.02;
export const isSiege = (g: SensGame) => g.folder === "siege";
/** `g`, with Siege's own multiplier counted in. */
export const withMultiplier = (g: SensGame, multiplier: number): SensGame => (isSiege(g) ? { ...g, yaw: (g.yaw * multiplier) / SIEGE_MULTIPLIER } : g);

export const withFov = (g: SensGame, fov = g.fov): SensGame => (g.fov && fov ? { ...g, yaw: g.yaw * fov } : g);

// Checked 2027-01-01 against several converters that agree; Siege's scopes are Ubisoft's own.
// Each game after Marvel Rivals gave the same number in at least two converters (Halo's are 1% apart).
// CS2's scope is for the AWP's first zoom ((tan 20° / tan 45°) / (40 / 90)), Overwatch's are at 103 FOV.
export const SENS_GAMES: SensGame[] = [
  { name: "VALORANT", folder: "valorant", yaw: 0.07, digits: 3, scopes: [{ label: "Scoped and ADS", same: 1, zoom: 2.5, digits: 2 }] },
  { name: "Counter-Strike 2", folder: "counter-strike", yaw: 0.022, digits: 2, scopes: [{ label: "Zoom multiplier", same: 0.8189, zoom: 2.7, digits: 2 }] },
  { name: "Overwatch 2", folder: "overwatch", yaw: 0.0066, digits: 2, max: 100, scopes: [{ label: "Widowmaker, Ana", same: 37.89, zoom: 2.6, digits: 2, max: 100 }, { label: "Ashe", same: 51.47, zoom: 1.9, digits: 2, max: 100 }] },
  { name: "Rainbow Six Siege", folder: "siege", yaw: 0.00572958, digits: 0, max: 100, scopes: [1, 1.5, 2, 2.5, 3, 4, 5, 8, 12].map((zoom) => ({ label: `${zoom}x`, same: 50, zoom, digits: 0 })) },
  { name: "Apex Legends", folder: "apex", yaw: 0.022, digits: 2 },
  { name: "Call of Duty", folder: "call of duty", yaw: 0.0066, digits: 2 },
  { name: "Fortnite", folder: "fortnite", yaw: 0.005555, digits: 1, max: 100, unit: "%" },
  { name: "Deadlock", folder: "deadlock", yaw: 0.044, digits: 2 },
  { name: "Marvel Rivals", folder: "marvel rivals", yaw: 0.0175, digits: 2 },
  { name: "Battlefield 6", folder: "battlefield 6", yaw: 0.00173623, base: 0.00231498, digits: 0, max: 100 },
  { name: "Destiny 2", folder: "destiny 2", yaw: 0.0066, digits: 0, max: 100 },
  { name: "Marathon", folder: "marathon", yaw: 0.0033, digits: 0, max: 100 },
  { name: "Escape from Tarkov", folder: "tarkov", yaw: 0.125, digits: 2 },
  { name: "Hunt: Showdown 1896", folder: "hunt", yaw: 0.042972, digits: 2 },
  { name: "Rust", folder: "rust", yaw: 0.0015, fov: 90, digits: 2 },
  { name: "Warhammer 40,000: Space Marine 2", folder: "space marine", yaw: 0.000835285, power: 2, fov: 1, digits: 1, max: 20 },
  { name: "The Finals", folder: "finals", yaw: 0.001, digits: 1 },
  { name: "ARC Raiders", folder: "arc raiders", yaw: 0.00136101, digits: 2 },
  { name: "Delta Force", folder: "delta force", yaw: 0.01, digits: 2 },
  { name: "Halo Infinite", folder: "halo infinite", yaw: 0.0225, digits: 1 },
  { name: "Team Fortress 2", folder: "team fortress", yaw: 0.022, digits: 2 },
];

/** What was typed, as a number above zero. "0,35" works too. */
export function typed(s: string): number | null {
  const n = Number(s.trim().replace(",", "."));
  return n > 0 && Number.isFinite(n) ? n : null;
}

/** The nearest number the game takes. `exact` is set when that's more than 2% off. */
export function fit(n: number, to: { digits: number; max?: number }): { value: string; exact?: string } {
  n = Math.max(0, n);
  const near = Math.min(to.max ?? Infinity, Math.max(10 ** -to.digits, n));
  const value = near.toFixed(to.digits);
  return Math.abs(Number(value) / n - 1) > 0.02 ? { value, exact: String(Number(n.toPrecision(3))) } : { value };
}

/** Degrees turned per mouse count at this sensitivity. */
const turn = (g: SensGame, sens: number) => g.yaw * sens ** (g.power ?? 1) + (g.base ?? 0);
export const sensIn = (to: SensGame, from: SensGame, sens: number) => fit((Math.max(0, turn(from, sens) - (to.base ?? 0)) / to.yaw) ** (1 / (to.power ?? 1)), to);

/** `scoped`: your settings in `from`, one per scope; as far from neutral there as here. */
export function scopeIn(to: Scope, from: SensGame, scoped: (number | null)[]) {
  const off = (s: Scope) => Math.abs(Math.log(s.zoom / to.zoom));
  const near = [...(from.scopes ?? [])].sort((a, b) => off(a) - off(b))[0];
  const mine = near && scoped[from.scopes!.indexOf(near)];
  return fit(to.same * (mine ? mine / near.same : 1), to);
}

/** How far the mouse goes for a full turn, in cm. */
export const fullTurn = (from: SensGame, sens: number, dpi: number) => (360 / (turn(from, sens) * dpi)) * 2.54;
