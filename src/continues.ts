import { useMemo, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, ClipFile } from "./api";
import { follows } from "./combineClips";
import { tagKey } from "./tags";
import { titleOf } from "./titles";

/**
 * Which clip each clip continues (no_repeat.rs): saving again soon after a clip only keeps
 * what's new, and the new clip's card says "Continues …". Keyed by file name in lower
 * case, like tags and titles, so it stays through moves and NAS copies.
 */
let byClip: Record<string, string> = {};
let version = 0;
let started = false;
const listeners = new Set<() => void>();
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

function refresh() {
  api
    .clipContinues()
    .then((m) => {
      byClip = m ?? {};
      version++;
      listeners.forEach((l) => l());
    })
    .catch(() => {});
}

function start() {
  if (started) return;
  started = true;
  refresh();
  void listen("clip-saved", refresh);
  void listen("auto-clips-changed", refresh);
  // Combined ones: what continued them continues the new clip.
  void listen("clips-changed", refresh);
}

/** The name of the clip this one continues ("" when none): its title, else its file name. */
export function continuesOf(path: string): string {
  const prev = byClip[tagKey(path)];
  if (!prev) return "";
  return titleOf(prev) || prev.replace(/\.[^.]+$/, "");
}

/** Clip path → the clip it continues, for those still in the library. */
export function useFollows(clips: ClipFile[] | null): Map<string, ClipFile> {
  start();
  const v = useSyncExternalStore(subscribe, () => version);
  return useMemo(() => {
    void v;
    return follows(clips ?? [], byClip);
  }, [clips, v]);
}

export function useContinues() {
  start();
  useSyncExternalStore(subscribe, () => version);
  return continuesOf;
}
