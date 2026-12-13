// The checks that read whole clips (damage, trims, the same clip under another name).
// They run by themselves only while nobody uses the PC, or when you press the button:
// this follows how far they are and starts the two the app has to ask for.
import { useSyncExternalStore } from "react";
import { api, ChecksState } from "./api";

let state: ChecksState | null = null;
let timer = 0;
const subs = new Set<() => void>();
const drivers = new Set<(s: ChecksState) => void>();

/** You asked for a check that isn't done yet. */
export const asked = (s: ChecksState | null) => !!s && (s.health || s.trims || s.alike);

/** Not everything there is to read has been read. */
export const unfinished = (at: [number, number] | null) => !!at && at[0] < at[1];

async function look() {
  window.clearTimeout(timer);
  try {
    const next = await api.checksState();
    // The same as before: nothing to draw again.
    if (JSON.stringify(next) !== JSON.stringify(state)) {
      state = next;
      subs.forEach((f) => f());
    }
    drivers.forEach((f) => f(next));
  } catch {
    /* asked again below */
  }
  window.clearTimeout(timer);
  timer = window.setTimeout(look, asked(state) ? 2_000 : subs.size ? 10_000 : 60_000);
}

/** Told the state every time it's looked at (App, for as long as it's open). */
export function driveChecks(f: (s: ChecksState) => void) {
  drivers.add(f);
  if (drivers.size === 1) timer = window.setTimeout(look, 60_000);
  return () => {
    drivers.delete(f);
    if (!drivers.size) window.clearTimeout(timer);
  };
}

export function useChecks() {
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      if (subs.size === 1) look();
      return () => subs.delete(f);
    },
    () => state,
  );
}

export const startChecks = () => api.startChecks().then(look);
export const stopChecks = () => api.stopChecks().then(look);

/** Clips read and to read, over all the checks you asked for; null before any is known. */
export function checksTotal(s: ChecksState): [number, number] | null {
  const parts: [number, number][] = [];
  const h = s.healthAt;
  if (h.started && (s.health || h.checked < h.total)) parts.push([h.checked, h.total]);
  if (s.trimsAt) parts.push(s.trimsAt);
  if (s.alikeAt) parts.push(s.alikeAt);
  const sum = parts.reduce<[number, number]>((a, b) => [a[0] + b[0], a[1] + b[1]], [0, 0]);
  return sum[1] > 0 ? sum : null;
}
