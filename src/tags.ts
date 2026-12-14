import { useSyncExternalStore } from "react";
import type { Tag } from "./api";

/**
 * Tags on clips ("Aim", "Good shot"…): from Settings (`tags`, `clipTags`), keyed by the
 * clip's file name in lower case like spoiler marks, so they stay through moves and NAS
 * copies. App keeps this in step with Settings and does the saving; cards, the filter
 * bar and Studio read from here, and open the one tag menu (TagMenu) from anywhere.
 */
export const tagKey = (path: string) => (path.split(/[\\/]/).pop() ?? path).toLowerCase();

/** The colours a new tag can have (readable as a dot on any picture). */
export const TAG_COLORS = ["#e24b4a", "#1d9e75", "#ef9f27", "#7f77dd", "#2f86e6", "#d4537e", "#5dcaa5", "#888780"];

let defs: Tag[] = [];
let byClip: Record<string, string[]> = {};
let menu: { paths: string[]; x: number; y: number } | null = null;
let version = 0;
const listeners = new Set<() => void>();
const changed = () => {
  version++;
  listeners.forEach((l) => l());
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export function setTagState(tags: Tag[] | undefined, clipTags: Record<string, string[]> | undefined) {
  const t = tags ?? [];
  const c = clipTags ?? {};
  if (t === defs && c === byClip) return;
  defs = t;
  byClip = c;
  changed();
}

/** A clip's tags, in your tags' order (ones since deleted are left out). */
export function tagsOf(path: string): Tag[] {
  const ids = byClip[tagKey(path)];
  return ids?.length ? defs.filter((t) => ids.includes(t.id)) : [];
}

export const tagIdsOf = (path: string): string[] => byClip[tagKey(path)] ?? [];

/** How many clips have this tag. */
export const tagCount = (id: string): number => Object.values(byClip).filter((ids) => ids.includes(id)).length;

export function useTags() {
  useSyncExternalStore(subscribe, () => version);
  return { defs, of: tagsOf, version };
}

/** Saving, done by App (it owns Settings). */
type Actions = {
  /** Put a tag on these clips (on) or take it off */
  toggle: (paths: string[], id: string, on: boolean) => void;
  /** A new tag, put on these clips straight away */
  create: (name: string, color: string, paths: string[]) => void;
  /** Delete a tag (and take it off every clip) */
  remove: (id: string) => void;
};
let actions: Actions | null = null;
export const setTagActions = (a: Actions) => {
  actions = a;
};
export const tagActions = () => actions;

/** Open the tag menu for these clips, at the mouse (or under the element clicked). */
export function openTagMenu(paths: string[], at: { x: number; y: number }) {
  if (!paths.length) return;
  menu = { paths, x: at.x, y: at.y };
  changed();
}
export function closeTagMenu() {
  if (!menu) return;
  menu = null;
  changed();
}
export function useTagMenu() {
  useSyncExternalStore(subscribe, () => version);
  return menu;
}

/** Where to open the menu for a click: at the mouse, or under the element for a key press. */
export function menuPoint(e: React.MouseEvent | React.KeyboardEvent): { x: number; y: number } {
  if ("clientX" in e && (e.clientX || e.clientY)) return { x: e.clientX, y: e.clientY };
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  return { x: r.left, y: r.bottom + 4 };
}
