import { GameIcon } from "./GameIcon";
import { Select } from "./Select";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, ClipFile, codecLabel, errText, fmtDuration, Settings } from "./api";
import { audioLine, folderLine, RecordButton, statusLine } from "./BufferCard";
import { clipTitle, clipWhen } from "./miniClip";
import { useAppearance, useClips, useSettings, useStatus, useThumb } from "./hooks";

function MiniClip({ clip }: { clip: ClipFile }) {
  const thumb = useThumb(clip.path, clip.modified);
  const { title, own } = clipTitle(clip.name, clip.folder);
  return (
    <button className="mini-clip" title={clip.name} onClick={() => api.openInStudio(clip.path)}>
      <div className="mini-thumb">{thumb && <img src={thumb} alt="" />}</div>
      <div style={{ flex: 1, minWidth: 0 }}>
        <div className="card-title">{title}</div>
        <div className="card-meta">
          <GameIcon name={clip.folder} size={14} />
          {own ? `${clip.folder} · ` : ""}
          {clipWhen(clip.modified)}
        </div>
      </div>
    </button>
  );
}

/** The window is as tall as what's in it: nothing is cut off, and nothing is left empty. */
function useFitWindow(inner: React.RefObject<HTMLDivElement | null>) {
  const told = useRef(0);
  const fit = useCallback(() => {
    const el = inner.current;
    if (!el || !window.innerWidth) return;
    // + the panel's own border, top and bottom
    const h = Math.ceil(el.getBoundingClientRect().height) + 2;
    if (h === told.current) return;
    told.current = h;
    api.fitFlyout(h / window.innerWidth).catch(() => {});
  }, [inner]);
  // After every render (it keeps up while hidden, so it opens at the right size)…
  useLayoutEffect(fit);
  // …and when something inside changes by itself, like an error under Record.
  useEffect(() => {
    const el = inner.current;
    if (!el) return;
    const seen = new ResizeObserver(fit);
    seen.observe(el);
    return () => seen.disconnect();
  }, [inner, fit]);
}

export function Flyout() {
  const status = useStatus();
  const [settings, update] = useSettings();
  useAppearance(settings);
  const [clips] = useClips();
  const [busy, setBusy] = useState<number | null>(null);
  const [msg, setMsg] = useState<{ text: string; err?: boolean } | null>(null);

  // Turning the replay buffer off asks first, like in the app.
  const [askOff, setAskOff] = useState(false);

  const inner = useRef<HTMLDivElement>(null);
  useFitWindow(inner);

  const on = !!status?.running && !!status?.enabled;
  const full = settings?.bufferSeconds ?? 120;
  const pct = status?.bufferSeconds ? (status.bufferedSeconds / status.bufferSeconds) * 100 : 0;

  const save = async (sec: number) => {
    setBusy(sec);
    setMsg(null);
    try {
      const p = await api.saveClip(sec);
      setMsg({ text: `Saved ${p.split("\\").pop()}` });
    } catch (e) {
      setMsg({ text: errText(e), err: true });
    } finally {
      setBusy(null);
    }
  };

  const options = [30, 60, full].filter((v, i, a) => v <= full && a.indexOf(v) === i);

  const held = !status ? "" : !on ? statusLine(status) : status.bufferedSeconds >= status.bufferSeconds ? `${fmtDuration(status.bufferSeconds)} ready` : `${fmtDuration(status.bufferedSeconds)} of ${fmtDuration(status.bufferSeconds)}`;

  return (
    <div className="flyout">
      <div className="fly-in" ref={inner}>
      <div className="fly-row">
        <span className="fly-name">Hindsight</span>
        <button className="btn small" onClick={() => api.showMain()}>
          Open app
        </button>
      </div>

      <div className="fly-card">
        <div className="fly-row">
          <span style={{ fontWeight: 600, display: "flex", gap: 8, alignItems: "center" }}>
            <span className={`dot ${on ? "on" : ""}`} /> Replay buffer
            <span className="fly-held">{held}</span>
          </span>
          <input
            type="checkbox"
            className="switch"
            aria-label="Replay buffer on"
            checked={!!settings?.bufferEnabled}
            onChange={(e) => (e.target.checked ? update({ bufferEnabled: true }) : setAskOff(true))}
          />
        </div>
        {askOff && (
          <div className="fly-row" role="alertdialog" aria-label="Turn off the replay buffer?">
            <span>Turn it off? You can't save clips until it's back on.</span>
            <button className="btn small" onClick={() => { setAskOff(false); update({ bufferEnabled: false }); }}>
              Turn off
            </button>
            <button className="btn small primary" autoFocus onClick={() => setAskOff(false)}>
              Keep on
            </button>
          </div>
        )}
        <div className="meter" aria-hidden="true">
          <div style={{ width: `${pct}%` }} />
        </div>
        <div className="save-row" style={{ gridTemplateColumns: `repeat(${options.length}, minmax(0, 1fr))` }}>
          {options.map((sec, i) => (
            <button
              key={sec}
              className={`btn ${i === options.length - 1 ? "primary" : ""}`}
              disabled={!on || busy !== null}
              onClick={() => save(sec)}
            >
              {busy === sec ? "Saving…" : i === options.length - 1 ? `Save ${fmtDuration(sec)}` : `${sec} s`}
            </button>
          ))}
        </div>
        <RecordButton status={status} hotkey={settings?.recordingEnabled ? settings.recordHotkey : null} />
        {on && status && (
          <div className="fly-meta" title={[statusLine(status), audioLine(status), folderLine(status)].filter(Boolean).join("\n")}>
            {status.height}p{status.fps} · {codecLabel(status.encoder)} · {folderLine(status)}
          </div>
        )}
        {msg && <div className={msg.err ? "err-text" : "buffer-meta"}>{msg.text}</div>}
      </div>

        <label className="fly-row">
          <span className="muted">Monitor</span>
          <Select
            className="select"
            value={settings?.monitorMode ?? "primary"}
            onChange={(e) => update({ monitorMode: e.target.value as Settings["monitorMode"] })}
          >
            <option value="primary">Follow main display</option>
            <option value="cursor">Follow my cursor</option>
            <option value="fixed">Always one monitor</option>
          </Select>
        </label>

      <div className="fly-clips">
        <div className="fly-sub">Last clips</div>
        {(clips ?? []).filter((c) => !c.external).slice(0, 3).map((c) => (
          <MiniClip key={c.path} clip={c} />
        ))}
        {clips && clips.length === 0 && <span className="muted" style={{ fontSize: 12 }}>No clips yet. {settings?.hotkey ? `Press ${settings.hotkey}.` : "Save one above."}</span>}
      </div>
      </div>
    </div>
  );
}
