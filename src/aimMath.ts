/** Aim sensitivity between games: the same mouse movement turns you as far in each. */

type Scope = {
  /** What the setting is for, as shown. */
  label: string;
  /** The setting where small movements at the crosshair feel as they do unscoped. */
  same: number;
  digits: number;
  max?: number;
};

export type SensGame = {
  name: string;
  /** In the game's clips folder's name, lower case: for its logo. */
  folder: string;
  /** Degrees turned per mouse count at sensitivity 1. */
  yaw: number;
  digits: number;
  max?: number;
  unit?: string;
  /** None: its scopes' numbers couldn't be confirmed. */
  scopes?: Scope[];
};

// Checked 2027-01-01 against several converters that agree; Siege's scopes are Ubisoft's own, CS2's
// is for the AWP's first zoom ((tan 20° / tan 45°) / (40 / 90)), Overwatch's are at 103 FOV.
export const SENS_GAMES: SensGame[] = [
  { name: "VALORANT", folder: "valorant", yaw: 0.07, digits: 3, scopes: [{ label: "Scoped and ADS", same: 1, digits: 2 }] },
  { name: "Counter-Strike 2", folder: "counter-strike", yaw: 0.022, digits: 2, scopes: [{ label: "Zoom multiplier", same: 0.8189, digits: 2 }] },
  { name: "Overwatch 2", folder: "overwatch", yaw: 0.0066, digits: 2, max: 100, scopes: [{ label: "Widowmaker, Ana", same: 37.89, digits: 2, max: 100 }, { label: "Ashe", same: 51.47, digits: 2, max: 100 }] },
  { name: "Rainbow Six Siege", folder: "siege", yaw: 0.00572958, digits: 0, max: 100, scopes: [{ label: "Every scope", same: 50, digits: 0, max: 100 }] },
  { name: "Apex Legends", folder: "apex", yaw: 0.022, digits: 2 },
  { name: "Call of Duty", folder: "call of duty", yaw: 0.0066, digits: 2 },
  { name: "Fortnite", folder: "fortnite", yaw: 0.005555, digits: 1, max: 100, unit: "%" },
  { name: "Deadlock", folder: "deadlock", yaw: 0.044, digits: 2 },
  { name: "Marvel Rivals", folder: "marvel rivals", yaw: 0.0175, digits: 2 },
];

/** What was typed, as a number above zero. "0,35" works too. */
export function typed(s: string): number | null {
  const n = Number(s.trim().replace(",", "."));
  return n > 0 && Number.isFinite(n) ? n : null;
}

/** The nearest number the game takes. `exact` is set when that's more than 2% off. */
export function fit(n: number, to: { digits: number; max?: number }): { value: string; exact?: string } {
  const near = Math.min(to.max ?? Infinity, Math.max(10 ** -to.digits, n));
  const value = near.toFixed(to.digits);
  return Math.abs(Number(value) / n - 1) > 0.02 ? { value, exact: String(Number(n.toPrecision(3))) } : { value };
}

export const sensIn = (to: SensGame, from: SensGame, sens: number) => fit((sens * from.yaw) / to.yaw, to);

/** `scoped`: your setting in `from`; as far from its neutral there as here. */
export const scopeIn = (to: Scope, from: SensGame, scoped: number | null) => fit(to.same * (from.scopes && scoped ? scoped / from.scopes[0].same : 1), to);

/** How far the mouse goes for a full turn, in cm. */
export const fullTurn = (from: SensGame, sens: number, dpi: number) => (360 / (from.yaw * sens * dpi)) * 2.54;
