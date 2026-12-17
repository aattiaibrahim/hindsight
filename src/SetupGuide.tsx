import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { Settings } from "./api";
import { HotkeyInput, QUALITY_PRESETS, ReplayLength, Seg, Toggle, useHotkeyProblems } from "./SettingsView";

const STEPS = ["Where", "Recording", "Auto clips", "Sharing", "Done"] as const;

/** Shows the hotkey the way people read it ("Alt+F10"). */
const keyText = (hk: string) => hk.replace(/\+/g, " + ") || "no key yet";

/**
 * The first-run setup guide: five short steps over the main features, each saved as soon as
 * it's picked. Shown once, to new installs only; Skip or Finish turns it off for good.
 */
export function SetupGuide({ settings: s, update }: { settings: Settings; update: (p: Partial<Settings>) => void }) {
  const [step, setStep] = useState(0);
  const hotkeyProblems = useHotkeyProblems();
  const box = useRef<HTMLDivElement>(null);
  const done = () => update({ setupGuide: false });
  const preset = QUALITY_PRESETS.reduce((a, b) => (Math.abs(b[1] - s.quality) < Math.abs(a[1] - s.quality) ? b : a));
  const last = step === STEPS.length - 1;

  // Each step starts at its title, for keyboard and screen reader users.
  useEffect(() => {
    box.current?.querySelector<HTMLElement>("h2")?.focus();
  }, [step]);

  const pickFolder = async () => {
    const dir = await open({ directory: true, title: "Where should clips be saved?", defaultPath: s.clipsDir });
    if (typeof dir === "string") update({ clipsDir: dir });
  };

  const row = (title: string, hint: string | null, control: React.ReactNode) => (
    <div className="guide-opt">
      <span>
        {title}
        {hint && <small>{hint}</small>}
      </span>
      {control}
    </div>
  );
  const toggle = (title: string, hint: string | null, checked: boolean, onChange: (v: boolean) => void) => (
    <label className="guide-opt">
      <span>
        {title}
        {hint && <small>{hint}</small>}
      </span>
      <Toggle label={title} checked={checked} onChange={onChange} />
    </label>
  );

  const pages: [string, string, React.ReactNode][] = [
    [
      "Where should clips go?",
      "Hindsight saves every clip here. Pick a drive with room to spare.",
      <>
        {row(
          "Clips folder",
          s.clipsDir,
          <button className="btn small" onClick={pickFolder}>
            Change…
          </button>,
        )}
        {toggle("Start with Windows", "Ready before you open a game", s.launchOnStartup, (v) => update({ launchOnStartup: v }))}
      </>,
    ],
    [
      "How should Hindsight record?",
      "It keeps the last few minutes in memory, so you can save what just happened.",
      <>
        <div className="guide-opt guide-hotkey">
          <ReplayLength value={s.bufferSeconds} onPick={(v) => update({ bufferSeconds: v })} />
        </div>
        <div className="guide-opt guide-hotkey">
          <HotkeyInput label="Save a clip" hint="Press it in any game" value={s.hotkey} onPick={(hk) => update({ hotkey: hk })} problem={hotkeyProblems.save} />
        </div>
        {row(
          "Quality",
          "Higher looks sharper and makes bigger files",
          <Seg label="Quality" value={preset[1]} options={QUALITY_PRESETS.map(([name, cq]) => [cq, name] as const)} onPick={(quality) => update({ quality })} />,
        )}
        {toggle("Play a sound when a clip saves", null, s.saveSound, (v) => update({ saveSound: v }))}
      </>,
    ],
    [
      "Clip your best plays by itself?",
      "In Valorant and League, Hindsight can save your kills, multikills and aces for you, with nothing to press.",
      <>
        {toggle("Auto clips", "They wait on the Auto clips page; keep the ones you like", !!s.autoClips, (v) => update({ autoClips: v }))}
        {row(
          "What to save",
          null,
          <Seg
            label="What to save"
            value={s.autoMin ?? "double"}
            options={[
              ["kill", "Every kill"],
              ["double", "Doubles +"],
              ["triple", "Triples +"],
              ["ace", "Aces"],
            ]}
            onPick={(autoMin) => update({ autoMin })}
          />,
        )}
      </>,
    ],
    [
      "Show and share",
      "Turn on what you'd like. Each can be set up later too.",
      <>
        {toggle("Show what you're playing on Discord", "Your Discord status shows the game and Hindsight", !!s.discordPresence, (v) => update({ discordPresence: v }))}
        {toggle(
          "Find streamers in your matches",
          "See which players were streaming. Needs a Twitch sign-in in Settings → Connections",
          !!s.streamers,
          (v) => update({ streamers: v }),
        )}
        <p className="guide-note">Have a NAS? Copy clips to it from Settings → Storage → NAS.</p>
      </>,
    ],
    [
      "You're set",
      "Hindsight is recording in the background. In any game, press your key to save what just happened.",
      <div className="guide-done">
        <span className="guide-key">{keyText(s.hotkey)}</span>
        <small>Everything here can be changed later in Settings.</small>
      </div>,
    ],
  ];
  const [title, sub, body] = pages[step];

  return (
    <div className="modal-backdrop guide-backdrop">
      <div
        ref={box}
        className="modal guide"
        role="dialog"
        aria-modal="true"
        aria-labelledby="guide-title"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            done();
          }
        }}
      >
        <div className="guide-top">
          <b>Welcome to Hindsight</b>
          {!last && (
            <button className="btn ghost small" onClick={done}>
              Skip setup
            </button>
          )}
        </div>
        <ol className="guide-steps" aria-label={`Step ${step + 1} of ${STEPS.length}`}>
          {STEPS.map((name, i) => (
            <li key={name} className={i <= step ? "on" : undefined} aria-current={i === step ? "step" : undefined}>
              <i />
              <span>{name}</span>
            </li>
          ))}
        </ol>
        <h2 id="guide-title" tabIndex={-1}>
          {title}
        </h2>
        <p className="guide-sub">{sub}</p>
        <div className="guide-body">{body}</div>
        <div className="guide-foot">
          {step > 0 ? (
            <button className="btn ghost" onClick={() => setStep(step - 1)}>
              ← Back
            </button>
          ) : (
            <span />
          )}
          <button className="btn primary" onClick={() => (last ? done() : setStep(step + 1))}>
            {last ? "Start using Hindsight" : "Next"}
          </button>
        </div>
      </div>
    </div>
  );
}
