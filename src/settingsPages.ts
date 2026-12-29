/**
 * Where everything in Settings lives: six tabs along the top, and pages that open from a
 * row in one of them (with a way back). The last one you were on is remembered.
 */
export const TABS = [
  ["recording", "Recording"],
  ["sound", "Sound"],
  ["storage", "Storage"],
  ["connections", "Connections"],
  ["look", "Look"],
  ["app", "App"],
] as const;
export type TabId = (typeof TABS)[number][0];

export const PAGES = {
  auto: { title: "Auto clips", in: "recording" },
  area: { title: "Camera and recording area", in: "recording" },
  nas: { title: "NAS", in: "storage" },
  import: { title: "Clips from other apps", in: "storage" },
  share: { title: "Share links", in: "connections" },
  discord: { title: "Discord", in: "connections" },
  stream: { title: "Live streaming", in: "connections" },
  stats: { title: "Match stats", in: "connections" },
  streamers: { title: "Streamers in my matches", in: "connections" },
  deck: { title: "Stream Deck", in: "connections" },
  about: { title: "Help and about", in: "app" },
} as const satisfies Record<string, { title: string; in: TabId }>;
export type PageId = keyof typeof PAGES;
export type Place = TabId | PageId;

/** The sections there were before 0.1.227, so a remembered one still opens somewhere sensible. */
const BEFORE: Record<string, Place> = {
  general: "recording",
  audio: "sound",
  library: "storage",
  sharing: "share",
  appearance: "look",
  integrations: "deck",
  advanced: "app",
};

const KEY = "rewind.settingsTab";
const CHANGED = "hindsight:settings-place";

const has = (o: object, k: string) => Object.prototype.hasOwnProperty.call(o, k);
export const isPage = (p: Place): p is PageId => has(PAGES, p);

/** A remembered name as a place: today's, an older one's new home, or the first tab. */
export function placeFrom(name: string | null | undefined): Place {
  if (!name) return "recording";
  if (has(BEFORE, name)) return BEFORE[name];
  return TABS.some(([id]) => id === name) || has(PAGES, name) ? (name as Place) : "recording";
}

export function lastPlace(): Place {
  try {
    return placeFrom(localStorage.getItem(KEY));
  } catch {
    return "recording";
  }
}

export function rememberPlace(p: Place) {
  try {
    localStorage.setItem(KEY, p);
  } catch {
    /* private mode: just don't remember */
  }
}

/** From anywhere in the app: Settings is at this place, now if it's open, or when it opens. */
export function settingsGoTo(p: Place) {
  rememberPlace(p);
  window.dispatchEvent(new CustomEvent<Place>(CHANGED, { detail: p }));
}

export function onSettingsGoTo(f: (p: Place) => void): () => void {
  const on = (e: Event) => f((e as CustomEvent<Place>).detail);
  window.addEventListener(CHANGED, on);
  return () => window.removeEventListener(CHANGED, on);
}

/**
 * Open Settings at `p` and make the setting whose label says `label` glow (What's new's
 * "Show me"). A setting folded away under "more options" is unfolded first.
 */
export function settingsShowSetting(p: Place, label: string) {
  settingsGoTo(p);
  window.dispatchEvent(new CustomEvent("hindsight-go", { detail: "settings" }));
  const started = Date.now();
  const look = () => {
    const rows = Array.from(document.querySelectorAll<HTMLElement>(".settings-grid section.group:not([hidden]) .setting, .settings-grid section.group:not([hidden]) .page-row"));
    const row = rows.find((r) => r.textContent?.includes(label));
    if (!row) {
      if (Date.now() - started < 2000) window.setTimeout(look, 80);
      return;
    }
    const folded = row.closest<HTMLElement>(".more-options-body[hidden]");
    if (folded) {
      folded.parentElement?.querySelector<HTMLButtonElement>(".more-options-btn")?.click();
      window.setTimeout(look, 80);
      return;
    }
    row.scrollIntoView({ block: "center", behavior: "smooth" });
    row.classList.remove("glow");
    void row.offsetWidth;
    row.classList.add("glow");
    window.setTimeout(() => row.classList.remove("glow"), 2600);
  };
  window.setTimeout(look, 60);
}
