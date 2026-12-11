import { Select } from "./Select";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { RecordingArea } from "./RecordingArea";
import { CameraSettings } from "./CameraSettings";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon, IconName } from "./icons";
import { moving } from "./activity";
import { StreamerSettings } from "./Streamers";
import { Accent, api, bufferEstimateMb, CLIP_SIZES, clipSizeOf, DOWNLOAD_PAGE, errText, estimateMbps, fmtDb, fmtReplayLength, GpuEncoders, Monitor, monitorLabel, Settings, Theme } from "./api";
import { ConfirmDialog } from "./ConfirmUpdate";
import { LibrarySettings } from "./LibrarySettings";
import { SharingSettings } from "./Share";
import { Slider } from "./Slider";
import { useUpdate } from "./hooks";
import { useSmoothPct } from "./smoothPct";
import { SlidingPill } from "./SlidingPill";
import { About } from "./About";
import { FileNameSetting } from "./FileNameSetting";
import { StreamSetup } from "./Live";

function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <input type="checkbox" className="switch" aria-label={label} checked={checked} onChange={(e) => onChange(e.target.checked)} />
  );
}

/** Keys that work as a hotkey on their own. */
const BARE_KEY = /^(F\d+|Home|End|Insert|PageUp|PageDown|Pause|ScrollLock|PrintScreen)$/;

/** The hotkey pressed, null while only modifiers are down, or "refused": a key you type
 *  with, pressed on its own. */
function hotkeyFrom(e: React.KeyboardEvent): string | null {
  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return null;
  let key = e.code;
  if (key.startsWith("Key")) key = key.slice(3);
  else if (key.startsWith("Digit")) key = key.slice(5);
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
  // A bare letter would fire while typing; require a modifier unless it's a key you
  // don't type with: an F-key, or one of the navigation keys above the arrows (Home is a
  // common clip key). Not Delete or Backspace: you'd lose them everywhere else.
  if (!mods.length && !BARE_KEY.test(key)) return "refused";
  return [...mods, key].join("+");
}

const FPS_CHOICES: [number, string][] = [
  [30, "Smaller files"],
  [60, "Recommended"],
  [120, "Very smooth"],
  [144, "Smoothest"],
];

/** The clip frame rate as four choices, each with roughly how big a minute of clip gets
 *  at your quality, and what a high one costs. */
function FrameRate({ s, onPick }: { s: Settings; onPick: (fps: number) => void }) {
  const perMin = (fps: number) => {
    const mb = (estimateMbps({ ...s, fps }) * 60) / 8;
    return mb >= 1000 ? `~${(mb / 1000).toFixed(1)} GB/min` : `~${Math.round(mb / 10) * 10} MB/min`;
  };
  const ratio = (fps: number) => (Math.pow(fps / 60, 0.75)).toFixed(1).replace(/\.0$/, "");
  return (
    <div className="setting fps-setting">
      <span>
        Frame rate
        <small>How many pictures a second your clips record. This isn't your game's frame rate: your game keeps running at its own.</small>
      </span>
      <div className="fps-cards" role="radiogroup" aria-label="Frame rate">
        {FPS_CHOICES.map(([fps, what]) => (
          <button key={fps} type="button" role="radio" aria-checked={s.fps === fps} className={`fps-card${s.fps === fps ? " on" : ""}`} onClick={() => onPick(fps)}>
            <b>{fps} fps</b>
            <span>{what}</span>
            <span className="fps-size">{perMin(fps)}</span>
          </button>
        ))}
      </div>
      {s.fps > 60 && (
        <small className="fps-note">
          About {ratio(s.fps)}× the file size of 60 fps, and more work for your graphics card, which can cost your game a few frames. Most video players,
          YouTube and Discord show 60 at most, so it's only worth it if you'll watch or edit clips at {s.fps}.
        </small>
      )}
      {!FPS_CHOICES.some(([f]) => f === s.fps) && <small className="fps-note">Set to {s.fps} fps. Pick one above to change it.</small>}
    </div>
  );
}

const REPLAY_CHOICES = [15, 30, 60, 120, 180, 300, 600, 1200];
/** What Hindsight can keep: 5 seconds to 30 minutes. */
const REPLAY_MIN = 5;
const REPLAY_MAX = 1800;

/** The replay length: the usual choices, or Custom… with minutes and seconds (taken
 *  when you leave the boxes or press Enter, not on every keystroke). */
function ReplayLength({ value, onPick }: { value: number; onPick: (sec: number) => void }) {
  const [custom, setCustom] = useState(!REPLAY_CHOICES.includes(value));
  const [min, setMin] = useState(String(Math.floor(value / 60)));
  const [sec, setSec] = useState(String(value % 60));
  useEffect(() => {
    setMin(String(Math.floor(value / 60)));
    setSec(String(value % 60));
    if (!REPLAY_CHOICES.includes(value)) setCustom(true);
  }, [value]);
  const commit = () => {
    const total = (parseInt(min, 10) || 0) * 60 + (parseInt(sec, 10) || 0);
    const v = Math.min(REPLAY_MAX, Math.max(REPLAY_MIN, total));
    setMin(String(Math.floor(v / 60)));
    setSec(String(v % 60));
    if (v !== value) onPick(v);
  };
  const box = (label: string, v: string, setV: (v: string) => void, max: number) => (
    <input
      className="text-input replay-box"
      type="number"
      inputMode="numeric"
      min={0}
      max={max}
      aria-label={label}
      value={v}
      onChange={(e) => setV(e.target.value.replace(/\D/g, "").slice(0, 4))}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
    />
  );
  return (
    <div className="setting">
      <span>
        Replay length
        <small>How far back a saved clip reaches{custom ? `: ${fmtReplayLength(REPLAY_MIN)} to ${fmtReplayLength(REPLAY_MAX)}` : ""}</small>
      </span>
      <span className="replay-length">
        <Select
          className="select"
          aria-label="Replay length"
          value={custom ? "custom" : value}
          onChange={(e) => {
            if (e.target.value === "custom") return setCustom(true);
            setCustom(false);
            onPick(Number(e.target.value));
          }}
        >
          {REPLAY_CHOICES.map((v) => (
            <option key={v} value={v}>
              {v < 60 ? `${v} seconds` : `${v / 60} min`}
            </option>
          ))}
          <option value="custom">Custom…</option>
        </Select>
        {custom && (
          <span className="replay-custom">
            {box("Minutes", min, setMin, 30)} min {box("Seconds", sec, setSec, 59)} s
          </span>
        )}
      </span>
    </div>
  );
}

// Preview colours for each theme card (bg, panel, line), and an editor theme's own accent.
const THEMES: { id: Theme; label: string; c: [string, string, string]; accent?: string }[] = [
  { id: "tinted", label: "Tinted", c: ["#000000", "#1a1d21", "#2a2e33"] },
  { id: "midnight", label: "Midnight", c: ["#000000", "#181818", "#2a2a2a"] },
  { id: "graphite", label: "Graphite", c: ["#0e0e0e", "#1f1f1f", "#313131"] },
  { id: "oled", label: "True black", c: ["#000000", "#000000", "#2c2c2c"] },
  { id: "darkmodern", label: "Dark Modern", c: ["#181818", "#262626", "#3c3c3c"], accent: "#0078d4" },
  { id: "dracula", label: "Dracula", c: ["#191a21", "#2f3241", "#44475a"], accent: "#bd93f9" },
  { id: "onedark", label: "One Dark Pro", c: ["#21252b", "#2e333c", "#3e4451"], accent: "#61afef" },
  { id: "monokai", label: "Monokai", c: ["#1e1f1c", "#2f302a", "#49483e"], accent: "#a6e22e" },
  { id: "nord", label: "Nord", c: ["#2e3440", "#3b4252", "#4c566a"], accent: "#88c0d0" },
  { id: "tokyonight", label: "Tokyo Night", c: ["#16161e", "#1f2335", "#2f344d"], accent: "#7aa2f7" },
  { id: "catppuccin", label: "Catppuccin Mocha", c: ["#11111b", "#262637", "#45475a"], accent: "#cba6f7" },
  { id: "githubdark", label: "GitHub Dark", c: ["#010409", "#161b22", "#30363d"], accent: "#58a6ff" },
  { id: "solarized", label: "Solarized Dark", c: ["#00212b", "#073642", "#124d5c"], accent: "#268bd2" },
  { id: "gruvbox", label: "Gruvbox Dark", c: ["#1d2021", "#32302f", "#504945"], accent: "#fabd2f" },
];
const HINDSIGHT_THEMES = THEMES.filter((t) => !t.accent);
const EDITOR_THEMES = THEMES.filter((t) => t.accent);

const ACCENTS: { id: Accent; label: string; c: string }[] = [
  { id: "winblue", label: "Windows blue", c: "#4cc2ff" },
  { id: "system", label: "Follow Windows", c: "#4cc2ff" },
  { id: "cyan", label: "Ice", c: "#38d6ff" },
  { id: "rose", label: "Crimson", c: "#ff4d6d" },
  { id: "lime", label: "Volt", c: "#c6f432" },
  { id: "amber", label: "Ember", c: "#ff9a1f" },
  { id: "violet", label: "Violet", c: "#a78bfa" },
  { id: "emerald", label: "Emerald", c: "#2ee59d" },
  { id: "gold", label: "Gold", c: "#ffd23f" },
  { id: "pink", label: "Hot pink", c: "#ff5fc8" },
  { id: "teal", label: "Teal", c: "#20c9c0" },
  { id: "mono", label: "Mono", c: "#f2f4f7" },
  { id: "green", label: "NVIDIA green", c: "#76b900" },
];

const QUALITY_PRESETS: [string, number][] = [
  ["Small", 30],
  ["Balanced", 26],
  ["High", 22],
  ["Max", 18],
];

function HotkeyInput({
  value,
  label,
  onPick,
  problem,
  hint,
}: {
  value: string;
  label: string;
  /** What the hotkey is for, under its name */
  hint?: string;
  /** "" = no hotkey */
  onPick: (hk: string) => void;
  /** Why it can't be used (another app has it) */
  problem?: string | null;
}) {
  const [listening, setListening] = useState(false);
  const [refused, setRefused] = useState(false);
  const [clashes, setClashes] = useState<string[]>([]);
  const [test, setTest] = useState<{ key: string; state: "listening" | "works" | "caught" | "none" | "off" | "busy" | "error"; apps?: string[] } | null>(null);
  useEffect(() => {
    let live = true;
    setTest(null);
    if (!value) return setClashes([]);
    api.hotkeyClashes(value).then((c) => live && setClashes(c)).catch(() => live && setClashes([]));
    return () => {
      live = false;
    };
  }, [value]);
  const runTest = () => {
    const key = value;
    setTest({ key, state: "listening" });
    api
      .hotkeyTest(key)
      .then((r) => setTest((t) => (t?.key === key ? { key, state: r.result, apps: r.apps } : t)))
      .catch(() => setTest((t) => (t?.key === key ? { key, state: "error" } : t)));
  };
  const testLine = (() => {
    if (!test || test.key !== value || listening) return null;
    const k = test.key;
    switch (test.state) {
      case "listening":
        return <small className="hotkey-test">Press {k} now…</small>;
      case "works":
        return <small className="hotkey-test ok">✓ Works: Hindsight got {k}.</small>;
      case "caught":
        return (
          <small className="hotkey-test err-text">
            ✕ You pressed {k}, but another app caught it before Hindsight.
            {test.apps?.length ? ` Running now: ${test.apps.join(", ")}.` : ""}
          </small>
        );
      case "none":
        return <small className="hotkey-test">Didn't see {k} pressed within 10 seconds.</small>;
      case "off":
        return <small className="hotkey-test">This hotkey isn't on right now.</small>;
      case "busy":
        return <small className="hotkey-test">Another hotkey test is running. Try again in a few seconds.</small>;
      default:
        return <small className="hotkey-test err-text">Couldn't test it.</small>;
    }
  })();
  return (
    <div className="setting">
      <span>
        {label}
        {hint && <small>{hint}</small>}
        <small>{listening ? "Press the keys now… (Esc to cancel)" : value ? "Click, then press a combo" : "No hotkey: click to set one"}</small>
        {listening && refused && <small className="hotkey-refused">Add Ctrl, Alt or Shift: a letter alone would fire while you type.</small>}
        {problem && value && !listening &&<small className="err-text hotkey-problem">{problem}</small>}
        {!problem && value && !listening && clashes.map((c) => (
          <small key={c} className="hotkey-clash">⚠ {c}</small>
        ))}
        {!problem && value && !listening && !value.includes("+") && <small>{value} also keeps working in other apps.</small>}
        {!problem && testLine}
      </span>
      <span className="hotkey-field">
      {value && !listening && !problem && (
        <button className="btn small" onClick={runTest} disabled={test?.state === "listening"} title="Press your hotkey to check it reaches Hindsight">
          Test
        </button>
      )}
      {value && !listening && (
        <button className="btn small" onClick={() => onPick("")} title="Use no hotkey for this">
          No hotkey
        </button>
      )}
      <input
        className="text-input"
        aria-label={label}
        readOnly
        value={listening ? "…" : value || "None"}
        onFocus={() => {
          setListening(true);
          setRefused(false);
        }}
        onBlur={() => setListening(false)}
        onKeyDown={(e) => {
          e.preventDefault();
          if (e.key === "Escape") return (e.target as HTMLInputElement).blur();
          const hk = hotkeyFrom(e);
          setRefused(hk === "refused");
          if (hk && hk !== "refused") {
            onPick(hk);
            (e.target as HTMLInputElement).blur();
          }
        }}
      />
      </span>
    </div>
  );
}

/** Which hotkeys another app has taken, kept up to date as they're changed. */
function useHotkeyProblems() {
  const [p, setP] = useState<{ save: string | null; record: string | null; stream?: string | null; mark?: string | null }>({ save: null, record: null });
  useEffect(() => {
    const load = () => api.hotkeyProblems().then(setP).catch(() => {});
    load();
    const un = listen("hotkeys-changed", load);
    return () => {
      un.then((f) => f());
    };
  }, []);
  return p;
}

/** What each "Which monitor" choice does when screens change (checked every second). */
const MONITOR_MODE_HINT: Record<Settings["monitorMode"], string> = {
  primary:
    "Records whichever screen Windows calls the main display. After Win+P, or plugging a screen in or out, it moves to the new main display within about a second.",
  cursor: "Records the screen your mouse is on, switching within about a second when you move to another screen.",
  fixed:
    "Stays on the screen you pick below, whatever Win+P does. If that screen is unplugged it records the main display until it's back.",
};

/** Sections named for what you're doing (the ids stay the same, so saved and linked tabs
 *  still open), each with its icon on a coloured tile (the same colour in every theme). */
const TABS = [
  ["general", "Basics", "basics", "#6b7a90"],
  ["recording", "Capturing", "capture", "#d9534f"],
  ["audio", "Sound", "sound", "#e08e1a"],
  ["library", "Where clips go", "folder", "#2f86e6"],
  ["sharing", "Sharing", "share", "#2fa77d"],
  ["stream", "Stream", "live", "#f2542d"],
  ["streamers", "Streamers", "streamers", "#9146ff"],
  ["appearance", "Look", "look", "#a356cc"],
  ["integrations", "Stream Deck", "deck", "#d9568f"],
  ["advanced", "Advanced", "advanced", "#6b7a90"],
  ["about", "About", "about", "#6b7a90"],
] as const satisfies readonly (readonly [string, string, IconName, string])[];
type TabId = (typeof TABS)[number][0];

const norm = (t: string) => t.toLowerCase().replace(/\s+/g, " ");

/**
 * Search: every section shows, and inside each only the settings whose words match
 * (a section whose title matches shows whole). Marks what to hide with data-miss, so
 * it works the same for the settings other files draw. Returns how many settings match.
 */
function markMatches(grid: HTMLElement, query: string): number {
  const q = norm(query.trim());
  let hits = 0;
  grid.querySelectorAll("[data-miss]").forEach((el) => el.removeAttribute("data-miss"));
  if (!q) return 0;
  const has = (el: Element) => norm(`${el.textContent ?? ""} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("title") ?? ""}`).includes(q);
  for (const section of Array.from(grid.children)) {
    const title = section.querySelector("h2");
    if (title && has(title)) {
      hits += Math.max(1, section.querySelectorAll(".setting").length);
      continue;
    }
    let any = false;
    for (const part of Array.from(section.children)) {
      if (part === title || part.contains(title)) continue;
      const settings = part.matches(".setting") ? [part] : Array.from(part.querySelectorAll(".setting"));
      const matching = settings.filter(has);
      if (matching.length) {
        for (const st of settings) if (!matching.includes(st)) st.setAttribute("data-miss", "");
        hits += matching.length;
        any = true;
      } else if (!settings.length && has(part)) {
        hits++;
        any = true;
      } else part.setAttribute("data-miss", "");
    }
    if (!any) section.setAttribute("data-miss", "");
  }
  return hits;
}

export function SettingsView({
  settings,
  update,
  onError,
  onInstall,
  installing,
}: {
  settings: Settings;
  update: (p: Partial<Settings>) => Promise<void>;
  onError: (msg: string) => void;
  onInstall: () => void;
  installing: boolean;
}) {
  const [monitors, setMonitors] = useState<Monitor[]>([]);
  const [mics, setMics] = useState<string[]>([]);
  const [enc, setEnc] = useState<GpuEncoders | null>(null);
  const upd = useUpdate();
  const [checking, setChecking] = useState(false);
  const [installerErr, setInstallerErr] = useState<string | null>(null);
  const [tab, setTab] = useState<TabId>(() => {
    try {
      const t = localStorage.getItem("rewind.settingsTab") as TabId | null;
      return t && TABS.some(([id]) => id === t) ? t : "general";
    } catch {
      return "general";
    }
  });
  const pickTab = (t: TabId) => {
    setTab(t);
    setQuery("");
    try {
      localStorage.setItem("rewind.settingsTab", t);
    } catch {
      /* private mode: just don't remember */
    }
  };
  const [query, setQuery] = useState("");
  const searching = query.trim() !== "";
  const shown = (id: TabId) => searching || tab === id;
  const gridRef = useRef<HTMLDivElement>(null);
  const [hits, setHits] = useState(0);
  // Re-marked after every change, and while settings drawn elsewhere load in.
  useLayoutEffect(() => {
    const grid = gridRef.current;
    if (!grid) return;
    const mark = () => setHits(markMatches(grid, query));
    mark();
    if (!searching) return;
    const mo = new MutationObserver(mark);
    mo.observe(grid, { childList: true, subtree: true, characterData: true });
    return () => mo.disconnect();
  });
  // A summary link opens its section and points at the setting.
  const [flash, setFlash] = useState<{ tab: TabId; label: string } | null>(null);
  const jump = (t: TabId, label: string) => {
    pickTab(t);
    setFlash({ tab: t, label });
  };
  useEffect(() => {
    const grid = gridRef.current;
    if (!flash || !grid) return;
    const target =
      tab === flash.tab &&
      Array.from(grid.querySelectorAll<HTMLElement>("section:not([hidden]) .setting")).find((el) =>
        norm(el.textContent ?? "").trim().startsWith(norm(flash.label)),
      );
    if (!target) return setFlash(null);
    target.scrollIntoView({ block: "center", behavior: moving() ? "smooth" : "auto" });
    target.setAttribute("data-flash", "");
    const t = setTimeout(() => setFlash(null), 1600);
    return () => {
      clearTimeout(t);
      target.removeAttribute("data-flash");
    };
  }, [flash, tab]);
  const [askRamOff, setAskRamOff] = useState(false);
  const keepRam = useCallback(() => setAskRamOff(false), []);
  const checkNow = async () => {
    setChecking(true);
    try {
      await api.checkForUpdates();
    } catch (e) {
      onError(errText(e));
    } finally {
      setChecking(false);
    }
  };
  // The update's download, counting up smoothly (like the game finder's download).
  const updTotal = upd?.stage === "downloading" && upd.total ? upd.total : null;
  const updPct = useSmoothPct(updTotal ? ((upd?.downloaded ?? 0) / updTotal) * 100 : null);
  const mb = (b: number) => (b / 1_000_000).toFixed(0);
  const updateLine = (() => {
    if (upd?.blocked && upd.error) return upd.error;
    switch (upd?.stage) {
      case "checking":
        return "Checking…";
      case "downloading":
        return updTotal
          ? `Downloading ${upd.version}… ${mb(((updPct ?? 0) / 100) * updTotal)} of ${mb(updTotal)} MB (${updPct ?? 0}%)`
          : upd.downloaded
            ? `Downloading ${upd.version}… ${mb(upd.downloaded)} MB`
            : `Downloading ${upd.version}…`;
      case "ready":
        return `Version ${upd.version} is downloaded. It installs when Hindsight restarts.`;
      case "available":
        return `Version ${upd.version} is available.`;
      case "up-to-date":
        return "You're up to date.";
      case "error":
        return `Couldn't check: ${upd.error}`;
      default:
        return "Checks GitHub after launch and every 6 hours.";
    }
  })();
  useEffect(() => {
    api.listMonitors().then(setMonitors).catch(() => {});
    api.listAudioInputs().then(setMics).catch(() => {});
    api.gpuEncoders().then(setEnc).catch(() => {});
  }, []);

  const set = (p: Partial<Settings>) => update(p).catch((e) => onError(String(e)));
  const s = settings;
  const themeNow = THEMES.find((t) => t.id === s.theme);
  const hotkeyProblems = useHotkeyProblems();
  // The chosen screen: by hardware id (survives Windows renumbering DISPLAY1/2), else by number.
  const fixedScreen =
    (s.fixedMonitorId && monitors.find((m) => m.id && m.id.toLowerCase() === s.fixedMonitorId.toLowerCase())) ||
    (!s.fixedMonitorId || monitors.every((m) => !m.id) ? monitors.find((m) => m.name === s.fixedMonitor) : undefined);
  const screen = (s.monitorMode === "fixed" && fixedScreen) || monitors.find((m) => m.primary) || monitors[0];
  const screenH = screen?.height ?? 0;
  const resolutionHint =
    s.outputHeight === 0 || s.outputHeight === screenH
      ? "Full screen resolution, captured entirely on the GPU."
      : screenH && s.outputHeight > screenH
        ? "Upscaled: no extra detail and bigger files, but YouTube gives 1440p+ uploads better quality."
        : "Scaled down: smaller files, and about 1–5% CPU for the resize.";

  // The plain summary on top: what Hindsight does right now, each part a link to its setting.
  const link = (t: TabId, label: string, text: string) => (
    <button className="sum-link" onClick={() => jump(t, label)}>
      {text}
    </button>
  );
  const replayLen = fmtReplayLength(s.bufferSeconds);
  const screenName =
    s.monitorMode === "cursor"
      ? "the screen your mouse is on"
      : s.monitorMode === "fixed" && fixedScreen
        ? monitorLabel(fixedScreen)
        : "your main display";
  const resName = s.outputHeight ? (s.outputHeight === 2160 ? "4K" : `${s.outputHeight}p`) : screenH ? `${screenH}p` : "full resolution";
  const preset = QUALITY_PRESETS.find(([, cq]) => cq === s.quality)?.[0];
  const qualityName = preset ? `${preset.toLowerCase()} quality` : `quality CQ ${s.quality}`;
  const soundName =
    s.desktopAudio && s.micEnabled ? "desktop audio and your mic" : s.desktopAudio ? "desktop audio, no mic" : s.micEnabled ? "only your mic" : "no sound";
  const folderName = s.clipsDir.split(/[\\/]/).filter(Boolean).slice(-2).join("\\") || s.clipsDir;
  const summary = (
    <p className="settings-summary">
      {s.bufferEnabled ? (
        <>
          Hindsight keeps the last {link("recording", "Replay length", replayLen)} of {link("recording", "Which monitor", screenName)} at{" "}
          {link("recording", "Clip resolution", `${resName} ${s.fps} fps, ${qualityName}`)}, with{" "}
          {link("audio", "Desktop audio", soundName)}.{" "}
        </>
      ) : (
        <>The replay buffer is {link("general", "Replay buffer", "off")}, so nothing is kept until you turn it on. </>
      )}
      {s.hotkey ? (
        <>
          Press {link("general", "Save clip hotkey", s.hotkey)} to save a clip
        </>
      ) : (
        <>Save a clip from the tray ({link("general", "Save clip hotkey", "no hotkey set")})</>
      )}{" "}
      into {link("library", "Clips folder", folderName)}
      {s.nasDir ? <>, and it copies to your {link("library", "NAS folder", "NAS")} once you close your game.</> : "."}
    </p>
  );

  const pickFolder = async () => {
    const dir = await open({ directory: true, title: "Where should clips be saved?", defaultPath: s.clipsDir });
    if (typeof dir === "string") set({ clipsDir: dir });
  };

  return (
    <div className="page">
      <h1>Settings</h1>
      {summary}
      <div className="settings-layout">
      <nav className="settings-nav" role="tablist" aria-label="Settings sections" aria-orientation="vertical">
        <SlidingPill glideFar />
        {TABS.map(([id, label, icon, tile]) => (
          <button
            key={id}
            role="tab"
            aria-selected={!searching && tab === id}
            className={`settings-nav-item ${!searching && tab === id ? "on" : ""}`}
            onClick={() => pickTab(id)}
          >
            <span className="nav-tile" style={{ "--tile": tile } as React.CSSProperties} aria-hidden="true">
              <Icon name={icon} size={15} />
            </span>
            {label}
          </button>
        ))}
      </nav>
      <div className="settings-main">
      <label className="search settings-search">
        <Icon name="search" size={15} className="muted" />
        <input
          placeholder="Search settings: mic, NAS, AV1, hotkey…"
          aria-label="Search settings"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === "Escape" && setQuery("")}
        />
        {searching && (
          <button className="search-clear" aria-label="Clear search" onClick={() => setQuery("")}>
            <Icon name="close" size={14} />
          </button>
        )}
      </label>
      {searching && hits === 0 && <p className="muted settings-none">No setting matches “{query.trim()}”.</p>}
      <div className={`settings-grid${searching ? " searching" : ""}`} key={searching ? "search" : tab} ref={gridRef}>
        <About
          version={upd?.current ?? null}
          hidden={!shown("about")}
          logSetting={
            <label className="setting">
              <span>
                Detailed log
                <small>
                  Keeps a local log of app activity, errors and navigation so problems can be traced after a restart.
                  Diagnostics reports include recent logs, system details, relevant running apps and available Windows crash details.
                </small>
              </span>
              <span className="row" style={{ gap: 8, flexWrap: "nowrap", flexShrink: 0 }}>
                <button className="btn small" onClick={() => api.openLogFolder().catch(() => {})}>
                  Open folder
                </button>
                <Toggle label="Detailed log" checked={s.detailedLog} onChange={(v) => set({ detailedLog: v })} />
              </span>
            </label>
          }
        />
        <section className="group" hidden={!shown("advanced")}>
          <h2>Advanced</h2>
          <label className="setting">
            <span>
              Benchmark mode
              <small>
                Shows the Performance page, which measures how much FPS Hindsight, OBS, NVIDIA Instant Replay and Medal cost
                your game.
              </small>
            </span>
            <Toggle label="Benchmark mode" checked={s.benchmarkMode} onChange={(v) => set({ benchmarkMode: v })} />
          </label>
        </section>
        <section className="group" hidden={!shown("appearance")}>
          <h2>Appearance</h2>
          {[HINDSIGHT_THEMES, EDITOR_THEMES].map((list, i) => (
            <div key={i}>
              {i === 1 && <div className="themes-head">From code editors</div>}
              <div className="themes" role="radiogroup" aria-label={i ? "Editor themes" : "Theme"}>
                {list.map((t) => (
                  <button
                    key={t.id}
                    role="radio"
                    aria-checked={s.theme === t.id}
                    className={`theme-card ${s.theme === t.id ? "on" : ""}`}
                    // An editor theme brings its own accent (changeable after); back on
                    // Hindsight's themes, "the theme's own" becomes Windows blue.
                    onClick={() =>
                      set(t.accent ? { theme: t.id, accent: "theme" } : { theme: t.id, ...(s.accent === "theme" ? { accent: "winblue" as Accent } : {}) })
                    }
                  >
                    <div
                      className="theme-preview"
                      style={{ "--p-bg": t.c[0], "--p-panel": t.c[1], "--p-line": t.c[2], ...(t.accent ? { "--p-acc": t.accent } : {}) } as React.CSSProperties}
                    >
                      <i />
                      <i />
                    </div>
                    {t.label}
                  </button>
                ))}
              </div>
            </div>
          ))}
          <div className="setting">
            <span>
              Accent colour
              <small>
                {s.accent === "theme" ? `${themeNow?.label ?? "The theme"}'s own` : ACCENTS.find((a) => a.id === s.accent)?.label ?? "Windows blue"}
                {s.accent === "system" ? ": changes when you change your accent colour in Windows" : ""}
              </small>
            </span>
            <div className="swatches" role="radiogroup" aria-label="Accent colour">
              {(themeNow?.accent ? [{ id: "theme" as Accent, label: `${themeNow.label}'s own`, c: themeNow.accent }, ...ACCENTS] : ACCENTS).map((a) => (
                <button
                  key={a.id}
                  role="radio"
                  aria-checked={s.accent === a.id}
                  aria-label={a.label}
                  title={a.label}
                  className={`swatch ${s.accent === a.id ? "on" : ""} ${a.id === "system" ? "system" : ""}`}
                  style={{ "--c": a.id === "system" ? "var(--system-accent, #4cc2ff)" : a.c } as React.CSSProperties}
                  onClick={() => set({ accent: a.id })}
                />
              ))}
            </div>
          </div>
          <div className="setting">
            <span>
              Clip size
              <small>How big clips are in your clip lists. The slider above the clips, or Ctrl + and Ctrl − in a clip list, change it too.</small>
            </span>
            <div className="seg" role="radiogroup" aria-label="Clip size">
              {CLIP_SIZES.map((c) => (
                <button key={c.id} role="radio" aria-checked={clipSizeOf(s.clipSize).id === c.id} className={clipSizeOf(s.clipSize).id === c.id ? "on" : ""} onClick={() => set({ clipSize: c.id })}>
                  {c.label}
                </button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>
              Sidebar
              <small>
                {s.sidebar === "icons" ? "Icons only: each one's name shows when you point at it." : "Always open, with the names next to the icons."}
              </small>
            </span>
            <div className="seg" role="radiogroup" aria-label="Sidebar">
              {(
                [
                  ["names", "Always names"],
                  ["icons", "Icons only"],
                ] as const
              ).map(([v, label]) => (
                <button key={v} role="radio" aria-checked={(s.sidebar === "icons" ? "icons" : "names") === v} className={(s.sidebar === "icons" ? "icons" : "names") === v ? "on" : ""} onClick={() => set({ sidebar: v })}>
                  {label}
                </button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>
              Sidebar icons
              <small>
                {
                  {
                    plain: "No colour: the icons match the text.",
                    color: "Each page's icon in its own colour.",
                    tiles: "Each icon on a coloured tile.",
                    accent: "Every icon in your accent colour.",
                  }[s.iconStyle ?? "plain"]
                }
              </small>
            </span>
            <div className="seg" role="radiogroup" aria-label="Sidebar icons">
              {(
                [
                  ["plain", "Plain"],
                  ["color", "Coloured"],
                  ["tiles", "Tiles"],
                  ["accent", "Accent"],
                ] as const
              ).map(([v, label]) => (
                <button key={v} role="radio" aria-checked={(s.iconStyle ?? "plain") === v} className={(s.iconStyle ?? "plain") === v ? "on" : ""} onClick={() => set({ iconStyle: v })}>
                  {label}
                </button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>
              Animations
              <small>
                {(() => {
                  const m = s.animations || (s.reduceMotion ? "off" : "system");
                  return m === "on"
                    ? "Always on, even when Windows has its animation effects turned off."
                    : m === "off"
                      ? "Off: no fades, slides or hover effects."
                      : "Follows Windows' Animation effects setting. Pick On to have them in Hindsight anyway.";
                })()}
              </small>
            </span>
            <div className="seg" role="radiogroup" aria-label="Animations">
              {(
                [
                  ["system", "Follow Windows"],
                  ["on", "On"],
                  ["off", "Off"],
                ] as const
              ).map(([v, label]) => {
                const m = s.animations || (s.reduceMotion ? "off" : "system");
                return (
                  <button key={v} role="radio" aria-checked={m === v} className={m === v ? "on" : ""} onClick={() => set({ animations: v, reduceMotion: v === "off" })}>
                    {label}
                  </button>
                );
              })}
            </div>
          </div>
        </section>

        <section className="group" hidden={!shown("general")}>
          <h2>General</h2>
          <label className="setting">
            <span>Launch with Windows</span>
            <Toggle label="Launch with Windows" checked={s.launchOnStartup} onChange={(v) => set({ launchOnStartup: v })} />
          </label>
          <label className="setting">
            <span>
              Start in the tray when launched with Windows
              <small>The replay buffer still starts right away</small>
            </span>
            <Toggle label="Start in tray" checked={s.startMinimized} onChange={(v) => set({ startMinimized: v })} />
          </label>
          <label className="setting">
            <span>Replay buffer</span>
            <Toggle label="Replay buffer on" checked={s.bufferEnabled} onChange={(v) => set({ bufferEnabled: v })} />
          </label>
          <label className="setting">
            <span>
              Play a sound when a clip is saved
              <small>
                A short chime when a clip or recording is saved, and a low tone if saving fails. Desktop audio records
                everything you hear, so the chime is also in later clips.
              </small>
            </span>
            <Toggle label="Save sound" checked={s.saveSound} onChange={(v) => set({ saveSound: v })} />
          </label>
          <FileNameSetting s={s} set={set} />
          <HotkeyInput label="Save clip hotkey" value={s.hotkey} onPick={(hk) => set({ hotkey: hk })} problem={hotkeyProblems.save} />
          {!!s.markHotkey && (
            <HotkeyInput
              label="Mark a moment hotkey"
              hint="Press it mid-game when something good happens. The next clip you save remembers the spot, and Montage's Find highlights picks it first."
              value={s.markHotkey}
              onPick={(hk) => set({ markHotkey: hk })}
              problem={hotkeyProblems.mark}
            />
          )}
          <label className="setting">
            <span>
              Full recordings
              <small>
                A Record button (and hotkey) that records until you stop it, for whole matches. Off: no Record button,
                and its hotkey is left free for other apps.
              </small>
            </span>
            <Toggle label="Full recordings" checked={s.recordingEnabled} onChange={(v) => set({ recordingEnabled: v })} />
          </label>
          {s.recordingEnabled && (
            <HotkeyInput
              label="Start / stop recording hotkey"
              value={s.recordHotkey}
              onPick={(hk) => set({ recordHotkey: hk })}
              problem={hotkeyProblems.record}
            />
          )}
        </section>

        <section className="group" hidden={!shown("general")}>
          <h2>Updates</h2>
          <div className="setting">
            <span>
              <span className="version-line">
                Hindsight <strong className="mono">{upd?.current ?? "…"}</strong>
              </span>
              {upd?.stage === "downloading" ? (
                <span className="dl-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={updPct ?? 0} aria-label="Update download">
                  <span className={`dl-bar ${updTotal ? "" : "working"}`}>
                    <span style={{ width: `${updTotal ? (updPct ?? 0) : 100}%` }} />
                  </span>
                  <small>{updateLine}</small>
                </span>
              ) : (
                <small>{updateLine}</small>
              )}
              {upd?.blocked && (
                <small>
                  Or run it yourself: Run the installer opens its folder, so you can double-click it and see what Windows says. The download page has the same installer.
                </small>
              )}
              {installerErr && <small className="err-text">{installerErr}</small>}
            </span>
            <span className="row" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
              {upd?.blocked && (
                <>
                  <button
                    className="btn small"
                    onClick={() => {
                      setInstallerErr(null);
                      api.showUpdateInstaller().catch((e) => setInstallerErr(errText(e)));
                    }}
                  >
                    Run the installer
                  </button>
                  <button className="btn small" onClick={() => void openUrl(DOWNLOAD_PAGE).catch(() => {})}>
                    Download page
                  </button>
                </>
              )}
              {(upd?.stage === "ready" || upd?.stage === "available") && (
                <button className="btn small primary" disabled={installing} onClick={onInstall}>
                  {installing ? "Updating…" : "Restart to update"}
                </button>
              )}
              <button className="btn small" disabled={checking || upd?.stage === "downloading"} onClick={checkNow}>
                {checking ? "Checking…" : "Check now"}
              </button>
            </span>
          </div>
          {upd?.notes && (upd.stage === "ready" || upd.stage === "available") && (
            <p className="update-notes">
              <strong>What's new in {upd.version}:</strong> {upd.notes}
            </p>
          )}
          <label className="setting">
            <span>
              Update automatically
              <small>
                Downloads in the background and installs when Hindsight closes. Never restarts on its own during a recording
                or while a game is open.
              </small>
            </span>
            <Toggle label="Update automatically" checked={s.autoUpdate} onChange={(v) => set({ autoUpdate: v })} />
          </label>
          <label className="setting">
            <span>
              Test updates
              <small>
                Get each new version first, before everyone else, to try it out. Everyone else gets it only once it's
                approved. Leave off unless you test Hindsight.
              </small>
            </span>
            <Toggle label="Test updates" checked={!!s.testUpdates} onChange={(v) => set({ testUpdates: v })} />
          </label>
        </section>

        <section className="group" hidden={!shown("recording")}>
          <h2>Recording</h2>
          <label className="setting">
            <span>
              Encoder
              <small>
                {enc ? `Recorded with ${enc.encoder}${enc.gpu ? ` on your ${enc.gpu}` : ""}. ` : ""}Auto picks the best one it has. AV1 needs an
                RTX 40, a Radeon RX 7000, an Intel Arc or newer.
              </small>
              {enc && s.encoder !== "auto" && enc.supported.length > 0 && !enc.supported.includes(s.encoder) && (
                <small className="err-text">Your GPU can't record {s.encoder.toUpperCase()}, so it records {enc.auto.toUpperCase()} instead.</small>
              )}
            </span>
            <Select className="select" value={s.encoder} onChange={(e) => set({ encoder: e.target.value as Settings["encoder"] })}>
              <option value="auto">Auto{enc ? ` (${({ av1: "AV1", hevc: "HEVC", h264: "H.264" } as const)[enc.auto]})` : ""}</option>
              {(
                [
                  ["av1", "AV1 (smallest files)", "your GPU can't"],
                  ["hevc", "HEVC / H.265", "your GPU can't"],
                  ["h264", "H.264 (plays everywhere)", ""],
                ] as const
              ).map(([v, label, need]) => {
                const can = !enc || enc.supported.length === 0 || enc.supported.includes(v);
                return (
                  <option key={v} value={v} disabled={!can}>
                    {label}
                    {can ? "" : ` · ${need}`}
                  </option>
                );
              })}
            </Select>
          </label>
          <label className="setting">
            <span>
              Clip resolution
              <small>{resolutionHint}</small>
            </span>
            <Select className="select" value={s.outputHeight} onChange={(e) => set({ outputHeight: Number(e.target.value) })}>
              <option value={0}>Same as screen{screenH ? ` (${screenH}p)` : ""}</option>
              {[2160, 1440, 1080, 720].map((h) => (
                <option key={h} value={h}>
                  {h === 2160 ? "4K (2160p)" : `${h}p`}
                  {screenH && h > screenH ? " · upscaled" : ""}
                </option>
              ))}
            </Select>
          </label>
          <div className="setting">
            <span>
              Quality
              <small>Higher means sharper but bigger files. Fine-tune with the slider (CQ {s.quality}).</small>
            </span>
            <div className="row" style={{ flexWrap: "wrap", justifyContent: "flex-end" }}>
              <SlidingPill />
              {QUALITY_PRESETS.map(([label, cq]) => (
                <button
                  key={label}
                  className={`chip ${s.quality === cq ? "on" : ""}`}
                  style={{ height: 30 }}
                  onClick={() => set({ quality: cq })}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
          <label className="setting">
            <span>
              Fine-tune: CQ {s.quality}
              <small>Lower = sharper and bigger. 20–26 is a good range.</small>
            </span>
            <Slider min={15} max={35} value={s.quality} aria-label="Quality" onValue={(v) => set({ quality: v })} />
          </label>
          <FrameRate s={s} onPick={(fps) => set({ fps })} />
          <label className="setting">
            <span>
              Keep the replay buffer in RAM
              <small>
                {s.bufferInRam
                  ? `No SSD wear. Uses about ${bufferEstimateMb(s)} MB of memory while gaming.`
                  : `Uses about ${bufferEstimateMb(s)} MB on disk and rewrites it constantly.`}
              </small>
            </span>
            {/* Turning RAM off moves the buffer to the SSD and rewrites it non-stop: ask first. */}
            <Toggle
              label="Buffer in RAM"
              checked={s.bufferInRam}
              onChange={(v) => (v ? set({ bufferInRam: true }) : setAskRamOff(true))}
            />
          </label>
          {askRamOff && (
            <ConfirmDialog
              title="Move the replay buffer to your SSD?"
              confirmLabel="Use disk"
              cancelLabel="Keep it in RAM"
              danger
              onConfirm={() => {
                setAskRamOff(false);
                set({ bufferInRam: false });
              }}
              onCancel={keepRam}
            >
              <ul className="modal-list wrap">
                <li>
                  Hindsight would write about {bufferEstimateMb(s)} MB to disk over and over the whole time it runs, which
                  wears out your SSD over the years.
                </li>
                <li>The capture restarts, so what's in the replay buffer now is cleared.</li>
                <li>Only worth it for very long buffers that don't fit in your memory.</li>
              </ul>
            </ConfirmDialog>
          )}
          {s.bufferInRam && bufferEstimateMb(s) > 4000 && (
            <div className="err-text" style={{ padding: "4px 0" }}>
              That's a lot of memory for one buffer. Consider a shorter replay, or turn RAM off for very long buffers.
            </div>
          )}
          <ReplayLength value={s.bufferSeconds} onPick={(v) => set({ bufferSeconds: v })} />
        </section>

        <section className="group" hidden={!shown("stream")}>
          <h2>Stream</h2>
          <label className="setting">
            <span>
              Live streaming
              <small>
                {s.liveEnabled
                  ? `Live is in the sidebar, Go live in the status bar, and ${s.streamHotkey || "the hotkey"} goes live.`
                  : "Adds Live to the sidebar, Go live to the status bar, and the Go live hotkey. Off until you need it."}
              </small>
            </span>
            <Toggle label="Live streaming" checked={!!s.liveEnabled} onChange={(v) => set({ liveEnabled: v })} />
          </label>
          {s.liveEnabled && (
            <>
              <StreamSetup settings={s} update={update} />
              <HotkeyInput label="Go live / end stream hotkey" value={s.streamHotkey ?? ""} onPick={(hk) => set({ streamHotkey: hk })} problem={hotkeyProblems.stream} />
            </>
          )}
        </section>

        <section className="group" hidden={!shown("integrations")}>
          <h2>Stream Deck &amp; other tools</h2>
          <div className="setting">
            <span>
              Hindsight plugin for Stream Deck
              <small>Buttons for Save clip, Record (lights up red), Replay buffer and Quality.</small>
            </span>
            <button
              className="btn small"
              onClick={() =>
                openUrl("https://github.com/aattiaibrahim/hindsight/releases/latest/download/Hindsight.streamDeckPlugin").catch((e) =>
                  onError(errText(e)),
                )
              }
            >
              Get plugin
            </button>
          </div>
          <div className="setting">
            <span>
              Without the plugin
              <small>
                {s.hotkey && <>Stream Deck "Hotkey" action: {s.hotkey} saves a clip{s.recordingEnabled && s.recordHotkey ? `, ${s.recordHotkey} records` : ""}. </>}
                Run{" "}
                <code>Rewind.exe --save-clip</code>, <code>--toggle-record</code>, <code>--toggle-buffer</code> or <code>--toggle-stream</code>.
              </small>
            </span>
          </div>
        </section>

        <section className="group" hidden={!shown("audio")}>
          <h2>Audio</h2>
          <div className="setting">
            <span>
              Show audio tracks when a clip opens
              <small>Off: in Studio and Montage they stay folded under the timeline until you open the Audio tracks bar.</small>
            </span>
            <Toggle checked={!!s.showAudioControls} onChange={(showAudioControls) => set({ showAudioControls })} label="Show audio tracks when a clip opens" />
          </div>
          <label className="setting">
            <span>
              Desktop audio
              <small>Game and app sound from your default speakers or headset (track 1)</small>
            </span>
            <Toggle label="Desktop audio" checked={s.desktopAudio} onChange={(v) => set({ desktopAudio: v })} />
          </label>
          {s.desktopAudio && (
            <label className="setting">
              <span>
                Discord on its own track
                <small>
                  Discord voice and sounds go to a separate track (track 3) and are left out of desktop audio, so in the
                  editor you can mute your friends and keep the game, or the other way round. Exports and shares still mix
                  everything together.
                </small>
              </span>
              <Toggle label="Discord on its own track" checked={s.discordTrack} onChange={(v) => set({ discordTrack: v })} />
            </label>
          )}
          <label className="setting">
            <span>
              Microphone
              <small>Recorded on its own track (track 2), so you can turn it down later</small>
            </span>
            <Toggle label="Microphone" checked={s.micEnabled} onChange={(v) => set({ micEnabled: v })} />
          </label>
          {s.micEnabled && (
            <>
              <label className="setting">
                <span>Mic device</span>
                <Select className="select" value={s.micDevice} onChange={(e) => set({ micDevice: e.target.value })}>
                  <option value="">Windows default</option>
                  {mics.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </Select>
              </label>
              <label className="setting">
                <span>
                  Mono microphone
                  <small>Your voice in both ears instead of one side</small>
                </span>
                <Toggle label="Mono microphone" checked={s.micMono} onChange={(v) => set({ micMono: v })} />
              </label>
              <label className="setting">
                <span>
                  Mic volume
                  <small>
                    Louder or quieter than Windows gives it, for new clips and recordings. Changes apply straight away. You can
                    still adjust each clip in the editor.
                  </small>
                </span>
                <span className="row" style={{ gap: 10 }}>
                  <Slider
                    aria-label="Mic volume"
                    min={-20}
                    max={20}
                    step={0.5}
                    value={s.micGainDb}
                    onValue={(v) => set({ micGainDb: v })}
                    style={{ width: 160 }}
                  />
                  <span className="muted" style={{ fontSize: 12, minWidth: 54, textAlign: "right" }}>
                    {fmtDb(s.micGainDb)}
                  </span>
                  {s.micGainDb !== 0 && (
                    <button className="btn small" onClick={() => set({ micGainDb: 0 })}>
                      Reset
                    </button>
                  )}
                </span>
              </label>
            </>
          )}
          <span className="muted" style={{ fontSize: 11, paddingTop: 8, lineHeight: 1.5 }}>
            Exports and Discord-size compresses mix both tracks into one so they play everywhere.
          </span>
        </section>

        <section className="group" hidden={!shown("recording")}>
          <h2>Display &amp; capture</h2>
          <label className="setting">
            <span>
              Capture engine
              <small>
                {enc && !enc.native
                  ? `Native capture needs an NVIDIA GPU, so Hindsight records with FFmpeg and ${enc.encoder} on this PC.`
                  : s.captureEngine === "native"
                    ? "Captures and encodes entirely on your NVIDIA GPU, with audio and video on one clock."
                    : "Older FFmpeg-based capture. Use only if Native gives you trouble."}
              </small>
            </span>
            <Select
              className="select"
              disabled={!!enc && !enc.native}
              value={enc && !enc.native ? "ffmpeg" : s.captureEngine}
              onChange={(e) => set({ captureEngine: e.target.value as Settings["captureEngine"] })}
            >
              <option value="native">Native (recommended)</option>
              <option value="ffmpeg">Compatibility</option>
            </Select>
          </label>
          <label className="setting">
            <span>
              Which monitor
              <small>{MONITOR_MODE_HINT[s.monitorMode]}</small>
            </span>
            <Select
              className="select"
              value={s.monitorMode}
              onChange={(e) => set({ monitorMode: e.target.value as Settings["monitorMode"] })}
            >
              <option value="primary">Follow main display (Win+P safe)</option>
              <option value="cursor">Follow my cursor</option>
              <option value="fixed">Always one monitor</option>
            </Select>
          </label>
          {s.monitorMode === "fixed" && (
            <label className="setting">
              <span>Monitor</span>
              <Select
                className="select"
                value={fixedScreen ? fixedScreen.name : s.fixedMonitor}
                onChange={(e) => {
                  const m = monitors.find((x) => x.name === e.target.value);
                  set({ fixedMonitor: e.target.value, fixedMonitorId: m?.id ?? "" });
                }}
              >
                {!s.fixedMonitor && <option value="">Choose…</option>}
                {/* Chosen, but not plugged in right now: say so instead of "Choose…". */}
                {s.fixedMonitor && !fixedScreen && monitors.length > 0 && (
                  <option value={s.fixedMonitor}>{s.fixedMonitor.replace("\\\\.\\", "")} (not connected, using main)</option>
                )}
                {monitors.map((m) => (
                  <option key={m.name} value={m.name}>
                    {monitorLabel(m)} · {m.width}×{m.height}
                    {m.primary ? " (primary)" : ""}
                  </option>
                ))}
              </Select>
            </label>
          )}
          <CameraSettings s={s} set={set} native={!(enc && !enc.native) && s.captureEngine === "native"} Toggle={Toggle} />
          <div className="setting stacked">
            <span>
              Recording area
              <small>
                Record only part of the screen, like OBS: drag the box on the live preview, then press Use this area. The
                preview only runs on this page.
                {s.captureArea ? " Clips are the size of the area." : ""}
              </small>
            </span>
            {tab === "recording" && !searching && (
              <RecordingArea
                area={s.captureArea}
                screen={screen}
                onSave={(a) => set({ captureArea: a })}
                camera={s.cameraEnabled ? { s, set } : undefined}
              />
            )}
          </div>
          <label className="setting">
            <span>
              Pause previews while a game is open
              <small>
                The Live and recording-area previews stop while a game runs, even behind Hindsight, so the game gets
                your graphics card. Show anyway turns one back on. Turn this off to always show them.
              </small>
            </span>
            <Toggle
              label="Pause previews while a game is open"
              checked={s.pausePreviewInGame ?? true}
              onChange={(v) => set({ pausePreviewInGame: v })}
            />
          </label>
          <label className="setting">
            <span>Show mouse cursor in clips</span>
            <Toggle label="Capture cursor" checked={s.drawCursor} onChange={(v) => set({ drawCursor: v })} />
          </label>
          <div className="setting">
            <span>
              Detected monitors
              <small>
                {monitors.map((m) => `${monitorLabel(m)} ${m.width}×${m.height}${m.primary ? " (main)" : ""}`).join(" · ") ||
                  "—"}
              </small>
            </span>
            <button className="btn small" onClick={() => api.listMonitors().then(setMonitors)}>
              Refresh
            </button>
          </div>
        </section>

        <section className="group" hidden={!shown("library")}>
          <h2>Files</h2>
          <div className="setting">
            <span>
              Clips folder
              <small style={{ wordBreak: "break-all" }}>{s.clipsDir}</small>
            </span>
            <div className="row">
              <button className="btn small" onClick={() => api.reveal(s.clipsDir)}>
                Open
              </button>
              <button className="btn small" onClick={pickFolder}>
                Change…
              </button>
            </div>
          </div>
          <div className="setting">
            <span>
              Folders
              <small>Clips from a detected game go in a folder named after it. Everything else goes in “Desktop”.</small>
            </span>
          </div>
          <div className="setting">
            <span>
              Saved clip format
              <small>MKV survives crashes. Remux any file to MP4 when you want it.</small>
            </span>
            <span className="muted" style={{ fontSize: 12, flex: "none" }}>
              MKV
            </span>
          </div>
          <label className="setting">
            <span>
              Keep the original after remuxing to MP4
              <small>Off sends the original to the Recycle Bin</small>
            </span>
            <Toggle
              label="Keep original after remux"
              checked={s.keepOriginalAfterRemux}
              onChange={(v) => set({ keepOriginalAfterRemux: v })}
            />
          </label>
          <label className="setting">
            <span>
              Replace the original when I save an edit
              <small>Trims, exports and compresses overwrite the file. The old one goes to the Recycle Bin.</small>
            </span>
            <Toggle
              label="Replace original on edit"
              checked={s.replaceOriginalOnEdit}
              onChange={(v) => set({ replaceOriginalOnEdit: v })}
            />
          </label>
          <div className="setting">
            <span>
              Videos opened from other folders
              <small>{s.externalFiles.length === 1 ? "1 file" : `${s.externalFiles.length} files`} shown under “Imported”</small>
            </span>
            <button
              className="btn small"
              disabled={!s.externalFiles.length}
              onClick={() => set({ externalFiles: [] })}
              title="Removes them from the list only. Files are not deleted."
            >
              Clear list
            </button>
          </div>
        </section>

        <LibrarySettings s={s} set={set} Toggle={Toggle} hidden={!shown("library")} />
        <SharingSettings s={s} set={set} Toggle={Toggle} hidden={!shown("sharing")} onError={onError} />
        <StreamerSettings s={s} set={set} Toggle={Toggle} hidden={!shown("streamers")} onError={onError} />
      </div>
      </div>
      </div>
    </div>
  );
}
