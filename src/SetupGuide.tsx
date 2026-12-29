import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { api, errText, fmtSize, FoundFolder, Settings } from "./api";
import { MedalSetting } from "./MedalImport";
import { HotkeyInput, QUALITY_PRESETS, ReplayLength, Seg, Toggle, useHotkeyProblems } from "./SettingsView";

const STEPS = ["Where", "Old clips", "Recording", "Auto clips", "Sharing", "Done"] as const;

/** Shows the hotkey the way people read it ("Alt+F10"). */
const keyText = (hk: string) => hk.replace(/\+/g, " + ") || "no key yet";

/** The same folder, or one inside the other. */
const overlaps = (a: string, b: string) => {
  const [x, y] = [a, b].map((p) => p.toLowerCase().replace(/\\+$/, "") + "\\");
  return x.startsWith(y) || y.startsWith(x);
};

/** A folder with its clips counted, or null if it has none. */
async function counted(path: string, label?: string): Promise<FoundFolder | null> {
  const plan = await api.planImport(path, true);
  return plan.count ? { path, label: label ?? plan.label, drive: path.slice(0, 2), clips: plan.count, bytes: plan.bytes, shown: false } : null;
}

/** Clip folders on the drives, and where the recorders on this PC say they save. */
async function findOldClips(): Promise<FoundFolder[]> {
  const found = await api.findClipFolders();
  for (const r of await api.recorderClipFolders().catch(() => [])) {
    if (!r.exists || found.some((f) => overlaps(f.path, r.path))) continue;
    const f = await counted(r.path, r.label).catch(() => null);
    if (f) found.push(f);
  }
  return found.filter((f) => !f.shown);
}

/** One folder after another, in the background (the status bar shows it, with Stop). */
async function copyOldClips(paths: string[], onToast: (text: string, error?: boolean) => void) {
  for (const p of paths) {
    try {
      const o = await api.importFolder(p, true);
      if (o.failed.length) onToast(`${o.failed.length} from ${p} couldn't be copied: ${o.failed[0][1]}`, true);
      if (o.stopped) return;
    } catch (e) {
      onToast(errText(e), true);
    }
  }
}

/**
 * The first-run setup guide: six short steps over the main features, each saved as soon as
 * it's picked. Shown once, to new installs only; Skip or Finish turns it off for good.
 */
export function SetupGuide({
  settings: s,
  update,
  onToast,
}: {
  settings: Settings;
  update: (p: Partial<Settings>) => void;
  onToast: (text: string, error?: boolean) => void;
}) {
  const [step, setStep] = useState(0);
  const hotkeyProblems = useHotkeyProblems();
  const box = useRef<HTMLDivElement>(null);
  const done = () => update({ setupGuide: false });
  const preset = QUALITY_PRESETS.reduce((a, b) => (Math.abs(b[1] - s.quality) < Math.abs(a[1] - s.quality) ? b : a));
  const last = step === STEPS.length - 1;

  // Old clips: looked for when that step opens, again if the clips folder changed since.
  const [old, setOld] = useState<FoundFolder[] | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [added, setAdded] = useState<string[]>([]);
  const [copy, setCopy] = useState(false);
  const [oldNote, setOldNote] = useState<string | null>(null);
  const lookedFor = useRef<string | null>(null);
  const onOld = STEPS[step] === "Old clips";
  useEffect(() => {
    if (!onOld || lookedFor.current === s.clipsDir) return;
    const dir = (lookedFor.current = s.clipsDir);
    setOld(null);
    setOldNote(null);
    findOldClips()
      .catch((e) => {
        setOldNote(errText(e));
        return [];
      })
      .then((f) => {
        if (lookedFor.current !== dir) return;
        setOld(f);
        // Only what's surely a recorder's: a folder of other videos is yours to tick.
        setPicked(f.filter((x) => /^(medal|nvidia|obs|outplayed)/i.test(x.label)).map((x) => x.path));
      });
  }, [onOld, s.clipsDir]);
  const chosen = onOld ? (old ?? []).filter((f) => picked.includes(f.path) && !added.includes(f.path)) : [];
  const chosenClips = chosen.reduce((n, f) => n + f.clips, 0);
  const clipsText = `${chosenClips.toLocaleString()} clip${chosenClips === 1 ? "" : "s"}`;
  const addOther = async () => {
    const dir = await open({ directory: true, title: "Pick a folder with clips" });
    if (typeof dir !== "string") return;
    if ([s.clipsDir, ...(s.nasDir ? [s.nasDir] : []), ...(old ?? []).map((f) => f.path)].some((p) => overlaps(p, dir))) return setOldNote("That folder is already covered.");
    setOldNote(null);
    try {
      const f = await counted(dir);
      if (!f) return setOldNote("No clips in that folder.");
      setOld((l) => [...(l ?? []), f]);
      setPicked((l) => [...l, f.path]);
    } catch (e) {
      setOldNote(errText(e));
    }
  };
  const next = () => {
    if (last) return done();
    const paths = chosen.map((f) => f.path);
    if (paths.length) {
      if (copy) void copyOldClips(paths, onToast);
      else update({ linkedFolders: [...s.linkedFolders, ...paths] });
      setAdded((l) => [...l, ...paths]);
    }
    setStep(step + 1);
  };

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
      "Bring your old clips along?",
      "Clips from Medal, NVIDIA, OBS and other recorders can be in Hindsight too.",
      <>
        {!old && <p className="guide-note" role="status">Looking for clips on your drives…</p>}
        {old?.length === 0 && <p className="guide-note" role="status">No clip folders found on your drives.</p>}
        {!!old?.length && (
          <div className="guide-list">
            {old.map((f) => (
              <label key={f.path} className="guide-opt">
                <input
                  type="checkbox"
                  checked={picked.includes(f.path) || added.includes(f.path)}
                  disabled={added.includes(f.path)}
                  onChange={(e) => setPicked((l) => (e.target.checked ? [...l, f.path] : l.filter((p) => p !== f.path)))}
                />
                <span>
                  {f.label}
                  <small>{f.path}</small>
                </span>
                <small className="guide-size">{added.includes(f.path) ? "Added" : `${f.clips.toLocaleString()} clip${f.clips === 1 ? "" : "s"}, ${fmtSize(f.bytes)}`}</small>
              </label>
            ))}
          </div>
        )}
        {old && row("Somewhere else?", null, <button className="btn small" onClick={addOther}>Add folder…</button>)}
        {oldNote && <p className="guide-note" role="status">{oldNote}</p>}
        <div className="guide-medal">
          <MedalSetting />
        </div>
        {chosen.length > 0 && (
          <>
            <div className="guide-how" role="radiogroup" aria-label="How to add them">
              {([
                [false, "Show them where they are", "Instant, uses no extra space"],
                [true, "Copy them into Hindsight", "The originals stay put"],
              ] as const).map(([v, name, hint]) => (
                <label key={name} className="guide-opt">
                  <input type="radio" name="old-how" checked={copy === v} onChange={() => setCopy(v)} />
                  <span>
                    {name}
                    <small>{hint}</small>
                  </span>
                </label>
              ))}
            </div>
            {copy && (
              <p className="guide-note">
                Copies in the background, using {fmtSize(chosen.reduce((n, f) => n + f.bytes, 0))}. It waits while a game is open.
              </p>
            )}
          </>
        )}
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
      "In League of Legends, Counter-Strike 2, Rainbow Six Siege and Fortnite, Hindsight can save your kills, multikills and aces for you, and in Teamfight Tactics your wins, 3-star units and late knockouts, with nothing to press.",
      <>
        {toggle("Auto clips", "They wait on the Auto clips page; keep the ones you like", !!s.autoClips, (v) => update({ autoClips: v }))}
        {row(
          "Kills to save",
          null,
          <Seg
            label="Kills to save"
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
        {toggle("Show what you're playing on Discord", "Your Discord status shows the game, the song you're listening to and Hindsight", !!s.discordPresence, (v) => update({ discordPresence: v, discordListening: v }))}
        {toggle(
          "Show match stats with your clips",
          "The score, both teams, and a Stats page. Valorant also needs a free key, in Settings → Connections → Match stats",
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
          // Not from Medal's clip picker, which opens on top of this.
          if (e.key === "Escape" && box.current?.contains(e.target as Node)) {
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
          <button className="btn primary" onClick={next}>
            {last ? "Start using Hindsight" : chosen.length ? `${copy ? "Copy" : "Add"} ${clipsText}` : "Next"}
          </button>
        </div>
      </div>
    </div>
  );
}
