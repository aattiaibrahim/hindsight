import { useEffect, useRef, useState } from "react";
import { api, errText, fmtDuration, Status, StreamStatus } from "./api";
import { CamButton, LiveStrip } from "./Live";
import { audioLine, folderLine, RecordButton, statusLine } from "./BufferCard";
import { useNasState } from "./NasProgress";
import { SyncPanel, SyncStatus } from "./SyncStatus";
import { bufferWord } from "./barStatus";
import { MoveStatusItem } from "./MoveStatus";
import { JobStatusItem } from "./JobStatus";

/**
 * One thin line along the bottom of the window: "Ready" and the save / record
 * buttons. It says more only when something is happening (copying to the NAS, a
 * problem); the buffer, quality, sound and NAS details open from "Ready".
 */
export function StatusBar({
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
  onToast,
}: {
  /** Live: the stream's status, its hotkey, and Go live (opens the setup the first time) */
  stream?: StreamStatus | null;
  streamHotkey?: string;
  onGoLive?: () => void;
  /** The camera box on or off (null: settings not loaded yet) */
  camera?: boolean | null;
  onCamera?: (on: boolean) => void;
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
  const bufferOn = on && !!status?.enabled;
  const word = bufferWord(status);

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

  return (
    <footer className="statusbar">
      <div className="sb-buffer" ref={wrap}>
        <button className={`sb-item ${word.look === "err" ? "bad" : ""}`} onClick={() => setOpen((o) => !o)} aria-expanded={open} title="Buffer, quality, sound and NAS details">
          <span className={`dot ${word.look}`} />
          <span className="sb-text">{word.text}</span>
        </button>
        {open && (
          <div className="sb-pop sync-pop" role="dialog" aria-label="Buffer details">
            {status?.lastError && !on && status.enabled && <div className="err-text">{status.lastError}</div>}
            {on && status?.audioError && <div className="err-text">{status.audioError}</div>}
            <div className="meter" aria-hidden="true">
              <div style={{ width: `${bufferOn && status?.bufferSeconds ? (status.bufferedSeconds / status.bufferSeconds) * 100 : 0}%` }} />
            </div>
            <div className="buffer-meta">
              {status && bufferOn
                ? `Last ${fmtDuration(status.bufferedSeconds)} of ${fmtDuration(status.bufferSeconds)} kept · ${status.inRam ? `${status.bufferMb} MB in RAM` : "on disk"}`
                : "Not recording right now"}
              <br />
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
            <SyncPanel nas={nas} onSyncWhilePlaying={onSyncWhilePlaying} />
          </div>
        )}
      </div>
      {/* A changed recording area is easy to forget (clips come out an odd size): one click back to the whole screen. */}
      {on && customArea && onFitScreen && (
        <button className="btn small" onClick={onFitScreen} title={`Recording only part of the screen (${status!.width} × ${status!.height}). Record the whole screen again (Settings → Recording, more options)`}>
          Fit to screen
        </button>
      )}
      <SyncStatus nas={nas} onSyncWhilePlaying={onSyncWhilePlaying} />
      <JobStatusItem onOpen={onOpenClip} />
      <MoveStatusItem />
      <span style={{ flex: 1 }} />
      {err && <span className="sb-item bad">{err}</span>}
      {camera !== null && onCamera && <CamButton on={camera} onChange={onCamera} />}
      <RecordButton status={status} hotkey={recordHotkey} className="small" short />
      <button className="btn small primary" disabled={!bufferOn || busy} onClick={save} title={`Save the last ${status ? fmtDuration(status.bufferSeconds) : "moments"}${hotkey ? ` (${hotkey})` : ""}`}>
        {busy ? "Saving…" : "Save clip"}
      </button>
      {onGoLive && <LiveStrip stream={stream} hotkey={streamHotkey} onGoLive={onGoLive} onToast={onToast} />}
    </footer>
  );
}
