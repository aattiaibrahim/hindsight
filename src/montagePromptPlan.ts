/** Only these settings can be proposed by the local model. Never execute model output. */
export type MontagePromptPlan = {
  /** Which clips: a game's (or All), how far back, how long, and in what order. */
  game?: string;
  when?: "today" | "week" | "month" | "all";
  lengthSec?: number;
  order?: "happened" | "bestLast";
  beatCuts?: "bar" | "2bar" | "off";
  transition?: "cut" | "fade" | "crossfade" | "ramp";
  songVolumeDb?: number;
  clipVolumeDb?: number;
  explanation: string;
};

/** Validate untrusted AI output before showing it or applying it to the editor. */
export const PLAN_LENGTHS = [30, 60, 120, 180, 300, 600];
/** True when the plan picks clips (so applying it builds a new montage). */
export const picksClips = (p: MontagePromptPlan) => p.game !== undefined || p.when !== undefined || p.lengthSec !== undefined || p.order !== undefined;

/** Validate untrusted AI output before showing it or applying it to the editor.
 *  `games`: the game names it may choose from (plus "All"). */
export function validateMontagePromptPlan(value: unknown, games: string[] = []): MontagePromptPlan | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  const allowed = new Set(["game", "when", "lengthSec", "order", "beatCuts", "transition", "songVolumeDb", "clipVolumeDb", "explanation"]);
  if (Object.keys(record).some((key) => !allowed.has(key))) return null;
  if (typeof record.explanation !== "string" || record.explanation.trim().length === 0 || record.explanation.length > 500) return null;
  const result: MontagePromptPlan = { explanation: record.explanation.trim() };
  const pick = <T extends string>(key: string, options: readonly T[]): T | undefined | null =>
    record[key] === undefined ? undefined : options.includes(record[key] as T) ? (record[key] as T) : null;
  const game = pick("game", [...games, "All"]);
  const when = pick("when", ["today", "week", "month", "all"] as const);
  const order = pick("order", ["happened", "bestLast"] as const);
  const beatCuts = pick("beatCuts", ["bar", "2bar", "off"] as const);
  if (game === null || when === null || order === null || beatCuts === null) return null;
  if (record.lengthSec !== undefined && !PLAN_LENGTHS.includes(record.lengthSec as number)) return null;
  if (game !== undefined) result.game = game;
  if (when !== undefined) result.when = when;
  if (record.lengthSec !== undefined) result.lengthSec = record.lengthSec as number;
  if (order !== undefined) result.order = order;
  if (beatCuts !== undefined) result.beatCuts = beatCuts;
  if (record.transition !== undefined) {
    if (record.transition !== "cut" && record.transition !== "fade" && record.transition !== "crossfade" && record.transition !== "ramp") return null;
    result.transition = record.transition;
  }
  if (record.songVolumeDb !== undefined) {
    if (typeof record.songVolumeDb !== "number" || !Number.isFinite(record.songVolumeDb) || record.songVolumeDb < -40 || record.songVolumeDb > 10) return null;
    result.songVolumeDb = record.songVolumeDb;
  }
  if (record.clipVolumeDb !== undefined) {
    if (typeof record.clipVolumeDb !== "number" || !Number.isFinite(record.clipVolumeDb) || record.clipVolumeDb < -60 || record.clipVolumeDb > 10) return null;
    result.clipVolumeDb = record.clipVolumeDb;
  }
  if (Object.keys(result).length === 1) return null; // only an explanation: nothing to do
  return result;
}

/** Repair one narrow, unambiguous request the small model often confuses. */
export function reconcileMusicRequest(plan: MontagePromptPlan, prompt: string, hasSong: boolean, songDb: number): MontagePromptPlan {
  const text = prompt.toLowerCase();
  if (!hasSong || /\b(?:not|never|don't|dont|without|except)\b/.test(text) || /\d/.test(text)) return plan;
  if (!/\b(?:music|song)\b/.test(text) || !/\b(?:quieter|lower|softer|reduce)\b/.test(text)) return plan;
  if (/\b(?:clips?\s+(?:audio|volume|sound)|gameplay|game audio)\b/.test(text)) return plan;
  const { clipVolumeDb: _ignored, ...safe } = plan;
  return { ...safe, songVolumeDb: Math.max(-40, Math.min(10, songDb - 6)) };
}
