import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { api, AutoClip, errText, fmtDuration, fmtSize, Settings } from "./api";
import { daysLeft } from "./autoClipDays";
import { ClipPlayer, HoverPreview } from "./ClipPreview";
import { Icon } from "./icons";
import { SettingLabel } from "./SettingLabel";
import { tagKey } from "./tags";

/** The auto clips waiting to be kept or deleted, newest first (null until first read). */
export function useAutoClips() {
  const [list, setList] = useState<AutoClip[] | null>(null);
  const refresh = useCallback(
    () =>
      api
        .autoClips()
        .then(setList)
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

/** Clips saved by themselves: keep the good ones (they move to Clips), delete the rest. */
export function AutoClipsPage({
  list,
  refresh,
  settings,
  update,
  onToast,
  onOpen,
  onSettings,
}: {
  list: AutoClip[] | null;
  refresh: () => Promise<void>;
  settings: Settings;
  update: (p: Partial<Settings>) => void;
  onToast: Toast;
  onOpen: (path: string) => void;
  onSettings: () => void;
}) {
  const [playing, setPlaying] = useState<AutoClip | null>(null);
  const [busy, setBusy] = useState(false);
  const days = settings.autoDays ?? 7;

  const keep = async (clips: AutoClip[]) => {
    setBusy(true);
    const titles: Record<string, string> = {};
    let last = "";
    let failed = "";
    for (const c of clips) {
      try {
        last = await api.keepAutoClip(c.path);
        titles[tagKey(last)] = c.title;
      } catch (e) {
        failed ||= errText(e);
      }
    }
    const n = Object.keys(titles).length;
    if (n) {
      update({ clipTitles: { ...(settings.clipTitles ?? {}), ...titles } });
      onToast(n === 1 ? "Kept: it's in Clips now" : `Kept ${n} clips: they're in Clips now`, false, undefined, n === 1 ? { label: "Trim", run: () => onOpen(last) } : undefined);
    }
    if (failed) onToast("Couldn't keep every clip", true, failed);
    await refresh();
    setBusy(false);
  };

  const remove = async (clips: AutoClip[]) => {
    setBusy(true);
    try {
      const res = await api.deleteAutoClips(clips.map((c) => c.path));
      const n = res.deleted.length;
      if (n)
        onToast(`Deleted ${n} auto clip${n === 1 ? "" : "s"}`, false, undefined, {
          label: "Undo",
          run: () =>
            void api
              .restoreClips(res.deleted)
              .then(() => refresh())
              .catch((e) => onToast(errText(e), true)),
        });
      if (res.failed.length) onToast(`Couldn't delete ${res.failed.length} auto clip${res.failed.length === 1 ? "" : "s"}`, true, res.failed[0][1]);
    } catch (e) {
      onToast(errText(e), true);
    }
    await refresh();
    setBusy(false);
  };

  return (
    <div className="page">
      <div className="auto-head">
        <h1>Auto clips</h1>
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
          <strong>{settings.autoClips ? "Nothing waiting" : "Auto clips are off"}</strong>
          <span>{settings.autoClips ? "Your kills in League of Legends show up here as you play." : "Turn them on in Settings and your League of Legends kills save by themselves."}</span>
        </div>
      )}
      <div className="grid auto-grid">
        {list?.map((c) => {
          const left = daysLeft(c.savedMs, days, Date.now());
          return (
            <div className="auto-card" key={c.path}>
              <div className="auto-thumb">
                <HoverPreview path={c.path} onOpen={() => setPlaying(c)} />
                {c.seconds > 0 && <span className="auto-len">{fmtDuration(c.seconds)}</span>}
                {c.seconds > 0 && (
                  <span className="auto-bar" aria-hidden="true">
                    {c.kills.map((k, i) => (
                      <i key={i} style={{ left: `${Math.min(99, (k / c.seconds) * 100)}%` }} />
                    ))}
                  </span>
                )}
              </div>
              <div className="card-title" title={c.title}>
                {c.title}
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
      {playing && <ClipPlayer path={playing.path} title={playing.title} subtitle={`${playing.folder} · ${when(playing.savedMs)}`} onClose={() => setPlaying(null)} />}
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
          <SettingLabel help="League itself tells Hindsight about your kills, and they're saved from your replay buffer to look through after the match.">Save my kills by themselves</SettingLabel>
          <small>League of Legends only for now.</small>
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
              <SettingLabel help={<>Kills close together are one clip. Aces count when you got at least one of the kills.</>}>What to save</SettingLabel>
            </span>
            <Choice
              label="What to save"
              value={s.autoMin ?? "double"}
              options={[["kill", "Every kill"], ["double", "Doubles +"], ["triple", "Triples +"], ["ace", "Aces and pentas"]]}
              onPick={(autoMin) => set({ autoMin })}
            />
          </div>
          <div className="setting">
            <span>
              <SettingLabel help={<>A clip ends about 10 seconds after the last kill, and is never longer than your replay buffer.</>}>Before the first kill</SettingLabel>
            </span>
            <Choice label="Before the first kill" value={s.autoLead ?? 10} options={[[5, "5 s"], [10, "10 s"], [20, "20 s"]]} onPick={(autoLead) => set({ autoLead })} />
          </div>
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
