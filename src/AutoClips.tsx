import { GameIcon } from "./GameIcon";
import { listen } from "@tauri-apps/api/event";
import { Skull, Swords } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { flushSync } from "react-dom";
import { slide, snapshot } from "./activity";
import { api, AutoClip, fmtDuration, fmtSize, PAUSED, Settings } from "./api";
import { daysLeft } from "./autoClipDays";
import { HoverPreview } from "./ClipPreview";
import { canFly, flyToClips, spotOf, stillOf } from "./flyToClips";
import { Icon } from "./icons";
import { SettingLabel } from "./SettingLabel";
import { LookTabs } from "./LookTabs";
import { LeadPreview } from "./SettingPreviews";
import { useTitles } from "./titles";
import { useContinues } from "./continues";

/** The auto clips waiting to be kept or deleted, newest first (null until first read). */
export function useAutoClips() {
  const [list, setList] = useState<AutoClip[] | null>(null);
  const refresh = useCallback(
    () =>
      api
        .autoClips()
        .then((l) => {
          if (!document.querySelector(".auto-card")) return setList(l);
          // The page is open: the clips that stay slide into place.
          const before = snapshot();
          flushSync(() => setList(l));
          slide(before);
        })
        .catch(() => setList((l) => l ?? [])),
    [],
  );
  useEffect(() => {
    void refresh();
    const a = listen("auto-clips-changed", () => void refresh());
    window.addEventListener("focus", refresh);
    return () => {
      a.then((f) => f());
      window.removeEventListener("focus", refresh);
    };
  }, [refresh]);
  return [list, refresh] as const;
}

const when = (ms: number) => {
  const d = new Date(ms);
  const day = new Date();
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  if (d.toDateString() === day.toDateString()) return `Today, ${time}`;
  day.setDate(day.getDate() - 1);
  if (d.toDateString() === day.toDateString()) return `Yesterday, ${time}`;
  return `${d.toLocaleDateString(undefined, { month: "short", day: "numeric" })}, ${time}`;
};

type Toast = (text: string, err?: boolean, sub?: string, action?: { label: string; run: () => void }) => void;

/** What became of the clips you kept: where each one is now, and why one couldn't be. */
/** Where a moment is along a card's picture, kept clear of its edges for the pin. */
const at = (t: number, len: number) => `${Math.min(96, Math.max(4, (t / len) * 100))}%`;

export type Kept = { kept: { clip: AutoClip; path: string }[]; failed: string };

/** Clips saved by themselves: keep the good ones (they move to Clips), delete the rest. */
export function AutoClipsPage({
  list,
  settings,
  onKeep,
  onDelete,
  onToast,
  onOpen,
  onSettings,
}: {
  list: AutoClip[] | null;
  settings: Settings;
  onKeep: (clips: AutoClip[]) => Promise<Kept>;
  onDelete: (clips: AutoClip[]) => Promise<void>;
  onToast: Toast;
  onOpen: (path: string) => void;
  onSettings: () => void;
}) {
  const titles = useTitles();
  const continuesOf = useContinues();
  const [busy, setBusy] = useState(false);
  const days = settings.autoDays ?? 7;

  const keep = async (clips: AutoClip[]) => {
    setBusy(true);
    // The ones on screen (a few of them) fly into Clips once they're there.
    const shown = canFly()
      ? clips
          .map((c) => ({ path: c.path, el: document.querySelector(`.auto-card[data-path="${CSS.escape(c.path)}"] .auto-thumb`) }))
          .filter((x): x is { path: string; el: Element } => !!x.el)
          .map((x) => ({ path: x.path, from: spotOf(x.el), el: x.el }))
          .filter((x) => x.from.top < window.innerHeight && x.from.top + x.from.height > 0)
          .slice(0, 6)
          .map((x) => ({ path: x.path, from: x.from, picture: stillOf(x.el) }))
      : [];
    const { kept, failed } = await onKeep(clips);
    const n = kept.length;
    const flying = shown.filter((x) => kept.some((k) => k.clip.path === x.path));
    const flew = flying.map((x, i) => flyToClips(x.from, x.picture, { plus: i === flying.length - 1 ? n : 0, delay: i * 70 }));
    if (n && !flew.some(Boolean))
      onToast(n === 1 ? "Kept: it's in Clips now" : `Kept ${n} clips: they're in Clips now`, false, undefined, n === 1 ? { label: "Open", run: () => onOpen(kept[0].path) } : undefined);
    if (failed) onToast("Couldn't keep every clip", true, failed);
    setBusy(false);
  };

  const remove = async (clips: AutoClip[]) => {
    setBusy(true);
    await onDelete(clips);
    setBusy(false);
  };

  return (
    <div className="page">
      <div className="auto-head">
        <LookTabs id="auto" />
        {!!list?.length && (
          <>
            <button className="btn small" disabled={busy} onClick={() => void keep(list)}>
              Keep all
            </button>
            <button className="btn small" disabled={busy} onClick={() => void remove(list)}>
              Delete all
            </button>
          </>
        )}
        <button className="btn small" onClick={onSettings}>
          Settings
        </button>
      </div>
      <p className="muted auto-lead">
        Kept clips move to Clips{settings.nasDir ? " and copy to your NAS" : ""}. {days ? `The rest go to the Recycle Bin after ${days} days.` : "The rest stay here until you delete them."}
      </p>
      {list && !list.length && (
        <div className="empty">
          <strong>{!settings.autoClips ? "Auto clips are off" : settings.performanceMode ? "Auto clips are paused" : "Nothing waiting"}</strong>
          <span>{settings.autoClips && settings.performanceMode ? "Performance mode is on. Turn it off in Settings → Recording to save your best moments again." : settings.autoClips ? "Your League of Legends, Counter-Strike 2, Rainbow Six Siege and Fortnite kills and best Teamfight Tactics moments show up here as you play." : "Turn them on in Settings and your League of Legends, Counter-Strike 2, Rainbow Six Siege and Fortnite kills and best Teamfight Tactics moments save by themselves."}</span>
        </div>
      )}
      <div className="grid auto-grid">
        {list?.map((c) => {
          const left = daysLeft(c.savedMs, days, Date.now());
          const title = titles.of(c.path) || c.title;
          return (
            <div className="auto-card" key={c.path} data-path={c.path}>
              <div className="auto-thumb">
                <HoverPreview path={c.path} onOpen={() => onOpen(c.path)} />
                {c.seconds > 0 && <span className="auto-len">{fmtDuration(c.seconds)}</span>}
                {continuesOf(c.path) && (
                  <span className="src-tag continues-tag auto-continues" title={`Saved soon after "${continuesOf(c.path)}": this clip starts where that one ended`}>
                    Continues {continuesOf(c.path)}
                  </span>
                )}
                {c.kills.length > 0 && (
                  <span className="auto-kills-count">
                    <Swords size={12} strokeWidth={2} aria-hidden="true" />
                    {c.kills.length === 1 ? "1 kill" : `${c.kills.length} kills`}
                  </span>
                )}
                {c.death != null && (
                  <span className="auto-kills-count death">
                    <Skull size={12} strokeWidth={2} aria-hidden="true" />
                    Death
                  </span>
                )}
                {/* Each kill, numbered, and the fight between the first and last: as on Studio's timeline. */}
                {c.seconds > 0 && (
                  <span className="auto-bar" aria-hidden="true">
                    {c.kills.length > 1 && (
                      <b style={{ left: at(c.kills[0], c.seconds), width: `calc(${at(c.kills[c.kills.length - 1], c.seconds)} - ${at(c.kills[0], c.seconds)})` }} />
                    )}
                    {[...c.kills].sort((x, y) => x - y).map((k, i) => (
                      <i key={i} style={{ left: at(k, c.seconds) }}>
                        <em>{i + 1}</em>
                      </i>
                    ))}
                    {c.death != null && (
                      <i style={{ left: at(c.death, c.seconds) }}>
                        <em><Skull size={12} strokeWidth={2} aria-hidden="true" /></em>
                      </i>
                    )}
                  </span>
                )}
              </div>
              <div className="card-title" title={`${c.folder}: ${title}`}>
                <GameIcon name={c.folder} size={16} />
                {title}
              </div>
              <div className="card-meta">
                {when(c.savedMs)} · {fmtSize(c.size)}
                {left !== null && ` · ${left}`}
              </div>
              <div className="row">
                <button className="btn primary small" disabled={busy} onClick={() => void keep([c])}>
                  Keep
                </button>
                <button className="btn small" disabled={busy} onClick={() => void remove([c])}>
                  Delete
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

function Choice<T extends string | number>({ label, value, options, onPick }: { label: string; value: T; options: readonly (readonly [T, string])[]; onPick: (v: T) => void }) {
  return (
    <div className="seg" role="radiogroup" aria-label={label}>
      {options.map(([v, text]) => (
        <button key={String(v)} role="radio" aria-checked={value === v} className={value === v ? "on" : ""} onClick={() => onPick(v)}>
          {text}
        </button>
      ))}
    </div>
  );
}

/** Settings → Recording → Auto clips. */
export function AutoClipsSettings({ s, set, hidden }: { s: Settings; set: (p: Partial<Settings>) => void; hidden: boolean }) {
  return (
    <section className="group" hidden={hidden}>
      <h2>Auto clips</h2>
      <label className="setting">
        <span>
          <SettingLabel help="The game itself tells Hindsight about them, and they're saved from your replay buffer to look through after the match. If Counter-Strike 2 is open when you turn this on, restart it. Siege's kills are read from its match replay as each round ends, so keep Match Replay on in Siege's options. Fortnite's come from its replay too: keep Record Replays on in its settings. TFT doesn't say who knocked a player out, so some of those may be someone else's.">Save my best moments by themselves</SettingLabel>
          <small>League of Legends, Counter-Strike 2, Rainbow Six Siege and Fortnite: your kills. Teamfight Tactics: wins, 3-star units, and knockouts in fights you win once 3 or fewer players are left.</small>
          {s.autoClips && s.performanceMode && <small>{PAUSED}</small>}
        </span>
        <input type="checkbox" className="switch" aria-label="Auto clips" checked={!!s.autoClips} onChange={(e) => set({ autoClips: e.target.checked })} />
      </label>
      {s.autoClips && (
        <>
          {!s.bufferEnabled && (
            <p className="err-text auto-warn">
              <Icon name="warn" size={14} /> Your replay buffer is off, so there's nothing to save them from. Turn on Replay buffer in Settings → Recording.
            </p>
          )}
          <div className="setting">
            <span>
              <SettingLabel help={<>In League of Legends, kills close together are one clip, and aces count when you got at least one of the kills. In Counter-Strike 2 and Rainbow Six Siege your kills in a round count together, and an ace is the whole enemy team; modes without rounds, like Deathmatch, aren't clipped. In Fortnite, knocks and eliminations up to 15 seconds apart are one clip, and Aces means 5 or more. Teamfight Tactics isn't affected.</>}>Kills to save</SettingLabel>
            </span>
            <Choice
              label="Kills to save"
              value={s.autoMin ?? "double"}
              options={[["kill", "Every kill"], ["double", "Doubles +"], ["triple", "Triples +"], ["ace", "Aces and pentas"]]}
              onPick={(autoMin) => set({ autoMin })}
            />
          </div>
          <div className="setting">
            <span>
              <SettingLabel help={<>A clip ends about 10 seconds after the last kill (up to 20 in Counter-Strike 2 and Fortnite, in case another follows, and up to 25 in Siege), and is never longer than your replay buffer. Siege clips are saved when the round ends, so in a long round the first kills can be too old to be in it; a longer buffer keeps more. In Teamfight Tactics this is before the fight starts, or before the 3-star.</>}>Before the first kill</SettingLabel>
            </span>
            <Choice label="Before the first kill" value={s.autoLead ?? 10} options={[[5, "5 s"], [10, "10 s"], [20, "20 s"]]} onPick={(autoLead) => set({ autoLead })} />
          </div>
          <LeadPreview lead={s.autoLead ?? 10} />
          <label className="setting">
            <span>
              <SettingLabel help={<>Named after who killed you, and ending 4 seconds after it. A death in a fight whose kills are saved is already in that clip, so it doesn't get another.</>}>Save my deaths too</SettingLabel>
              <small>League of Legends only. Each one is its own short clip, so you can see what went wrong.</small>
            </span>
            <input type="checkbox" className="switch" aria-label="Save my deaths too" checked={!!s.autoDeaths} onChange={(e) => set({ autoDeaths: e.target.checked })} />
          </label>
          {s.autoDeaths && (
            <div className="setting">
              <span>Before each death</span>
              <Choice label="Before each death" value={s.autoDeathLead ?? 20} options={[[10, "10 s"], [20, "20 s"], [30, "30 s"]]} onPick={(autoDeathLead) => set({ autoDeathLead })} />
            </div>
          )}
          <div className="setting">
            <span>
              <SettingLabel help={<>They go to the Recycle Bin. Until you keep one, it isn't copied to your NAS.</>}>Delete if not kept</SettingLabel>
            </span>
            <Choice label="Delete if not kept" value={s.autoDays ?? 7} options={[[3, "3 days"], [7, "7 days"], [30, "30 days"], [0, "Never"]]} onPick={(autoDays) => set({ autoDays })} />
          </div>
          <label className="setting">
            <span>
              <SettingLabel help={<>The same sound as your clip hotkey.</>}>Play a sound when one is saved</SettingLabel>
            </span>
            <input type="checkbox" className="switch" aria-label="Sound for auto clips" checked={!!s.autoSound} onChange={(e) => set({ autoSound: e.target.checked })} />
          </label>
        </>
      )}
    </section>
  );
}
