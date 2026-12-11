import { useSyncExternalStore } from "react";
import { tagKey } from "./tags";

/**
 * Clip titles ("reigning hell"): from Settings (`clipTitles`), keyed by the clip's file
 * name in lower case like tags, so they stay through moves, renames and NAS copies. The
 * file itself is never changed. App keeps this in step with Settings and does the saving.
 */
let byClip: Record<string, string> = {};
let version = 0;
const listeners = new Set<() => void>();
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export function setTitleState(clipTitles: Record<string, string> | undefined) {
  const t = clipTitles ?? {};
  if (t === byClip) return;
  byClip = t;
  version++;
  listeners.forEach((l) => l());
}

/** A clip's title, or "" when it has none. */
export const titleOf = (path: string): string => byClip[tagKey(path)] ?? "";

export function useTitles() {
  useSyncExternalStore(subscribe, () => version);
  return { of: titleOf, version };
}

/** Saving, done by App (it owns Settings). "" takes the title off. */
let save: ((path: string, title: string) => void) | null = null;
export const setTitleSaver = (f: (path: string, title: string) => void) => {
  save = f;
};
export const saveTitle = (path: string, title: string) => save?.(path, title);
