import type { NasState, Status } from "./api";

/** The buffer in a word or two for the side menu. A problem says so; its details open with a click. */
export function bufferWord(s: Status | null): { text: string; look: "on" | "off" | "err" | "" } {
  if (!s) return { text: "Starting…", look: "" };
  if (!s.enabled) return { text: "Replay off", look: "off" };
  if (!s.running) return s.lastError ? { text: "Not recording: see why", look: "err" } : { text: "Starting…", look: "" };
  if (s.audioError) return { text: "Sound problem: see why", look: "err" };
  return { text: "Ready", look: "on" };
}

/** The NAS in a few words for the side menu, or null when there's nothing to say (it's up to date). */
export function nasWord(n: NasState | null): string | null {
  if (!n?.enabled) return null;
  if (n.connecting) return "Connecting to the NAS…";
  if (!n.reachable) return n.loginRejected ? "NAS password changed: sign in again" : "Can't reach the NAS";
  if (n.stopped) return "NAS sync stopped";
  const of = (done: number, all: number) => (all ? ` ${Math.min(done + 1, all)} of ${all}` : "…");
  if (n.copying && n.freeing && n.freeTotal > 0) return `Freeing up space${of(n.freeDone, n.freeTotal)}`;
  if (n.copying) return `${n.checking ? "Checking" : "Copying"}${of(n.doneFiles, n.totalFiles)}`;
  if (n.lastError) return "NAS problem: see why";
  if (n.pending) return n.paused ? `${n.pending} to copy later` : `${n.pending} waiting for NAS`;
  return null;
}
