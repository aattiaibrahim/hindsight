import { Select } from "./Select";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { RecordingArea } from "./RecordingArea";
import { CameraSettings } from "./CameraSettings";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./icons";
import { StreamerSettings } from "./Streamers";
import { Accent, api, bufferEstimateMb, ClipFile, CLIP_SIZES, clipSizeOf, DOWNLOAD_PAGE, errText, estimateMbps, fmtDb, fmtReplayLength, GpuEncoders, Monitor, monitorLabel, DEFAULT_SAVE_SOUND, PAUSED, Settings, Theme } from "./api";
import { ConfirmDialog } from "./ConfirmUpdate";
import { BehindTheScenes, LibrarySettings } from "./LibrarySettings";
import { hostLabel, SharingSettings } from "./Share";
import { Slider } from "./Slider";
import { useUpdate } from "./hooks";
import { useSmoothPct } from "./smoothPct";
import { SlidingPill } from "./SlidingPill";
import { ClipSizePreview } from "./ClipSizePreview";
import { About } from "./About";
import { CustomThemeSetting } from "./CustomThemeSetting";
import { AutoClipsSettings } from "./AutoClips";
import { FileNamePc, FileNameSetting } from "./FileNameSetting";
import { SettingLabel } from "./SettingLabel";
import { parseHex } from "./accent";
import { FpsPreview, MonitorsPreview, MotionPreview, NoisePreview, PlayingPreview, RepeatPreview, ScreenPreview, SidebarPreview, StudioPreview, TracksPreview } from "./SettingPreviews";
import { SaveSoundPicker } from "./SoundCutter";
import { isPage, lastPlace, onSettingsGoTo, PageId, PAGES, Place, rememberPlace, TABS } from "./settingsPages";
import { StreamSetup } from "./Live";

export function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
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

const FPS_CHOICES = [30, 60, 120, 144];

/** The clip frame rate, with what a high one costs. */
function FrameRate({ s, onPick }: { s: Settings; onPick: (fps: number) => void }) {
  const perMin = (fps: number) => {
    const mb = (estimateMbps({ ...s, fps }) * 60) / 8;
    return mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB` : `${Math.round(mb / 10) * 10} MB`;
  };
  const ratio = (fps: number) => (Math.pow(fps / 60, 0.75)).toFixed(1).replace(/\.0$/, "");
  return (
    <div className="setting">
      <span>
        <SettingLabel
          help={
            <>
              How many pictures a second your clips record. This isn't your game's frame rate: your game keeps running at its own. A
              minute of clip at your quality is roughly {FPS_CHOICES.map((fps) => `${perMin(fps)} at ${fps}`).join(", ")}.
            </>
          }
        >
          Frame rate
        </SettingLabel>
        {s.fps > 60 && (
          <small className="fps-note">
            About {ratio(s.fps)}× the file size of 60, and it can cost your game a few frames. Most players, YouTube and Discord show 60 at
            most.
          </small>
        )}
        {!FPS_CHOICES.includes(s.fps) && <small className="fps-note">Set to {s.fps} fps. Pick one to change it.</small>}
      </span>
      <Seg label="Frame rate" value={s.fps} options={FPS_CHOICES.map((f) => [f, String(f)] as const)} onPick={onPick} />
    </div>
  );
}

/** Minutes offered as buttons; any other length is under Custom. */
const REPLAY_MINUTES = [1, 2, 5, 10];
const usual = (sec: number) => REPLAY_MINUTES.includes(sec / 60);
/** What Hindsight can keep: 5 seconds to 30 minutes. */
const REPLAY_MIN = 5;
const REPLAY_MAX = 1800;

/** The replay length: the usual choices, or Custom with minutes and seconds (taken when
 *  you leave both boxes or press Enter: a new length starts the buffer again). */
export function ReplayLength({ value, onPick }: { value: number; onPick: (sec: number) => void }) {
  const [custom, setCustom] = useState(!usual(value));
  const [min, setMin] = useState(String(Math.floor(value / 60)));
  const [sec, setSec] = useState(String(value % 60));
  const boxes = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    setMin(String(Math.floor(value / 60)));
    setSec(String(value % 60));
    if (!usual(value)) setCustom(true);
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
      onFocus={(e) => e.target.select()}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
    />
  );
  return (
    <div className="setting">
      <span>
        <SettingLabel help={`The replay length: how far back a saved clip reaches. Custom goes from ${fmtReplayLength(REPLAY_MIN)} to ${fmtReplayLength(REPLAY_MAX)}.`}>
          Keep the last
        </SettingLabel>
      </span>
      <span className="replay-length">
        <Seg<number | "custom">
          label="Replay length"
          value={custom ? "custom" : value / 60}
          options={[...REPLAY_MINUTES.map((m) => [m, `${m} min`] as const), ["custom", "Custom"] as const]}
          onPick={(v) => {
            if (v === "custom") {
              setCustom(true);
              requestAnimationFrame(() => boxes.current?.querySelector("input")?.focus());
              return;
            }
            setCustom(false);
            onPick(v * 60);
          }}
        />
        <span
          ref={boxes}
          className={`replay-custom ${custom ? "open" : ""}`}
          onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && commit()}
        >
          <span>
            {box("Minutes", min, setMin, 30)}
            <span className="replay-unit">min</span>
            {box("Seconds", sec, setSec, 59)}
            <span className="replay-unit">s</span>
          </span>
        </span>
      </span>
    </div>
  );
}

// Preview colours for each theme card (bg, panel, line), and a theme's own accent.
const THEMES: { id: Theme; label: string; c: [string, string, string]; accent?: string }[] = [
  { id: "night", label: "Night", c: ["#0d1017", "#151a24", "#2f394c"], accent: "#1f57e6" },
  { id: "ink", label: "Ink", c: ["#0d1218", "#151c25", "#2f3b4a"], accent: "#5fd0c5" },
  { id: "ember", label: "Ember", c: ["#151210", "#1f1b18", "#3f3731"], accent: "#ffac5e" },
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
const MAIN_THEMES = THEMES.slice(0, 3);
const OLDER_THEMES = THEMES.filter((t) => !t.accent);
const EDITOR_THEMES = THEMES.slice(3).filter((t) => t.accent);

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

export const QUALITY_PRESETS: [string, number][] = [
  ["Small", 30],
  ["Balanced", 26],
  ["High", 22],
  ["Max", 18],
];

export function HotkeyInput({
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
        <SettingLabel
          help={
            <>
              {hint ? `${hint} ` : ""}Click the box, then press the keys you want.
              {value && !listening && (
                <span className="row set-help-row">
                  {!problem && (
                    <button type="button" className="btn small" onClick={runTest} disabled={test?.state === "listening"} title="Press your hotkey to check it reaches Hindsight">
                      Test it
                    </button>
                  )}
                  <button type="button" className="btn small" onClick={() => onPick("")} title="Use no hotkey for this">
                    No hotkey
                  </button>
                </span>
              )}
            </>
          }
        >
          {label}
        </SettingLabel>
        {listening && <small>Press the keys now… (Esc to cancel)</small>}
        {listening && refused && <small className="hotkey-refused">Add Ctrl, Alt or Shift: a letter alone would fire while you type.</small>}
        {problem && value && !listening &&<small className="err-text hotkey-problem">{problem}</small>}
        {!problem && value && !listening && clashes.map((c) => (
          <small key={c} className="hotkey-clash">⚠ {c}</small>
        ))}
        {!problem && value && !listening && !value.includes("+") && <small>{value} also keeps working in other apps.</small>}
        {!problem && testLine}
      </span>
      <span className="hotkey-field">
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
export function useHotkeyProblems() {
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

/** One choice out of a few, side by side. */
export function Seg<T extends string | number>({ label, value, options, onPick }: { label: string; value: T; options: readonly (readonly [T, React.ReactNode])[]; onPick: (v: T) => void }) {
  return (
    <div className="seg" role="radiogroup" aria-label={label}>
      <SlidingPill glideFar />
      {options.map(([v, text]) => (
        <button key={v} type="button" role="radio" aria-checked={value === v} className={value === v ? "on" : ""} onClick={() => onPick(v)}>
          {text}
        </button>
      ))}
    </div>
  );
}

/** The accent in any colour: a picker, and a box for its hex code. */
function OwnAccent({ accent, onPick }: { accent: string; onPick: (hex: Accent) => void }) {
  const own = parseHex(accent);
  const [text, setText] = useState(own ?? "");
  const later = useRef(0);
  // Another accent was picked (not while a change of our own is on its way).
  useEffect(() => {
    if (!later.current) setText(own ?? "");
  }, [own]);
  const pick = (v: string, done = false) => {
    setText(v);
    clearTimeout(later.current);
    later.current = 0;
    const hex = parseHex(v, done) as Accent | null;
    // Dragging in the picker changes it many times a second: saved once it rests.
    if (hex)
      later.current = window.setTimeout(() => {
        later.current = 0;
        setText(hex);
        onPick(hex);
      }, done ? 0 : 200);
  };
  const bad = !!text && !parseHex(text, true);
  return (
    <div className="setting sub">
      <span>
        Your own colour
        <small className={bad ? "err-text" : ""}>{bad ? "Six letters or numbers, like #1f57e6." : "Pick one, or type its hex code."}</small>
      </span>
      <div className="own-accent">
        <input type="color" className={`swatch${own ? " on" : ""}`} aria-label="Pick your own accent colour" value={parseHex(text) ?? own ?? "#1f57e6"} onChange={(e) => pick(e.target.value)} />
        <input
          className="text-input"
          aria-label="Accent colour's hex code"
          aria-invalid={bad}
          placeholder="#1f57e6"
          maxLength={9}
          spellCheck={false}
          value={text}
          onChange={(e) => pick(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && pick(text, true)}
          onBlur={() => text && text !== own && pick(text, true)}
        />
      </div>
    </div>
  );
}

/** A setting that's on or off. `name` is what screen readers call the switch. */
function Switch({
  label,
  name,
  help,
  note,
  checked,
  onChange,
}: {
  label: string;
  name?: string;
  help?: React.ReactNode;
  note?: React.ReactNode;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="setting">
      <span>
        <SettingLabel help={help}>{label}</SettingLabel>
        {note && <small>{note}</small>}
      </span>
      <Toggle label={name ?? label} checked={checked} onChange={onChange} />
    </label>
  );
}

/** A row that opens a page of its own, with how it's set now. */
function PageRow({ to, value, go }: { to: PageId; value: string; go: (p: Place) => void }) {
  return (
    <button type="button" className="page-row" onClick={() => go(to)}>
      <span>{PAGES[to].title}{to === "stream" && <> <span className="beta-tag" title="Live streaming is in beta: it hasn't been tested much yet">BETA</span></>}</span>
      <span className="page-row-now">
        {value}
        <Icon name="chevron" size={15} />
      </span>
    </button>
  );
}

/** Which tabs' extra options are open. Kept until Hindsight closes. */
const extrasOpen = new Set<string>();

/** The options most people never need, folded under the tab's main ones. */
function MoreOptions({ id, searching, children }: { id: string; searching: boolean; children: React.ReactNode }) {
  const [open, setOpen] = useState(extrasOpen.has(id));
  const body = useRef<HTMLDivElement>(null);
  const [count, setCount] = useState(0);
  // What's in it changes with the settings above, so it's counted after each change.
  useLayoutEffect(() => setCount(body.current?.querySelectorAll(".setting, .page-row").length ?? 0));
  return (
    <div className="more-options">
      {!searching && (
        <button
          type="button"
          className="more-options-btn"
          aria-expanded={open}
          onClick={() => {
            if (open) extrasOpen.delete(id);
            else extrasOpen.add(id);
            setOpen(!open);
          }}
        >
          <Icon name="chevron" size={15} />
          {open ? "Fewer options" : count ? `${count} more options` : "More options"}
        </button>
      )}
      <div className="more-options-body" ref={body} hidden={!open && !searching}>
        {children}
      </div>
    </div>
  );
}

function ThemeCards({ list, label, s, set }: { list: typeof THEMES; label: string; s: Settings; set: (p: Partial<Settings>) => void }) {
  return (
    <div className="themes" role="radiogroup" aria-label={label}>
      {list.map((t) => (
        <button
          key={t.id}
          type="button"
          role="radio"
          aria-checked={s.theme === t.id}
          className={`theme-card ${s.theme === t.id ? "on" : ""}`}
          // A theme with its own accent brings it along (changeable after), unless you made one; on one
          // without, "the theme's own" becomes Windows blue.
          onClick={() => set(parseHex(s.accent) ? { theme: t.id } : t.accent ? { theme: t.id, accent: "theme" } : { theme: t.id, ...(s.accent === "theme" ? { accent: "winblue" as Accent } : {}) })}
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
  );
}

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
      if (part === title || part.contains(title) || part.matches(".set-preview")) continue;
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
  clips,
  onError,
  onInstall,
  installing,
}: {
  settings: Settings;
  update: (p: Partial<Settings>) => Promise<void>;
  /** The library's clips, for the clip size's preview */
  clips: ClipFile[] | null;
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
  const [place, setPlace] = useState<Place>(lastPlace);
  const [query, setQuery] = useState("");
  const top = useRef<HTMLDivElement>(null);
  const show = useCallback((p: Place) => {
    setPlace(p);
    setQuery("");
    if (top.current) top.current.scrollTop = 0;
  }, []);
  const go = (p: Place) => {
    rememberPlace(p);
    show(p);
  };
  useEffect(() => onSettingsGoTo(show), [show]);
  const page = isPage(place) ? PAGES[place] : null;
  const searching = query.trim() !== "";
  // Inside a page: Esc (outside a text box or open menu) or the mouse's back button goes up.
  const up = page && !searching ? page.in : null;
  useEffect(() => {
    if (!up) return;
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const t = e.target as HTMLElement | null;
      if (t?.closest("input, textarea, select, [contenteditable], dialog, [role=menu], [role=dialog]") || document.querySelector("dialog[open]")) return;
      go(up);
    };
    const mouse = (e: MouseEvent) => {
      if (e.button !== 3) return;
      e.preventDefault();
      go(up);
    };
    window.addEventListener("keydown", key);
    window.addEventListener("mouseup", mouse);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("mouseup", mouse);
    };
  });
  const shown = (p: Place) => searching || place === p;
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
  const [askRamOff, setAskRamOff] = useState(false);
  const keepRam = useCallback(() => setAskRamOff(false), []);
  const [askMicOff, setAskMicOff] = useState(false);
  const keepMic = useCallback(() => setAskMicOff(false), []);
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
  // A quick download is over while it's still counting: the count goes on to 100 before
  // "is downloaded" takes its place.
  const updSize = useRef<number | null>(null);
  if (upd?.stage === "downloading") updSize.current = upd.total ?? null;
  else if (upd?.stage !== "ready") updSize.current = null;
  const updTotal = updSize.current;
  const updPct = useSmoothPct(updTotal ? (upd?.stage === "ready" ? 100 : ((upd?.downloaded ?? 0) / updTotal) * 100) : null);
  const updCounting = upd?.stage === "ready" && updPct != null && updPct < 100;
  const mb = (b: number) => (b / 1_000_000).toFixed(0);
  const updateLine = (() => {
    if (upd?.blocked && upd.error) return upd.error;
    switch (updCounting ? "downloading" : upd?.stage) {
      case "checking":
        return "Checking…";
      case "downloading":
        return updTotal
          ? `Downloading ${upd?.version}… ${mb(((updPct ?? 0) / 100) * updTotal)} of ${mb(updTotal)} MB (${updPct ?? 0}%)`
          : upd?.downloaded
            ? `Downloading ${upd.version}… ${mb(upd.downloaded)} MB`
            : `Downloading ${upd?.version}…`;
      case "ready":
        return `Version ${upd?.version} is downloaded. It installs when Hindsight restarts.`;
      case "available":
        return `Version ${upd?.version} is available.`;
      case "up-to-date":
        return "You're up to date.";
      case "error":
        return `Couldn't check: ${upd?.error}`;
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
  // A fine-tuned quality shows as the nearest named one.
  const preset = QUALITY_PRESETS.reduce((a, b) => (Math.abs(b[1] - s.quality) < Math.abs(a[1] - s.quality) ? b : a));
  const motion = s.animations || (s.reduceMotion ? "off" : "system");
  const accents = themeNow?.accent ? [{ id: "theme" as Accent, label: `${themeNow.label}'s own`, c: themeNow.accent }, ...ACCENTS] : ACCENTS;

  const pickFolder = async () => {
    const dir = await open({ directory: true, title: "Where should clips be saved?", defaultPath: s.clipsDir });
    if (typeof dir === "string") set({ clipsDir: dir });
  };
  // Rows that open a page make no sense among search results: the page's settings are right there.
  const row = (to: PageId, value: string) => !searching && <PageRow to={to} value={value} go={go} />;

  return (
    <div className="page settings-page" ref={top}>
      <div className="settings-head">
        <h1>Settings</h1>
        <label className="search settings-search">
          <Icon name="search" size={15} className="muted" />
          <input
            placeholder="Search settings"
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
      </div>
      {!searching && (
        <div className="settings-tabs" role="tablist" aria-label="Settings sections">
          {TABS.map(([id, label]) => {
            // Inside a page, its tab stays lit: that's where you are.
            const on = place === id || page?.in === id;
            return (
              <button key={id} role="tab" aria-selected={on} className={`settings-tab ${on ? "on" : ""}`} onClick={() => go(id)}>
                {label}
              </button>
            );
          })}
        </div>
      )}
      {page && !searching && (
        <div className="settings-crumb">
          <span className="settings-path" aria-label="You are here">
            <button className="settings-path-up" onClick={() => go(page.in)}>
              <Icon name="back" size={15} />
              {TABS.find(([id]) => id === page.in)?.[1]}
            </button>
            <span aria-hidden="true">›</span>
            <b>{page.title}</b>
          </span>
        </div>
      )}
      {searching && hits === 0 && <p className="muted settings-none">No setting matches “{query.trim()}”.</p>}
      <div className={`settings-grid${searching ? " searching" : ""}`} key={searching ? "search" : place} ref={gridRef}>
        <section className="group" hidden={!shown("recording")}>
          <h2>Recording</h2>
          <Switch
            label="Performance mode"
            note="Pauses the extras that work while you play. What you picked for each one is kept."
            help="Turning it on or off starts the replay buffer again if Split apps onto their own tracks is on."
            checked={!!s.performanceMode}
            onChange={(performanceMode) => set({ performanceMode })}
          />
          {s.performanceMode && !searching && (
            <div className="perf-lists">
              {(
                [
                  ["Paused", "pause", ["Auto clips", "Keys on clips", "Other apps on their own tracks", "Live score on your Discord status"]],
                  ["Still works", "check", ["Replay buffer and your save hotkey", "Game sound, mic and Discord", "The same picture quality", "Match details and Stats"]],
                ] as const
              ).map(([title, icon, items]) => (
                <div key={title}>
                  <small>{title}</small>
                  <ul>
                    {items.map((t) => (
                      <li key={t}>
                        <Icon name={icon} size={14} />
                        {t}
                      </li>
                    ))}
                  </ul>
                </div>
              ))}
            </div>
          )}
          <Switch label="Replay buffer" name="Replay buffer on" checked={s.bufferEnabled} onChange={(v) => set({ bufferEnabled: v })} />
          {!s.micEnabled && !searching && (
            <div className="mic-off">
              <span>Your mic isn't recorded.</span>
              <button type="button" className="btn small" onClick={() => set({ micEnabled: true })}>
                Turn on
              </button>
            </div>
          )}
          <ReplayLength value={s.bufferSeconds} onPick={(v) => set({ bufferSeconds: v })} />
          {s.bufferInRam && bufferEstimateMb(s) > 4000 && (
            <div className="err-text settings-warn">
              That's a lot of memory for one buffer. Consider a shorter replay, or turn off Keep the buffer in memory under more options.
            </div>
          )}
          <HotkeyInput label="Save clip hotkey" value={s.hotkey} onPick={(hk) => set({ hotkey: hk })} problem={hotkeyProblems.save} />
          <Switch
            label="Don't repeat the last clip"
            help="Saving again soon after a clip only keeps what's new, starting where the last clip ended. Saving again within 10 seconds makes the last clip longer instead. Auto clips work the same way. Off: every clip is full length."
            checked={s.noRepeatClips}
            onChange={(v) => set({ noRepeatClips: v })}
          />
          <RepeatPreview noRepeat={s.noRepeatClips} seconds={s.bufferSeconds} />
          <div className="setting">
            <span>
              <SettingLabel help="Higher means sharper but bigger files. Fine-tune it under more options.">Quality</SettingLabel>
              {preset[1] !== s.quality && <small>CQ {s.quality}</small>}
            </span>
            <Seg label="Quality" value={preset[1]} options={QUALITY_PRESETS.map(([name, cq]) => [cq, name] as const)} onPick={(quality) => set({ quality })} />
          </div>
          <FrameRate s={s} onPick={(fps) => set({ fps })} />
          <FpsPreview fps={s.fps} />
          <label className="setting">
            <span>
              <SettingLabel
                help={
                  <>
                    {MONITOR_MODE_HINT[s.monitorMode]}
                    {monitors.length > 0 && ` Found: ${monitors.map((m) => `${monitorLabel(m)} ${m.width}×${m.height}${m.primary ? " (main)" : ""}`).join(", ")}.`}
                  </>
                }
              >
                Which monitor
              </SettingLabel>
            </span>
            <Select className="select" value={s.monitorMode} onChange={(e) => set({ monitorMode: e.target.value as Settings["monitorMode"] })}>
              <option value="primary">Follow main display</option>
              <option value="cursor">Follow my cursor</option>
              <option value="fixed">Always one monitor</option>
            </Select>
          </label>
          {s.monitorMode === "fixed" && (
            <div className="setting sub">
              <span>Monitor</span>
              <div className="row">
                <button className="btn small" onClick={() => api.listMonitors().then(setMonitors).catch((e) => onError(errText(e)))}>
                  Refresh
                </button>
                <Select
                  className="select"
                  aria-label="Monitor"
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
              </div>
            </div>
          )}
          <MonitorsPreview monitors={monitors} mode={s.monitorMode} fixed={fixedScreen} />
          {row("auto", s.autoClips ? (s.performanceMode ? "Paused" : "On") : "Off")}
          <MoreOptions id="recording" searching={searching}>
            <label className="setting">
              <span>
                <SettingLabel
                  help={
                    <>
                      {enc ? `Recorded with ${enc.encoder}${enc.gpu ? ` on your ${enc.gpu}` : ""}. ` : ""}Auto picks the best one it has. AV1 needs
                      an RTX 40, a Radeon RX 7000, an Intel Arc or newer.
                    </>
                  }
                >
                  Encoder
                </SettingLabel>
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
                <SettingLabel help={resolutionHint}>Clip resolution</SettingLabel>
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
            <label className="setting">
              <span>
                <SettingLabel help="Lower = sharper and bigger. 20–26 is a good range.">Fine-tune quality: CQ {s.quality}</SettingLabel>
              </span>
              <Slider min={15} max={35} value={s.quality} aria-label="Quality" onValue={(v) => set({ quality: v })} />
            </label>
            {/* Turning memory off moves the buffer to the SSD and rewrites it non-stop: ask first. */}
            <Switch
              label="Keep the buffer in memory"
              name="Buffer in RAM"
              help={
                s.bufferInRam
                  ? `No SSD wear. Uses about ${bufferEstimateMb(s)} MB of memory (RAM) while gaming.`
                  : `Uses about ${bufferEstimateMb(s)} MB on disk and rewrites it constantly.`
              }
              checked={s.bufferInRam}
              onChange={(v) => (v ? set({ bufferInRam: true }) : setAskRamOff(true))}
            />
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
            <Switch
              label="Full recordings"
              help="A Record button (and hotkey) that records until you stop it, for whole matches. Off: no Record button, and its hotkey is left free for other apps."
              checked={s.recordingEnabled}
              onChange={(v) => set({ recordingEnabled: v })}
            />
            {s.recordingEnabled && (
              <HotkeyInput label="Start / stop recording hotkey" value={s.recordHotkey} onPick={(hk) => set({ recordHotkey: hk })} problem={hotkeyProblems.record} />
            )}
            {!!s.markHotkey && (
              <HotkeyInput
                label="Mark a moment hotkey"
                hint="Press it mid-game when something good happens. The next clip you save remembers the spot, and Montage's Find highlights picks it first."
                value={s.markHotkey}
                onPick={(hk) => set({ markHotkey: hk })}
                problem={hotkeyProblems.mark}
              />
            )}
            {row("area", `${s.captureArea ? "Part of the screen" : "Whole screen"}${s.cameraEnabled ? ", camera on" : ""}`)}
            <Switch label="Show mouse cursor in clips" name="Capture cursor" checked={s.drawCursor} onChange={(v) => set({ drawCursor: v })} />
            <Switch
              label="Show keys on clips"
              help="Notes when you press W, A, S, D, Q, E, Space and the two mouse buttons while a game is in front. Only those nine, and nothing outside games. Open the clip in Studio to see them in a corner, and save there to put them in the video (sharing it before that sends it without them). Nothing is ever drawn in the game. Off in VALORANT, League of Legends and TFT: Riot hasn't said if its anti-cheat minds. Needs an NVIDIA graphics card."
              note={s.showKeys && s.performanceMode && PAUSED}
              checked={s.showKeys ?? false}
              onChange={(v) => set({ showKeys: v })}
            />
            <Switch
              label="Record only the game"
              help="While a game fills your screen, clips show just the game's window, so notifications and windows on top of it stay out, and if you alt-tab, the clip keeps showing the game. Games in a window, and everything outside games, record the whole screen as before. Needs an NVIDIA graphics card."
              checked={s.recordGameOnly ?? false}
              onChange={(v) => set({ recordGameOnly: v })}
            />
            <Switch
              label="Hide my screen when I alt-tab"
              help={'While a fullscreen game is open but you\'re in something else on the recorded screen, clips, recordings and live streams freeze on the game\'s last picture, until you go back or close the game. The length and sound stay the same. With Record only the game on, the game stays in the clip instead, unless you minimize it. Needs an NVIDIA graphics card.'}
              checked={s.hideWhenAway ?? false}
              onChange={(v) => set({ hideWhenAway: v })}
            />
            <ScreenPreview cursor={s.drawCursor} gameOnly={s.recordGameOnly ?? false} hideAway={s.hideWhenAway ?? false} />
            <Switch
              label="Play a sound when a clip is saved"
              name="Save sound"
              help="A short chime when a clip or recording is saved, and a low tone if saving fails. Desktop audio records everything you hear, so the chime is also in later clips."
              checked={s.saveSound}
              onChange={(v) => set({ saveSound: v })}
            />
            {s.saveSound && (
              <div className="setting sub">
                <span>Sound</span>
                <SaveSoundPicker value={s.saveSoundKind || DEFAULT_SAVE_SOUND} onPick={(kind) => set({ saveSoundKind: kind })} />
              </div>
            )}
          </MoreOptions>
        </section>

        <AutoClipsSettings s={s} set={set} hidden={!shown("auto")} />

        <section className="group" hidden={!shown("area")}>
          <h2>Camera and recording area</h2>
          <CameraSettings s={s} set={set} native={!(enc && !enc.native)} Toggle={Toggle} />
          <div className="setting stacked">
            <span>
              <SettingLabel help="Record only part of the screen, like OBS. The preview only runs on this page.">Recording area</SettingLabel>
            </span>
            {place === "area" && !searching && (
              <RecordingArea
                area={s.captureArea}
                screen={screen}
                onSave={(a) => set({ captureArea: a })}
                camera={s.cameraEnabled ? { s, set } : undefined}
              />
            )}
          </div>
        </section>

        <section className="group" hidden={!shown("sound")}>
          <h2>Sound</h2>
          <Switch
            label="Desktop audio"
            help="Game and app sound from your default speakers or headset (track 1)."
            checked={s.desktopAudio}
            onChange={(v) => set({ desktopAudio: v })}
          />
          <Switch
            label="Microphone"
            help="Recorded on its own track (track 2), so you can turn it down later. Exports and Discord-size compresses mix the tracks into one so they play everywhere."
            checked={s.micEnabled}
            onChange={(v) => (v ? set({ micEnabled: true }) : setAskMicOff(true))}
          />
          {askMicOff && (
            <ConfirmDialog
              title="Stop recording your mic?"
              confirmLabel="Turn mic off"
              cancelLabel="Keep it on"
              danger
              onConfirm={() => {
                setAskMicOff(false);
                set({ micEnabled: false });
              }}
              onCancel={keepMic}
            >
              <p>Clips you save from now on won't have your voice, and it can't be added back to them later.</p>
            </ConfirmDialog>
          )}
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
              <div className="setting">
                <span>
                  <SettingLabel help="Louder or quieter than Windows gives it, for new clips and recordings. Changes apply straight away. You can still adjust each clip in the editor.">
                    Mic volume
                  </SettingLabel>
                </span>
                <span className="row" style={{ gap: 10, flex: "none" }}>
                  {s.micGainDb !== 0 && (
                    <button className="btn small" onClick={() => set({ micGainDb: 0 })}>
                      Reset
                    </button>
                  )}
                  <Slider aria-label="Mic volume" min={-20} max={20} step={0.5} value={s.micGainDb} onValue={(v) => set({ micGainDb: v })} style={{ width: 160 }} />
                  <span className="muted" style={{ fontSize: 12, minWidth: 54, textAlign: "right" }}>
                    {fmtDb(s.micGainDb)}
                  </span>
                </span>
              </div>
            </>
          )}
          {s.micEnabled && (
            <>
              <div className="setting">
                <span>
                  <SettingLabel help="Takes fan noise, hiss and most keyboard clicks out from between your words, in new clips and recordings. It can't be put back into them later. Your game and Discord aren't touched. If quiet words get cut with Remove most, turn Mic volume up or pick Remove some. For clips you already have, use Remove noise on the microphone track in Studio.">
                    Background noise
                  </SettingLabel>
                </span>
                <div className="seg" role="radiogroup" aria-label="Background noise">
                  {([["off", "Keep"], ["some", "Remove some"], ["most", "Remove most"]] as const).map(([v, text]) => (
                    <button key={v} role="radio" aria-checked={(s.micClean ?? "off") === v} className={(s.micClean ?? "off") === v ? "on" : ""} onClick={() => set({ micClean: v })}>
                      {text}
                    </button>
                  ))}
                </div>
              </div>
              <NoisePreview level={s.micClean ?? "off"} />
            </>
          )}
          <TracksPreview s={s} />
          <MoreOptions id="sound" searching={searching}>
            {s.desktopAudio && (
              <Switch
                label="Discord on its own track"
                help="Discord voice and sounds go to a separate track (track 3) and are left out of desktop audio, so in the editor you can mute your friends and keep the game, or the other way round. Exports and shares still mix everything together."
                checked={s.discordTrack}
                onChange={(v) => set({ discordTrack: v })}
              />
            )}
            {s.desktopAudio && (
              <Switch
                label="Split apps onto their own tracks"
                help="While you play, desktop audio is just the game, and other apps playing sound (Spotify, your browser…) each get a track, so in the Studio you can turn the music down and keep the game. The 3 apps that play the longest get a track each; any more share Other apps, so nothing is lost. Windows' own sounds (notifications) aren't recorded while this is on, and each app track adds about 1 MB per minute of clip. Needs an NVIDIA graphics card for now."
                note={s.splitApps && s.performanceMode && PAUSED}
                checked={!!s.splitApps}
                onChange={(splitApps) => set({ splitApps })}
              />
            )}
            {s.micEnabled && (
              <Switch label="Mono microphone" help="Your voice in both ears instead of one side." checked={s.micMono} onChange={(v) => set({ micMono: v })} />
            )}
          </MoreOptions>
        </section>

        <section className="group" hidden={!shown("storage")}>
          <h2>Storage</h2>
          <div className="setting">
            <span>
              <SettingLabel help="Clips from a detected game go in a folder named after it. Everything else goes in “Desktop”.">
                Clips folder
              </SettingLabel>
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
          <FileNameSetting s={s} set={set} />
          <div className="setting mp4-opts" role="radiogroup" aria-label="Save clips as">
            <span>Save clips as</span>
            {([
              [false, "MKV (recommended)", "Safest: a crash while saving doesn't ruin the clip. Studio can make an MP4 of any clip later."],
              [true, "MP4", "Saved as MKV first, then changed to MP4 right after. If that fails, you keep the MKV. Some phones and apps can't play AV1 or HEVC video, even as an MP4."],
            ] as const).map(([v, name, hint]) => (
              <label key={name} className="guide-opt">
                <input type="radio" name="save-as" checked={s.saveAsMp4 === v} onChange={() => set({ saveAsMp4: v })} />
                <span>
                  {name}
                  <small>{hint}</small>
                </span>
              </label>
            ))}
          </div>
          {s.recordingEnabled && (
            <div className="setting mp4-opts" role="radiogroup" aria-label="Save recordings as">
              <span>Save recordings as</span>
              {([
                [false, "MKV (recommended)", "Safest: a crash or power cut doesn't ruin it. Studio can make an MP4 of it later."],
                [true, "MP4 (not recommended)", "MP4 files are easier to corrupt: one that gets cut off can't be opened. Hindsight records in safe pieces and only makes the MP4 when you stop. If that fails, you get an MKV instead."],
              ] as const).map(([v, name, hint]) => (
                <label key={name} className="guide-opt">
                  <input type="radio" name="record-as" checked={s.recordAsMp4 === v} onChange={() => set({ recordAsMp4: v })} />
                  <span>
                    {name}
                    <small>{hint}</small>
                  </span>
                </label>
              ))}
            </div>
          )}
          <Switch
            label="Replace the original when I save an edit"
            name="Replace original on edit"
            help="Trims, crops and compresses overwrite the file. The old one goes to the Recycle Bin."
            checked={s.replaceOriginalOnEdit}
            onChange={(v) => set({ replaceOriginalOnEdit: v })}
          />
          {row("nas", s.nasDir ? "On" : "Off")}
          {row("import", "Medal, OBS, NVIDIA…")}
          <MoreOptions id="storage" searching={searching}>
            <FileNamePc s={s} set={set} />
            <BehindTheScenes s={s} set={set} Toggle={Toggle} />
            <div className="setting">
              <span>
                <SettingLabel help="They show under “Imported”. Clearing the list deletes no files.">Videos opened from other folders</SettingLabel>
                <small>{s.externalFiles.length === 1 ? "1 file" : `${s.externalFiles.length} files`}</small>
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
          </MoreOptions>
        </section>

        <LibrarySettings s={s} set={set} Toggle={Toggle} hidden={{ nas: !shown("nas"), import: !shown("import") }} />

        {!searching && (
          <section className="group" hidden={!shown("connections")}>
            <h2>Connections</h2>
            {row("share", s.uploadHost === "discord" ? "Discord" : hostLabel(s.uploadHost))}
            {row("discord", s.discordPresence || s.discordListening ? "Status on" : "Status off")}
            {row("stream", s.liveEnabled ? "On" : "Off")}
            {row("stats", s.streamers ? "On" : "Off")}
            {row("streamers", !s.streamers ? "Off" : "Twitch, Kick")}
            {row("deck", "")}
          </section>
        )}
        <SharingSettings s={s} set={set} Toggle={Toggle} hidden={{ share: !shown("share"), discord: !shown("discord") }} onDiscord={() => go("discord")} onError={onError} lastGame={clips?.find((c) => c.folder && c.folder !== "Desktop")?.folder} />
        <section className="group" hidden={!shown("stream")}>
          <h2>Live streaming <span className="beta-tag" title="Live streaming is in beta: it hasn't been tested much yet">BETA</span></h2>
          <Switch
            label="Live streaming"
            help={
              s.liveEnabled
                ? `Live is in the sidebar, Go live in the status bar, and ${s.streamHotkey || "the hotkey"} goes live.`
                : "Adds Live to the sidebar, Go live to the status bar, and the Go live hotkey. Off until you need it."
            }
            checked={!!s.liveEnabled}
            onChange={(v) => set({ liveEnabled: v })}
          />
          {s.liveEnabled && (
            <>
              <StreamSetup settings={s} update={update} />
              <HotkeyInput label="Go live / end stream hotkey" value={s.streamHotkey ?? ""} onPick={(hk) => set({ streamHotkey: hk })} problem={hotkeyProblems.stream} />
            </>
          )}
        </section>
        <StreamerSettings s={s} set={set} Toggle={Toggle} hidden={{ stats: !shown("stats"), streamers: !shown("streamers") }} onError={onError} />
        <section className="group" hidden={!shown("deck")}>
          <h2>Stream Deck &amp; other tools</h2>
          <div className="setting">
            <span>
              <SettingLabel help="Buttons for Save clip, Record (lights up red), Replay buffer and Quality.">Hindsight plugin for Stream Deck</SettingLabel>
            </span>
            <button
              className="btn small"
              onClick={() =>
                openUrl("https://github.com/aattiaibrahim/hindsight/releases/latest/download/Hindsight.streamDeckPlugin").catch((e) => onError(errText(e)))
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

        <section className="group" hidden={!shown("look")}>
          <h2>Look</h2>
          <ThemeCards list={MAIN_THEMES} label="Theme" s={s} set={set} />
          <div className="setting">
            <span>
              Accent colour
              <small>
                {accents.find((a) => a.id === s.accent)?.label ?? (parseHex(s.accent) ? "Your own colour" : "Windows blue")}
                {s.accent === "system" ? ": changes when you change your accent colour in Windows" : ""}
              </small>
            </span>
            <div className="swatches" role="radiogroup" aria-label="Accent colour">
              {accents.map((a) => (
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
          <OwnAccent accent={s.accent} onPick={(accent) => set({ accent })} />
          <div className="setting">
            <span>
              <SettingLabel help="How big clips are in your clip lists. The − and + above the clips, or Ctrl + and Ctrl − in a clip list, change it too.">Clip size</SettingLabel>
            </span>
            <Seg label="Clip size" value={clipSizeOf(s.clipSize).id} options={CLIP_SIZES.map((c) => [c.id, c.label] as const)} onPick={(clipSize) => set({ clipSize })} />
          </div>
          {shown("look") && !searching && <ClipSizePreview size={clipSizeOf(s.clipSize).id} clips={clips} />}
          {!searching && <h3 className="settings-sub">When a clip opens</h3>}
          <Switch
            label="Show editing tools when a clip opens"
            help="On: the Studio opens with its side panel (trim, share, match lobby) showing. Off: it opens in focus view with a bigger video. T switches either way."
            checked={!!s.showStudioTools}
            onChange={(showStudioTools) => set({ showStudioTools })}
          />
          <Switch
            label="Show audio tracks when a clip opens"
            help="Off: in Studio and Montage they stay folded under the timeline until you open the Audio tracks bar."
            checked={!!s.showAudioControls}
            onChange={(showAudioControls) => set({ showAudioControls })}
          />
          <StudioPreview tools={!!s.showStudioTools} audio={!!s.showAudioControls} />
          {!searching && <h3 className="settings-sub">Previews</h3>}
          <Switch
            label="Play clips when you point at them"
            help="Rest the mouse on a clip and it plays in its picture, without sound. It stops while you're in a game."
            checked={s.hoverPlay ?? true}
            onChange={(v) => set({ hoverPlay: v })}
          />
          <Switch
            label="Pause previews while a game is open"
            help="The Live and recording-area previews stop while a game runs, even behind Hindsight, so the game gets your graphics card. Show anyway turns one back on. Turn this off to always show them."
            checked={s.pausePreviewInGame ?? true}
            onChange={(v) => set({ pausePreviewInGame: v })}
          />
          <PlayingPreview hover={s.hoverPlay ?? true} pause={s.pausePreviewInGame ?? true} />
          <MoreOptions id="look" searching={searching}>
            <div className="setting">
              <span>
                <SettingLabel help="Icons only: each one's name shows when you point at it.">Sidebar</SettingLabel>
              </span>
              <Seg
                label="Sidebar"
                value={s.sidebar === "icons" ? "icons" : "names"}
                options={[["names", "Names"], ["icons", "Icons only"]]}
                onPick={(sidebar) => set({ sidebar })}
              />
            </div>
            <div className="setting">
              <span>Sidebar icons</span>
              <Seg
                label="Sidebar icons"
                value={s.iconStyle ?? "plain"}
                options={[["plain", "Plain"], ["color", "Coloured"], ["tiles", "Tiles"], ["accent", "Accent"]]}
                onPick={(iconStyle) => set({ iconStyle })}
              />
            </div>
            <SidebarPreview iconsOnly={s.sidebar === "icons"} icons={s.iconStyle ?? "plain"} />
            <div className="setting">
              <span>
                <SettingLabel help="Follow Windows uses Windows' Animation effects setting. On keeps them in Hindsight even when Windows has them off. Off: no fades, slides or hover effects.">
                  Animations
                </SettingLabel>
              </span>
              <Seg
                label="Animations"
                value={motion}
                options={[["system", "Follow Windows"], ["on", "On"], ["off", "Off"]]}
                onPick={(v) => set({ animations: v, reduceMotion: v === "off" })}
              />
            </div>
            <MotionPreview />
            <div className="setting stacked">
              <span>More themes</span>
              <ThemeCards list={OLDER_THEMES} label="More themes" s={s} set={set} />
              <span>
                <small>From code editors</small>
              </span>
              <ThemeCards list={EDITOR_THEMES} label="Editor themes" s={s} set={set} />
            </div>
          </MoreOptions>
          <CustomThemeSetting s={s} set={set} />
        </section>

        <section className="group" hidden={!shown("app")}>
          <h2>App</h2>
          <Switch label="Launch with Windows" checked={s.launchOnStartup} onChange={(v) => set({ launchOnStartup: v })} />
          <Switch
            label="Start in the tray when launched with Windows"
            name="Start in tray"
            help="The replay buffer still starts right away."
            checked={s.startMinimized}
            onChange={(v) => set({ startMinimized: v })}
          />
          <Switch
            label="Update automatically"
            help="Downloads in the background and installs when Hindsight closes. Never restarts on its own during a recording or while a game is open."
            checked={s.autoUpdate}
            onChange={(v) => set({ autoUpdate: v })}
          />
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
          {row("about", "Diagnostics, log, feedback")}
          <MoreOptions id="app" searching={searching}>
            <Switch
              label="Test updates"
              help="Get each new version first, before everyone else, to try it out. Everyone else gets it only once it's approved. Leave off unless you test Hindsight."
              checked={!!s.testUpdates}
              onChange={(v) => set({ testUpdates: v })}
            />
            <Switch
              label="Benchmark mode"
              help="Shows the Performance page, which measures how much FPS Hindsight, OBS, NVIDIA Instant Replay and Medal cost your game."
              checked={s.benchmarkMode}
              onChange={(v) => set({ benchmarkMode: v })}
            />
          </MoreOptions>
        </section>
        <About
          version={upd?.current ?? null}
          hidden={!shown("about")}
          logSetting={
            <div className="setting">
              <span>
                <SettingLabel help="Keeps a local log of app activity, errors and navigation so problems can be traced after a restart. Diagnostics reports include recent logs, system details, relevant running apps and available Windows crash details.">
                  Detailed log
                </SettingLabel>
              </span>
              <span className="row" style={{ gap: 8, flexWrap: "nowrap", flexShrink: 0, flexGrow: 0 }}>
                <button className="btn small" onClick={() => api.openLogFolder().catch(() => {})}>
                  Open folder
                </button>
                <Toggle label="Detailed log" checked={s.detailedLog} onChange={(v) => set({ detailedLog: v })} />
              </span>
            </div>
          }
        />
      </div>
    </div>
  );
}
