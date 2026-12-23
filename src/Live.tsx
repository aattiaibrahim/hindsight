import { CameraBox } from "./CameraSettings";
import { WHOLE } from "./CropBox";
import { useCapturePreview } from "./useCapturePreview";
import { PreviewPaused } from "./PreviewPaused";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, CaptureWindowId, errText, fmtReplayLength, Settings, Status, StreamPlatform, StreamStatus, StreamTest } from "./api";
import { Icon, IconName } from "./icons";
import { Select } from "./Select";
import "./Live.css";

/**
 * Live streaming (Twitch, YouTube, Kick, any RTMP server): the Live page, the setup
 * (first Go live, and Settings → Stream), and the strip in the status bar.
 * The stream is the same screen capture the buffer uses (stream.rs): nothing is
 * injected into games.
 */

/** The live stream's status, pushed every second. */
export function useStreamStatus() {
  const [st, setSt] = useState<StreamStatus | null>(null);
  useEffect(() => {
    api.streamStatus().then(setSt).catch(() => {});
    const un = listen<StreamStatus>("stream-status", (e) => setSt(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);
  return st;
}

export const isOn = (s: StreamStatus | null) => !!s && (s.state === "live" || s.state === "connecting" || s.state === "reconnecting");

/** 1:24:07, or 4:07 under an hour. */
export function fmtClock(sec: number) {
  sec = Math.max(0, Math.floor(sec));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}` : `${m}:${String(s).padStart(2, "0")}`;
}

export const mbps = (kbps: number) => `${(kbps / 1000).toFixed(1)} Mbps`;

const PLATFORMS: { id: StreamPlatform; label: string; color: string; dashboard?: string; where: string; maxKbps: number }[] = [
  {
    id: "twitch",
    label: "Twitch",
    color: "#9146ff",
    dashboard: "https://dashboard.twitch.tv/settings/stream",
    where: "Twitch: Creator Dashboard → Settings → Stream → Primary Stream key → Copy.",
    maxKbps: 6000,
  },
  {
    id: "youtube",
    label: "YouTube",
    color: "#ff0033",
    dashboard: "https://studio.youtube.com/",
    where: "YouTube Studio: Create → Go live → Stream → Stream key → Copy.",
    maxKbps: 18000,
  },
  {
    id: "kick",
    label: "Kick",
    color: "#53fc18",
    dashboard: "https://kick.com/dashboard/settings/stream",
    where: "Kick: Dashboard → Settings → Stream URL & Key. Copy both: the Stream URL goes above.",
    maxKbps: 8000,
  },
  { id: "custom", label: "Custom RTMP", color: "#6b7a90", where: "Your server's address goes above; the key (if it has one) here.", maxKbps: 50000 },
];
export const platformLabel = (p: StreamPlatform | string) => PLATFORMS.find((x) => x.id === p)?.label ?? "Custom RTMP";

const QUALITY: { label: string; height: number; fps: number; kbps: number; big?: boolean }[] = [
  { label: "1080p · 60 fps", height: 1080, fps: 60, kbps: 6000 },
  { label: "1080p · 30 fps", height: 1080, fps: 30, kbps: 4500 },
  { label: "720p · 60 fps", height: 720, fps: 60, kbps: 4500 },
  { label: "720p · 30 fps", height: 720, fps: 30, kbps: 3000 },
  { label: "1440p · 60 fps", height: 1440, fps: 60, kbps: 12000, big: true },
  { label: "Same as clips · 60 fps", height: 0, fps: 60, kbps: 8000, big: true },
];

const KICK_URL = "rtmps://fa723fc1b171.global-contribute.live-video.net/app";

/**
 * Where to stream, the key, quality and the connection test. `onSaved` runs after a
 * successful save (the first-time dialog goes live from there).
 */
export function StreamSetup({
  settings: s,
  update,
  saveLabel = "Save",
  onSaved,
  onCancel,
}: {
  settings: Settings;
  update: (p: Partial<Settings>) => Promise<void>;
  saveLabel?: string;
  onSaved?: () => void;
  onCancel?: () => void;
}) {
  const [platform, setPlatform] = useState<StreamPlatform>(s.streamPlatform ?? "twitch");
  const [server, setServer] = useState(s.streamServer ?? "");
  const [key, setKey] = useState("");
  const [show, setShow] = useState(false);
  const [haveKey, setHaveKey] = useState(false);
  const [quality, setQuality] = useState(() => {
    const i = QUALITY.findIndex((q) => q.height === (s.streamHeight ?? 1080) && q.fps === (s.streamFps ?? 60));
    return i < 0 ? 0 : i;
  });
  const [kbps, setKbps] = useState(s.streamBitrate ?? 6000);
  const [codec, setCodec] = useState<Settings["streamCodec"]>(s.streamCodec ?? "h264");
  const [gpu, setGpu] = useState<string[]>(["h264"]);
  const [busy, setBusy] = useState<"" | "save" | "test" | "paste">("");
  const [err, setErr] = useState<string | null>(null);
  const [test, setTest] = useState<StreamTest | null>(null);
  const p = PLATFORMS.find((x) => x.id === platform)!;
  const needsServer = platform === "kick" || platform === "custom";
  const advancedCodecs = platform === "youtube" || platform === "custom";

  useEffect(() => {
    api.secretsSet().then((h) => setHaveKey(!!h.streamKey)).catch(() => {});
    api.gpuEncoders().then((g) => setGpu(g.native ? g.supported : [])).catch(() => {});
  }, []);
  useEffect(() => {
    if (!advancedCodecs) setCodec("h264");
  }, [advancedCodecs]);
  useEffect(() => setTest(null), [platform, server, key]);

  const pickQuality = (i: number) => {
    setQuality(i);
    setKbps(Math.min(QUALITY[i].kbps, p.maxKbps));
  };
  const pickPlatform = (id: StreamPlatform) => {
    setPlatform(id);
    const max = PLATFORMS.find((x) => x.id === id)!.maxKbps;
    if (kbps > max) setKbps(max);
    if (QUALITY[quality].big && id !== "youtube" && id !== "custom") pickQuality(0);
    if (id === "kick" && !server.trim()) setServer(KICK_URL);
  };
  const paste = async () => {
    setBusy("paste");
    setErr(null);
    try {
      const t = await api.clipboardText();
      if (!t) setErr("The clipboard is empty: copy your stream key first.");
      else setKey(t);
    } catch (e) {
      setErr(errText(e));
    } finally {
      setBusy("");
    }
  };
  const runTest = async () => {
    setBusy("test");
    setErr(null);
    setTest(null);
    try {
      setTest(await api.streamTest(platform, server, key.trim() || null, kbps));
    } catch (e) {
      setErr(errText(e));
    } finally {
      setBusy("");
    }
  };
  const save = async () => {
    setErr(null);
    if (needsServer && !/^rtmps?:\/\/[^/]/i.test(server.trim())) {
      setErr("The server address has to start with rtmp:// or rtmps://");
      return;
    }
    if (platform !== "custom" && !key.trim() && !haveKey) {
      setErr(`Paste your ${p.label} stream key first.`);
      return;
    }
    setBusy("save");
    try {
      if (key.trim()) await api.setSecret("stream_key", key.trim());
      const q = QUALITY[quality];
      await update({
        streamPlatform: platform,
        streamServer: needsServer ? server.trim() : "",
        streamCodec: codec,
        streamHeight: q.height,
        streamFps: q.fps,
        streamBitrate: kbps,
        streamReady: true,
      });
      setKey("");
      setHaveKey(true);
      onSaved?.();
    } catch (e) {
      setErr(errText(e));
    } finally {
      setBusy("");
    }
  };
  const removeKey = async () => {
    try {
      await api.setSecret("stream_key", "");
      setHaveKey(false);
    } catch (e) {
      setErr(errText(e));
    }
  };

  return (
    <div className="stream-setup">
      <div className="setting stack-setting">
        <span>Where to stream</span>
        <div className="stream-chips" role="radiogroup" aria-label="Where to stream">
          {PLATFORMS.map((x) => (
            <button
              key={x.id}
              role="radio"
              aria-checked={platform === x.id}
              className={`stream-chip ${platform === x.id ? "on" : ""}`}
              style={{ "--chip": x.color } as React.CSSProperties}
              onClick={() => pickPlatform(x.id)}
            >
              <span className="chip-dot" aria-hidden="true" />
              {x.label}
            </button>
          ))}
        </div>
      </div>
      {needsServer && (
        <label className="setting stack-setting">
          <span>
            {platform === "kick" ? "Stream URL" : "Server address"}
            <small>{platform === "kick" ? "From Kick's stream settings (it starts with rtmps://)." : "rtmp:// or rtmps://, e.g. rtmp://192.168.0.10/live"}</small>
          </span>
          <input
            className="text-input"
            value={server}
            spellCheck={false}
            placeholder={platform === "kick" ? KICK_URL : "rtmp://server/live"}
            onChange={(e) => setServer(e.target.value)}
            aria-label="Server address"
          />
        </label>
      )}
      <div className="setting stack-setting">
        <span>
          Stream key{platform === "custom" && " (if your server uses one)"}
          <small>
            {p.where} Keep it private: anyone with it can stream to your channel. It's stored encrypted on this PC and never shown again.
          </small>
        </span>
        <div className="row stream-key-row">
          <input
            className="text-input grow mono"
            type={show ? "text" : "password"}
            value={key}
            spellCheck={false}
            autoComplete="off"
            placeholder={haveKey ? "•••••••••••••••• saved (paste a new one to replace it)" : "Paste your stream key"}
            onChange={(e) => setKey(e.target.value)}
            aria-label="Stream key"
          />
          <button className="btn small" onClick={paste} disabled={busy === "paste"} title="Paste the key from the clipboard">
            <Icon name="paste" size={14} />
            Paste
          </button>
          <button className="btn small" onClick={() => setShow((v) => !v)} disabled={!key} aria-pressed={show} title={show ? "Hide the key" : "Show the key you typed"}>
            <Icon name={show ? "eyeOff" : "eye"} size={14} />
            {show ? "Hide" : "Show"}
          </button>
        </div>
        <div className="row" style={{ gap: 8 }}>
          {haveKey && !key && (
            <span className="src-tag ok with-icon">
              <Icon name="check" size={12} />
              Key saved
            </span>
          )}
          {haveKey && !key && (
            <button className="btn small" onClick={removeKey}>
              Remove key
            </button>
          )}
          {p.dashboard && (
            <button className="btn small" onClick={() => openUrl(p.dashboard!).catch(() => {})}>
              Open {p.label} to copy it
            </button>
          )}
        </div>
      </div>
      <div className="setting">
        <span>
          Quality
          <small>Your viewers' picture. Clips and recordings keep their own size and quality.</small>
        </span>
        <Select className="select" value={quality} onChange={(e) => pickQuality(Number(e.target.value))} aria-label="Stream quality">
          {QUALITY.map((q, i) =>
            q.big && !advancedCodecs ? null : (
              <option key={q.label} value={i}>
                {q.label}
              </option>
            ),
          )}
        </Select>
      </div>
      <label className="setting">
        <span>
          Bitrate · {mbps(kbps)}
          <small>
            {kbps > p.maxKbps
              ? `Above what ${p.label} takes (${mbps(p.maxKbps)}): viewers may buffer.`
              : `Needs an upload of about ${mbps(Math.round(kbps * 1.25))}. ${p.label} takes up to ${mbps(p.maxKbps)}.`}
          </small>
        </span>
        <input
          type="range"
          className="stream-range"
          min={1000}
          max={Math.max(p.maxKbps, 6000)}
          step={250}
          value={Math.min(kbps, Math.max(p.maxKbps, 6000))}
          onChange={(e) => setKbps(Number(e.target.value))}
          aria-label="Stream bitrate"
        />
      </label>
      <div className="setting">
        <span>
          Encoder
          <small>
            Your graphics card (NVENC), a second encode next to the buffer's.
            {advancedCodecs ? " HEVC and AV1 look better at the same bitrate; YouTube takes them, most other sites don't." : ` ${p.label} takes H.264.`}
          </small>
        </span>
        <Select className="select" value={codec} onChange={(e) => setCodec(e.target.value as Settings["streamCodec"])} aria-label="Stream encoder">
          <option value="h264">H.264 · NVENC</option>
          {advancedCodecs && gpu.includes("hevc") && <option value="hevc">HEVC · NVENC</option>}
          {advancedCodecs && gpu.includes("av1") && <option value="av1">AV1 · NVENC</option>}
        </Select>
      </div>
      <div className="setting">
        <span>
          Connection test
          <small>
            {platform === "twitch"
              ? "Checks the server, your key and your upload, using Twitch's bandwidth test (it never shows on your channel)."
              : "Checks this PC can reach the server. The key is checked when you go live."}
          </small>
          {test && (
            <small className={test.ok ? "stream-test-ok" : "err-text"} role="status">
              {test.message}
            </small>
          )}
        </span>
        <button className="btn small" onClick={runTest} disabled={busy === "test" || (needsServer && !server.trim())}>
          <Icon name="signal" size={14} />
          {busy === "test" ? (platform === "twitch" && (key.trim() || haveKey) ? "Testing (6 s)…" : "Testing…") : "Test connection"}
        </button>
      </div>
      <p className="muted stream-safe">
        <Icon name="check" size={13} /> Hindsight streams the same screen capture it records with. Nothing is injected into or hooked into your games, so it's safe with Vanguard and other anti-cheats.
      </p>
      {err && <div className="err-text">{err}</div>}
      <div className="row" style={{ justifyContent: "flex-end", gap: 8 }}>
        {onCancel && (
          <button className="btn" onClick={onCancel}>
            Cancel
          </button>
        )}
        <button className="btn primary" onClick={save} disabled={busy === "save"}>
          {busy === "save" ? "Saving…" : saveLabel}
        </button>
      </div>
    </div>
  );
}

/** The first Go live: set up, then go live. */
export function StreamSetupDialog({
  settings,
  update,
  onClose,
  onGoLive,
}: {
  settings: Settings;
  update: (p: Partial<Settings>) => Promise<void>;
  onClose: () => void;
  onGoLive: () => void;
}) {
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal stream-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="stream-setup-title"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            onClose();
          }
        }}
      >
        <h2 id="stream-setup-title">Set up streaming</h2>
        <p className="muted" style={{ margin: 0 }}>
          Once only: where to stream and your stream key. Change it any time in Settings → Connections → Live streaming.
        </p>
        <StreamSetup
          settings={settings}
          update={update}
          saveLabel="Save & go live"
          onCancel={onClose}
          onSaved={() => {
            onClose();
            onGoLive();
          }}
        />
      </div>
    </div>
  );
}

function SwitchRow({
  icon,
  color,
  label,
  sub,
  checked,
  disabled,
  onChange,
}: {
  icon: IconName;
  color: string;
  label: string;
  sub: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className={`live-toggle ${checked ? "on" : ""}`}>
      <span className="nav-tile" style={{ "--tile": color } as React.CSSProperties} aria-hidden="true">
        <Icon name={icon} size={16} />
      </span>
      <span className="live-toggle-text">
        {label}
        <small>{sub}</small>
      </span>
      <input type="checkbox" className="switch" aria-label={label} checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

function Preview({ stream, settings, update, sourceKey }: {
  stream: StreamStatus | null;
  settings: Settings;
  update: (patch: Partial<Settings>) => Promise<void>;
  sourceKey: string;
}) {
  const { canvas, shape, error, paused, showAnyway, fps } = useCapturePreview("", "", true, sourceKey);
  const off = !!error || paused !== undefined;
  const on = isOn(stream);
  const state = stream?.state;
  return (
    <div className="live-preview" style={shape ? { aspectRatio: shape.width / shape.height } : undefined}>
      <canvas ref={canvas} aria-label="Capture preview" style={{ opacity: shape && !off ? 1 : 0 }} />
      {!shape && !off && <div className="live-preview-note">Preview starting…</div>}
      {error && <div className="live-preview-note">{error}</div>}
      {paused !== undefined && <PreviewPaused game={paused} onShow={showAnyway} />}
      {settings.cameraEnabled && <CameraBox
        s={settings}
        set={(patch) => { void update(patch).catch(() => {}); }}
        area={sourceKey ? WHOLE : settings.captureArea ?? WHOLE}
        tools={null}
      />}
      {!off && fps > 0 && <span className="capture-preview-fps">{fps} FPS preview</span>}
      <div className="live-badges">
        {on ? (
          <span className={`live-badge ${state === "live" ? "" : "wait"}`}>
            <span className="live-dot" aria-hidden="true" />
            {state === "live" ? "LIVE" : state === "connecting" ? "CONNECTING" : "RECONNECTING"}
          </span>
        ) : (
          <span className="live-badge off">OFFLINE</span>
        )}
        {on && <span className="live-timer mono">{fmtClock(stream!.seconds)}</span>}
      </div>
    </div>
  );
}

const HEALTH: Record<string, string> = { good: "Good", fair: "Unsteady", poor: "Poor" };

export function LivePage({
  settings: s,
  update,
  status,
  stream,
  onGoLive,
  onSetup,
  onToast,
}: {
  settings: Settings;
  update: (p: Partial<Settings>) => Promise<void>;
  status: Status | null;
  stream: StreamStatus | null;
  onGoLive: () => void;
  onSetup: () => void;
  onToast: (text: string, err?: boolean) => void;
}) {
  const [busy, setBusy] = useState(false);
  const on = isOn(stream);
  const live = stream?.state === "live";
  const plannedHeight = s.streamHeight || status?.height || 1080;
  const end = useCallback(async () => {
    setBusy(true);
    try {
      await api.streamStop();
    } catch (e) {
      onToast(errText(e), true);
    } finally {
      setBusy(false);
    }
  }, [onToast]);
  const go = async () => {
    setBusy(true);
    try {
      onGoLive();
    } finally {
      setTimeout(() => setBusy(false), 600);
    }
  };
  const record = async (v: boolean) => {
    try {
      if (v && !s.recordingEnabled) await update({ recordingEnabled: true });
      if (v !== !!status?.recording) await api.toggleRecording();
    } catch (e) {
      onToast(errText(e), true);
    }
  };
  const total = (stream?.frames ?? 0) + (stream?.dropped ?? 0);
  const dropPct = total ? ((stream!.dropped / total) * 100).toFixed(1) : "0.0";
  const hk = s.streamHotkey;
  const [source, setSource] = useState<CaptureWindowId | null>(null);
  const [windows, setWindows] = useState<{ id: CaptureWindowId; title: string }[]>([]);
  const [sourceBusy, setSourceBusy] = useState(true);
  const sourceKey = source ? `${source.handle}:${source.pid}` : "";
  const refreshWindows = async () => {
    try { setWindows(await api.captureWindows()); }
    catch (e) { onToast(errText(e), true); }
  };
  useEffect(() => {
    let active = true;
    Promise.all([api.captureWindow(), api.captureWindows()]).then(([current, rows]) => {
      if (active) { setSource(current); setWindows(rows); }
    }).catch(e => { if (active) onToast(errText(e), true); })
      .finally(() => { if (active) setSourceBusy(false); });
    return () => { active = false; };
  }, []);
  const chooseSource = async (key: string) => {
    const next = windows.find(({ id }) => `${id.handle}:${id.pid}` === key)?.id ?? null;
    setSourceBusy(true);
    try { await api.selectCaptureWindow(next); setSource(next); }
    catch (e) { onToast(errText(e), true); }
    finally { setSourceBusy(false); }
  };
  return (
    <div className="page live-page">
      <div className="toolbar">
        <h1 style={{ flex: 1 }}>Live <span className="beta-tag" title="Live streaming is in beta: it hasn't been tested much yet">BETA</span></h1>
        <button className="btn small" onClick={onSetup} title="Where to stream, key, quality (Settings → Connections)">
          <Icon name="settings" size={14} />
          {s.streamReady ? `${platformLabel(s.streamPlatform)} · Stream setup` : "Set up streaming"}
        </button>
      </div>
      <div className="live-grid">
        <section className="live-left">
          <div className="row live-source">
            <label htmlFor="live-capture-source">Capture source</label>
            <select id="live-capture-source" className="text-input" value={sourceKey} disabled={on || !!status?.recording || sourceBusy}
              onChange={(e) => void chooseSource(e.target.value)}>
              <option value="">Screen</option>
              {source && !windows.some(({ id }) => id.handle === source.handle && id.pid === source.pid)
                && <option value={sourceKey}>Previously selected window</option>}
              {windows.map(({ id, title }) => <option key={id.handle} value={`${id.handle}:${id.pid}`}>{title}</option>)}
            </select>
            <button className="btn small" onClick={() => void refreshWindows()}>Refresh windows</button>
          </div>
          <small className="muted">Recordings, streams and replays use this source. Changing it clears the replay buffer. Audio follows your existing settings.</small>
          <Preview stream={stream} settings={s} sourceKey={sourceKey} update={update} />
          <div className="live-stats">
            <div className="live-stat">
              <small>Platform</small>
              <b>{s.streamReady ? platformLabel(s.streamPlatform) : "Not set up"}</b>
              <span>{stream?.server && on ? stream.server : s.streamReady ? "Ready" : "Set up streaming first"}</span>
            </div>
            <div className="live-stat">
              <small>Bitrate</small>
              <b className="mono">{live ? mbps(stream!.kbps) : "—"}</b>
              <span>of {mbps(on ? stream!.targetKbps : s.streamBitrate)} video</span>
            </div>
            <div className="live-stat">
              <small>Resolution</small>
              <b className="mono">{on && stream!.height ? `${stream!.width}×${stream!.height}` : `${plannedHeight}p`}</b>
              <span>{on ? stream!.fps : s.streamFps} fps · {(on ? stream!.codec : s.streamCodec).toUpperCase()}</span>
            </div>
            <div className="live-stat">
              <small>Dropped frames</small>
              <b className="mono">{on ? stream!.dropped.toLocaleString() : "—"}</b>
              <span>{on ? `${dropPct}% of ${total.toLocaleString()}` : "None yet"}</span>
            </div>
            <div className={`live-stat health-${live ? stream!.health : "none"}`}>
              <small>Connection</small>
              <b>
                <span className="health-dot" aria-hidden="true" />
                {live ? HEALTH[stream!.health] ?? "—" : stream?.state === "reconnecting" ? "Reconnecting" : stream?.state === "connecting" ? "Connecting" : "—"}
              </b>
              <span>
                {live ? (stream!.lagMs > 0 ? `${(stream!.lagMs / 1000).toFixed(1)} s behind` : "Keeping up") : stream?.reconnects ? `${stream.reconnects} reconnect${stream.reconnects === 1 ? "" : "s"}` : "Offline"}
              </span>
            </div>
          </div>
          {stream?.state === "reconnecting" && stream.error && (
            <div className="live-banner warn" role="status">
              Connection dropped: {stream.error} Reconnecting by itself…
            </div>
          )}
          {stream?.state === "error" && stream.error && (
            <div className="live-banner bad" role="alert">
              Stream ended: {stream.error}
            </div>
          )}
          {status?.engine === "ffmpeg" && (
            <div className="live-banner warn">Streaming needs an NVIDIA graphics card.</div>
          )}
        </section>
        <aside className="live-right">
          <div className="live-toggles">
            <SwitchRow
              icon="live"
              color="#f2542d"
              label="Stream"
              sub={on ? `On ${platformLabel(stream!.platform)}` : s.streamReady ? `To ${platformLabel(s.streamPlatform)}` : "Not set up yet"}
              checked={on}
              disabled={busy}
              onChange={(v) => (v ? go() : end())}
            />
            <SwitchRow
              icon="record"
              color="#d9534f"
              label="Record"
              sub={status?.recording ? `Recording · ${fmtClock(status.recordingSeconds)}` : s.recordHotkey && s.recordingEnabled ? `A full recording · ${s.recordHotkey}` : "A full recording to your clips"}
              checked={!!status?.recording}
              onChange={record}
            />
            <SwitchRow
              icon="replay"
              color="#2f86e6"
              label="Replay buffer"
              sub={s.bufferEnabled ? `Save the last ${fmtReplayLength(s.bufferSeconds)} · ${s.hotkey || "no hotkey"}` : "Paused"}
              checked={s.bufferEnabled}
              onChange={(v) => update({ bufferEnabled: v }).catch((e) => onToast(errText(e), true))}
            />
            <SwitchRow
              icon="camera"
              color="#a356cc"
              label="Camera"
              sub={s.cameraEnabled ? s.cameraName || "On the stream, clips and recordings" : "Off"}
              checked={s.cameraEnabled}
              onChange={(v) => update({ cameraEnabled: v }).catch((e) => onToast(errText(e), true))}
            />
            <SwitchRow
              icon="mic"
              color="#e08e1a"
              label="Microphone"
              sub={s.micEnabled && (stream?.mic ?? true) ? "In the stream" : "Muted on stream"}
              checked={s.micEnabled && (stream?.mic ?? true)}
              onChange={(v) => api.streamSetMic(v).catch((e) => onToast(errText(e), true))}
            />
          </div>
          {on ? (
            <button className="btn live-go end" onClick={end} disabled={busy}>
              End stream
            </button>
          ) : (
            <button className="btn live-go" onClick={go} disabled={busy || status?.engine === "ffmpeg"}>
              <span className="live-dot" aria-hidden="true" />
              {hk ? `Go live · ${hk}` : "Go live"}
            </button>
          )}
          <p className="muted live-note">
            {s.micEnabled ? "Muting the mic here only mutes it on stream." : "Turning the mic on restarts capture once (a live stream reconnects for a moment)."}
          </p>
        </aside>
      </div>
    </div>
  );
}

/** The status bar's part: Go live, or a red Live pill with a small panel. */
export function LiveStrip({ stream, hotkey, onGoLive, onToast }: { stream: StreamStatus | null; hotkey: string; onGoLive: () => void; onToast?: (t: string, err?: boolean) => void }) {
  const [open, setOpen] = useState(false);
  const [test, setTest] = useState<StreamTest | null>(null);
  const [testing, setTesting] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const on = isOn(stream);
  useEffect(() => {
    if (!on) setOpen(false);
  }, [on]);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !wrap.current?.contains(e.target as Node) && setOpen(false);
    const key = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", key);
    };
  }, [open]);
  if (!on) {
    return (
      <button className="btn small sb-golive" onClick={onGoLive} title={`Stream your screen${hotkey ? ` (${hotkey})` : ""}`}>
        <span className="live-dot" aria-hidden="true" />
        {hotkey ? `Go live · ${hotkey}` : "Go live"}
      </button>
    );
  }
  const st = stream!;
  const check = async () => {
    setTesting(true);
    setTest(null);
    try {
      const s = await api.getSettings();
      setTest(await api.streamTest(s.streamPlatform, s.streamServer, null, s.streamBitrate));
    } catch (e) {
      onToast?.(errText(e), true);
    } finally {
      setTesting(false);
    }
  };
  const label =
    st.state === "live" ? `Live ${fmtClock(st.seconds)} · ${mbps(st.kbps)}` : st.state === "connecting" ? "Connecting…" : "Reconnecting…";
  return (
    <div className="sb-live" ref={wrap}>
      <button className={`live-pill ${st.state === "live" ? "" : "wait"}`} onClick={() => setOpen((o) => !o)} aria-expanded={open} title="Stream details">
        <span className="live-dot" aria-hidden="true" />
        <span className="mono">{label}</span>
      </button>
      {open && (
        <div className="sb-pop sb-live-pop" role="dialog" aria-label="Stream">
          <div className="sb-live-head">
            <b>Live on {platformLabel(st.platform)}</b>
            <span className="mono muted">{fmtClock(st.seconds)}</span>
          </div>
          <div className={`sb-live-health health-${st.health || "none"}`}>
            <span className="health-dot" aria-hidden="true" />
            {st.state === "live" ? `Connection ${(HEALTH[st.health] ?? "—").toLowerCase()}` : st.state === "connecting" ? "Connecting…" : "Reconnecting…"}
            {st.lagMs > 0 && ` · ${(st.lagMs / 1000).toFixed(1)} s behind`}
          </div>
          <div className="buffer-meta">
            {st.width}×{st.height} · {st.fps} fps · {st.codec.toUpperCase()} · {mbps(st.kbps)} of {mbps(st.targetKbps)}
            <br />
            {st.dropped.toLocaleString()} dropped frame{st.dropped === 1 ? "" : "s"}
            {st.reconnects > 0 && ` · ${st.reconnects} reconnect${st.reconnects === 1 ? "" : "s"}`}
          </div>
          {st.state === "reconnecting" && st.error && <div className="err-text">{st.error}</div>}
          {test && <div className={test.ok ? "stream-test-ok" : "err-text"}>{test.message}</div>}
          <div className="row" style={{ gap: 8, justifyContent: "flex-end" }}>
            <button className="btn small" onClick={check} disabled={testing}>
              {testing ? "Checking…" : "Check connection"}
            </button>
            <button className="btn small danger" onClick={() => api.streamStop().catch((e) => onToast?.(errText(e), true))}>
              End stream
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

/** The status bar's camera switch: one click turns the camera box on or off. */
export function CamButton({ on, onChange }: { on: boolean; onChange: (v: boolean) => void }) {
  return (
    <button className={`btn small sb-cam ${on ? "on" : ""}`} onClick={() => onChange(!on)} aria-pressed={on} title={on ? "Camera on: click to turn it off" : "Camera off: click to turn it on"}>
      <Icon name="camera" size={14} />
      Cam
    </button>
  );
}
