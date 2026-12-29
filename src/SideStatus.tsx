import { useEffect, useRef, useState } from "react";
import { Pause } from "lucide-react";
import { api, errText, fmtDuration, fmtReplayLength, Status, StreamStatus } from "./api";
import { isOn, LiveStrip } from "./Live";
import { audioLine, folderLine, RecordButton, statusLine } from "./BufferCard";
import { useNasState } from "./NasProgress";
import { SyncPanel, SyncStatus } from "./SyncStatus";
import { bufferWord } from "./barStatus";
import { MoveStatusItem } from "./MoveStatus";
import { JobStatusItem } from "./JobStatus";
import { Icon } from "./icons";
import { NavIcon } from "./navIcons";
import { Tip } from "./Tip";

/**
 * The bottom of the side menu: "Ready", above Settings. It opens a panel with the replay
 * buffer, saving, recording and the camera. Anything happening (copying to the NAS, a
 * recording, a trim) or wrong shows above it by itself.
 */
export function SideStatus({
  status,
  hotkey,
  recordHotkey,
  customArea = false,
  onFitScreen,
  onSyncWhilePlaying,
  onOpenClip,
  stream = null,
  streamHotkey = "",
  onGoLive,
  camera = null,
  onCamera,
  buffer,
  onBuffer,
  onToast,
  tip = false,
  onTipDone,
}: {
  /** Live: the stream's status, its hotkey, and Go live (opens the setup the first time) */
  stream?: StreamStatus | null;
  streamHotkey?: string;
  onGoLive?: () => void;
  /** The camera box on or off (null: settings not loaded yet) */
  camera?: boolean | null;
  onCamera?: (on: boolean) => void;
  /** The replay buffer on or off (turning it off asks first) */
  onBuffer: (on: boolean) => void;
  buffer: boolean | null;
  /** The one-time tip that Save clip is in here, until it's been read or the panel opened */
  tip?: boolean;
  onTipDone?: () => void;
  onToast?: (text: string, err?: boolean) => void;
  /** Open a clip in Studio (a trim running there, from its status) */
  onOpenClip?: (path: string) => void;
  status: Status | null;
  hotkey: string;
  /** null: recordings are off */
  recordHotkey: string | null;
  /** Only part of the screen is being recorded (Settings → Recording area) */
  customArea?: boolean;
  onFitScreen?: () => void;
  /** Turn on Sync while you play (offered while the NAS copy waits for a game) */
  onSyncWhilePlaying?: () => void;
}) {
  const nas = useNasState();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const on = !!status?.running;
  // The setting itself: the recorder's own word for it comes a moment later.
  const bufferOn = on && !!buffer;
  const word = bufferWord(status && buffer !== null ? { ...status, enabled: buffer } : status);
  const live = isOn(stream);
  const toggle = () => {
    setOpen((o) => !o);
    if (tip) onTipDone?.();
  };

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

  const save = async () => {
    setBusy(true);
    setErr(null);
    try {
      await api.saveClip();
    } catch (e) {
      setErr(errText(e));
    } finally {
      setBusy(false);
    }
  };
  const strip = onGoLive && <LiveStrip stream={stream} hotkey={streamHotkey} onGoLive={onGoLive} onToast={onToast} />;

  return (
    <div className="nav-status">
      <MoveStatusItem />
      <JobStatusItem onOpen={onOpenClip} />
      <SyncStatus nas={nas} onSyncWhilePlaying={onSyncWhilePlaying} />
      {live && strip}
      {/* A changed recording area is easy to forget (clips come out an odd size): one click back to the whole screen. */}
      {on && customArea && onFitScreen && (
        <button className="sb-item" onClick={onFitScreen} title={`Recording only part of the screen (${status!.width} × ${status!.height}). Click to record the whole screen again`}>
          <Icon name="capture" size={16} />
          <span className="sb-text">Fit to screen</span>
        </button>
      )}
      <div className="sb-buffer" ref={wrap}>
        {/* Opens the panel, where Stop is: one stray click here mustn't end a recording. */}
        {status?.recording && (
          <button className="sb-item" onClick={toggle} title={`Recording ${fmtDuration(status.recordingSeconds)}: click for Stop`}>
            <span className="sb-rec"><span className="rec-dot on" aria-hidden="true" /></span>
            <span className="sb-text">Recording {fmtDuration(status.recordingSeconds)}</span>
          </button>
        )}
        <div className="tip-anchor block ready-tip">
          <button className={`sb-item ${word.look}`} onClick={toggle} aria-expanded={open} title={`${word.text}: replay buffer, recording, camera and details`}>
            {word.look === "off" ? <Pause size={16} strokeWidth={1.75} aria-hidden="true" /> : <NavIcon name={word.look === "err" ? "warn" : "ready"} />}
            <span className="sb-text">{word.text}</span>
          </button>
          {tip && !open && (
            <Tip place="right" title="Save clip moved here" pulses={6} onDone={() => onTipDone?.()}>
              Click here to save a clip, record, or turn the replay buffer and camera on or off. These used to be along the bottom.
            </Tip>
          )}
        </div>
        {open && (
          <div className="sb-pop sync-pop" role="dialog" aria-label="Replay buffer">
            {status?.lastError && !on && status.enabled && <div className="err-text">{status.lastError}</div>}
            {on && status?.audioError && <div className="err-text">{status.audioError}</div>}
            <label className="sb-row">
              <span>
                Replay buffer
                <small className="muted">{!buffer ? "Off: nothing is kept" : status ? `Keeps your last ${fmtReplayLength(status.bufferSeconds)}` : ""}</small>
              </span>
              <input type="checkbox" className="switch" checked={!!buffer} disabled={buffer === null} onChange={(e) => onBuffer(e.target.checked)} />
            </label>
            <div className="sb-row">
              <span>
                Save clip
                {hotkey && <small className="muted">{hotkey}</small>}
              </span>
              <button className="btn small primary" disabled={!bufferOn || busy} onClick={save} aria-label="Save clip">
                {busy ? "Saving…" : "Save"}
              </button>
            </div>
            {err && <div className="err-text">{err}</div>}
            {(recordHotkey !== null || status?.recording) && (
              <div className="sb-row">
                <span>
                  Full recording
                  {recordHotkey && <small className="muted">{recordHotkey}</small>}
                </span>
                <RecordButton status={status} hotkey={recordHotkey} className="small" short />
              </div>
            )}
            {camera !== null && onCamera && (
              <label className="sb-row">
                Camera
                <input type="checkbox" className="switch" checked={camera} onChange={(e) => onCamera(e.target.checked)} />
              </label>
            )}
            {!live && strip && (
              <div className="sb-row">
                Stream
                {strip}
              </div>
            )}
            <div className="buffer-meta sb-details">
              {on && (
                <>
                  {statusLine(status)}
                  {customArea && " · part of the screen"}
                  <br />
                </>
              )}
              {audioLine(status) ?? "No audio"}
              <br />
              {folderLine(status)}
            </div>
            {/* The icon-only menu has no room for its Stop button. */}
            <div className="sb-move-panel">
              <MoveStatusItem />
            </div>
            {nas?.enabled && (
              <details className="sb-details">
                <summary>NAS sync</summary>
                <SyncPanel nas={nas} onSyncWhilePlaying={onSyncWhilePlaying} />
              </details>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
