/** Only these settings can be proposed by the local model. Never execute model output. */
export type MontagePromptPlan = {
  transition?: "cut" | "fade" | "crossfade" | "ramp";
  songVolumeDb?: number;
  clipVolumeDb?: number;
  explanation: string;
};

/** Validate untrusted AI output before showing it or applying it to the editor. */
export function validateMontagePromptPlan(value: unknown): MontagePromptPlan | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  const allowed = new Set(["transition", "songVolumeDb", "clipVolumeDb", "explanation"]);
  if (Object.keys(record).some((key) => !allowed.has(key))) return null;
  if (typeof record.explanation !== "string" || record.explanation.trim().length === 0 || record.explanation.length > 500) return null;
  const result: MontagePromptPlan = { explanation: record.explanation.trim() };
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
  if (result.transition === undefined && result.songVolumeDb === undefined && result.clipVolumeDb === undefined) return null;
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
