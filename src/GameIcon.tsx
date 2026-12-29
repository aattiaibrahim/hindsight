import { listen } from "@tauri-apps/api/event";
import { useEffect, useState, useSyncExternalStore } from "react";
import { api } from "./api";
import { Monitor } from "lucide-react";
import { Icon } from "./icons";

// One listener for every logo on screen (each clip card has one), and the ones already
// looked up, so a card drawn again has its logo at once.
let version = 0;
let known = new Map<string, string | null>();
const listeners = new Set<() => void>();
let started = false;
function subscribe(l: () => void) {
  if (!started) {
    started = true;
    // A logo picked (or reset) anywhere: show the new one.
    void listen("icons-changed", () => {
      version++;
      known = new Map();
      listeners.forEach((f) => f());
    });
  }
  listeners.add(l);
  return () => void listeners.delete(l);
}

/**
 * A game's logo: its own program icon when the game is installed or has been
 * played (or one you picked), else a plain gamepad on grey. "Desktop" (everything
 * that isn't a game) gets a screen instead, unless you picked a logo for it.
 */
export function GameIcon({ name, size = 18 }: { name: string; size?: number }) {
  const v = useSyncExternalStore(subscribe, () => version);
  const [, redraw] = useState(0);
  useEffect(() => {
    if (!name || name === "All" || known.has(name)) return;
    let alive = true;
    api.gameIcon(name).then((s) => {
      if (v === version) known.set(name, s ? `${s}${s.includes("?") ? "&" : "?"}v=${v}` : null);
      if (alive) redraw((n) => n + 1);
    });
    return () => {
      alive = false;
    };
  }, [name, v]);
  const src = known.get(name);
  if (src) return <img className="game-icon" src={src} alt="" width={size} height={size} style={{ width: size, height: size }} />;
  if (name.toLowerCase().replace(/[^a-z0-9]/g, "") === "desktop")
    return (
      <span className="game-icon none desktop" aria-hidden="true" style={{ width: size, height: size }}>
        <Monitor size={Math.round(size * 0.7)} strokeWidth={2} />
      </span>
    );
  return (
    <span className="game-icon none" aria-hidden="true" style={{ width: size, height: size }}>
      <Icon name="game" size={Math.round(size * 0.68)} strokeWidth={2} />
    </span>
  );
}
