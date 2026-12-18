import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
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
}

/** The name of the clip this one continues ("" when none): its title, else its file name. */
export function continuesOf(path: string): string {
  const prev = byClip[tagKey(path)];
  if (!prev) return "";
  return titleOf(prev) || prev.replace(/\.[^.]+$/, "");
}

export function useContinues() {
  start();
  useSyncExternalStore(subscribe, () => version);
  return continuesOf;
}
