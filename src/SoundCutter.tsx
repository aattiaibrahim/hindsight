import { createPortal } from "react-dom";
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, DEFAULT_SAVE_SOUND, errText, SAVE_SOUNDS } from "./api";
import { Select } from "./Select";
import { Slider } from "./Slider";

/** The longest your own save sound can be (sound.rs MAX_OWN_S), like Discord's soundboard. */
const MAX = 2;
const MIN = 0.2;

const secs = (s: number) => `${s.toFixed(1)} s`;

/**
 * Upload your own…: a file's sound drawn as bars, with a blue window (2 seconds at
 * most) to drag onto the part you want, its edges to make it shorter, a volume, and
 * Preview. "Use this sound" keeps that part as your own save sound.
 */
export function SoundCutter({ path, onDone }: { path: string; onDone: (kind: string | null) => void }) {
  const [wave, setWave] = useState<{ length: number; bars: number[] } | null>(null);
  const [err, setErr] = useState("");
  const [start, setStart] = useState(0);
  const [len, setLen] = useState(MAX);
  const [volume, setVolume] = useState(50);
  const [busy, setBusy] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const name = path.split(/[\\/]/).pop() ?? path;

  useEffect(() => {
    let alive = true;
    api
      .saveSoundPeaks(path)
      .then(([length, bars]) => {
        if (!alive) return;
        setWave({ length, bars });
        setLen(Math.min(MAX, length));
      })
      .catch((e) => alive && setErr(errText(e)));
    return () => {
      alive = false;
    };
  }, [path]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onDone(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDone]);

  const length = wave?.length ?? 0;
  // Dragging the window (move) or one of its edges, in seconds per pixel of the bars.
  const drag = (e: React.PointerEvent, what: "move" | "left" | "right") => {
    if (!wave || !box.current) return;
    e.preventDefault();
    e.stopPropagation();
    const perPx = length / box.current.getBoundingClientRect().width;
    const [x0, s0, l0] = [e.clientX, start, len];
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const d = (ev.clientX - x0) * perPx;
      if (what === "move") setStart(Math.min(Math.max(0, s0 + d), Math.max(0, length - l0)));
      else if (what === "right") setLen(Math.min(Math.max(MIN, l0 + d), MAX, length - s0));
      else {
        const s = Math.min(Math.max(0, s0 + d, s0 + l0 - MAX), s0 + l0 - MIN);
        setStart(s);
        setLen(s0 + l0 - s);
      }
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  // A click on the bars puts the window's middle there.
  const jump = (e: React.PointerEvent) => {
    if (!wave || !box.current) return;
    const r = box.current.getBoundingClientRect();
    const at = ((e.clientX - r.left) / r.width) * length;
    setStart(Math.min(Math.max(0, at - len / 2), Math.max(0, length - len)));
  };

  const preview = () => api.previewSaveSoundPart(path, start, len, volume / 100).catch((e) => setErr(errText(e)));
  const keep = async () => {
    setBusy(true);
    try {
      onDone(await api.addSaveSound(path, start, len, volume / 100));
    } catch (e) {
      setErr(errText(e));
      setBusy(false);
    }
  };

  return createPortal(
    <div className="modal-backdrop" onClick={() => onDone(null)}>
      <div className="modal sound-cutter" role="dialog" aria-modal="true" aria-labelledby="sound-cutter-title" onClick={(e) => e.stopPropagation()}>
        <h2 id="sound-cutter-title">Your own save sound</h2>
        <p className="muted" style={{ margin: 0 }}>
          <strong style={{ color: "var(--text)" }}>{name}</strong>
          {wave ? ` · ${secs(length)} long` : ""}. Drag the blue window onto the part you want; it's 2 seconds at most. Drag its edges to make it
          shorter.
        </p>
        <div className="sound-wave" ref={box} onPointerDown={jump} aria-label="The file's sound">
          {wave ? (
            <>
              <div className="sound-bars" aria-hidden="true">
                {wave.bars.map((b, i) => (
                  <i key={i} style={{ height: `${Math.max(4, b * 100)}%` }} />
                ))}
              </div>
              <div
                className="sound-window"
                style={{ left: `${(start / length) * 100}%`, width: `${(len / length) * 100}%` }}
                onPointerDown={(e) => drag(e, "move")}
                role="slider"
                aria-label="Part to use"
                aria-valuemin={0}
                aria-valuemax={length}
                aria-valuenow={start}
                aria-valuetext={`${secs(start)} to ${secs(start + len)}`}
                tabIndex={0}
                onKeyDown={(e) => {
                  const step = e.shiftKey ? 0.5 : 0.1;
                  if (e.key === "ArrowLeft") setStart((s) => Math.max(0, s - step));
                  if (e.key === "ArrowRight") setStart((s) => Math.min(Math.max(0, length - len), s + step));
                }}
              >
                <span className="edge left" onPointerDown={(e) => drag(e, "left")} aria-hidden="true" />
                <span className="edge right" onPointerDown={(e) => drag(e, "right")} aria-hidden="true" />
              </div>
            </>
          ) : (
            !err && <span className="muted sound-loading">Reading the sound…</span>
          )}
        </div>
        {wave && (
          <div className="sound-times muted">
            <span>0:00</span>
            <span className="sound-pick">
              {secs(start)} → {secs(start + len)} ({secs(len)})
            </span>
            <span>{secs(length)}</span>
          </div>
        )}
        <div className="row sound-volume">
          <span>Volume</span>
          <Slider value={volume} min={5} max={100} onValue={setVolume} aria-label="Volume" style={{ flex: 1 }} />
          <button className="btn small" disabled={!wave} onClick={preview}>
            Preview
          </button>
        </div>
        {err && <p className="error-text" role="alert">{err}</p>}
        <div className="row" style={{ justifyContent: "flex-end" }}>
          <button className="btn" onClick={() => onDone(null)}>
            Cancel
          </button>
          <button className="btn primary" disabled={!wave || busy} onClick={keep}>
            {busy ? "Saving…" : "Use this sound"}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

const UPLOAD = "__upload";
const AUDIO_TYPES = ["mp3", "wav", "ogg", "m4a", "aac", "flac", "opus", "mp4", "mkv", "mov", "webm"];

/**
 * Settings → Sound: the built-in sounds, your own ones, and "Upload your own…" (any
 * sound or video file; you pick 2 seconds of it). Picking one plays it.
 */
export function SaveSoundPicker({ value, onPick }: { value: string; onPick: (kind: string) => void }) {
  const [own, setOwn] = useState<[string, string][] | null>(null);
  const [cutting, setCutting] = useState<string | null>(null);
  const [err, setErr] = useState("");
  const load = () => api.ownSaveSounds().then(setOwn).catch(() => {});
  useEffect(() => {
    load();
  }, []);
  // A removed or unknown sound plays the default, so the menu shows that (yours once they're listed).
  const isOwn = !!own?.some(([id]) => id === value);
  const shown = SAVE_SOUNDS.some(([id]) => id === value) || isOwn || (own === null && value.startsWith("custom:")) ? value : DEFAULT_SAVE_SOUND;
  const pick = (kind: string) => {
    setErr("");
    onPick(kind);
    api.previewSaveSound(kind).catch(() => {});
  };
  const upload = async () => {
    const file = await open({ multiple: false, title: "Choose a sound (or a video with sound)", filters: [{ name: "Sounds and videos", extensions: AUDIO_TYPES }] }).catch(() => null);
    if (typeof file === "string") setCutting(file);
  };
  return (
    <>
      <div className="row">
        <Select
          className="select"
          aria-label="Saved sound"
          value={shown}
          onChange={(e) => (e.target.value === UPLOAD ? void upload() : pick(e.target.value))}
        >
          {SAVE_SOUNDS.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
          {(own ?? []).map(([id, name]) => (
            <option key={id} value={id}>
              {name} (yours)
            </option>
          ))}
          <option value={UPLOAD}>Upload your own…</option>
        </Select>
        <button className="btn small" title="Hear it" onClick={() => api.previewSaveSound(shown).catch(() => {})}>
          Play
        </button>
        {isOwn && (
          <button
            className="btn small"
            title="Delete this sound of yours (the file you made it from stays)"
            onClick={async () => {
              try {
                await api.removeSaveSound(value);
                onPick(DEFAULT_SAVE_SOUND);
                load();
              } catch (e) {
                setErr(errText(e));
              }
            }}
          >
            Remove
          </button>
        )}
      </div>
      {err && <small className="error-text">{err}</small>}
      {cutting && (
        <SoundCutter
          path={cutting}
          onDone={(kind) => {
            setCutting(null);
            if (kind) {
              load();
              pick(kind);
            }
          }}
        />
      )}
    </>
  );
}
