import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { api, ClipFile, errText, fmtDuration, mediaSrc, ReplayMatch, Waveform } from "./api";
import { clipTitle, clipWhen } from "./miniClip";
import { useThumb } from "./hooks";
import { remember, remembered } from "./Library";
import { Slider } from "./Slider";
import { titleOf, useTitles } from "./titles";
import { frozenFor, isFixed, replaysFor } from "./replayPairs";

/** What the "waiting" answer means (lib.rs, replay_match). */
const waiting = (e: unknown) => errText(e) === "waiting";

/** A clip's own name, or its game. */
function nameOf(path: string) {
  const [file, folder] = path.split("\\").reverse();
  return titleOf(path) || clipTitle(file ?? path, folder ?? "").title;
}

/** Studio, on a clip whose picture froze: offers to get the picture from the match's replay. */
export function FrozenNote({ path, clips, onFix }: { path: string; clips: ClipFile[]; onFix: () => void }) {
  const [frozen, setFrozen] = useState<string | null>(null);
  useEffect(() => {
    let on = true;
    api
      .frozenClips()
      .then((names) => on && setFrozen(names.includes(path.split("\\").pop() ?? "") ? path : null))
      .catch(() => {});
    return () => {
      on = false;
    };
  }, [path]);
  if (frozen !== path || isFixed(path, clips)) return null;
  return (
    <div className="frozen-note" role="status">
      <div>
        <b>This clip's picture froze, but its sound was saved</b>
        <small>Record the match's replay and Hindsight can put your sound on it.</small>
      </div>
      <button className="btn small primary" onClick={onFix}>
        Fix with a replay
      </button>
    </div>
  );
}

/**
 * A clip just saved may be the replay of a match whose clip froze: compares their sound
 * once you're out of the match, and says which frozen clip it belongs to.
 */
export function watchForReplays(clips: () => ClipFile[], onFound: (clip: ClipFile, replay: string, at: ReplayMatch) => void) {
  const timers = new Set<number>();
  let stopped = false;
  const check = async (replay: string) => {
    try {
      for (const clip of frozenFor(replay, clips(), await api.frozenClips()).slice(0, 5)) {
        if (stopped) return;
        const at = await api.replayMatch(clip.path, replay);
        if (at && !stopped) return onFound(clip, replay, at);
      }
    } catch (e) {
      if (!waiting(e) || stopped) return;
      const t = window.setTimeout(() => {
        timers.delete(t);
        void check(replay);
      }, 30_000);
      timers.add(t);
    }
  };
  const un = listen<string>("clip-saved", (e) => void check(e.payload));
  return () => {
    stopped = true;
    timers.forEach(clearTimeout);
    un.then((f) => f());
  };
}

type Checked = ReplayMatch | "no" | "waiting" | { err: string };

function Row({ clip, state, on, onPick }: { clip: { path: string; modified?: number }; state: Checked | undefined; on: boolean; onPick: () => void }) {
  const thumb = useThumb(clip.path, clip.modified);
  const match = typeof state === "object" && "offset" in state;
  return (
    <button type="button" className={`fix-row ${on ? "on" : ""}`} aria-pressed={on} disabled={!match} onClick={onPick}>
      <span className="fix-thumb">{thumb && <img src={thumb} alt="" />}</span>
      <span className="fix-name">
        <b>{nameOf(clip.path)}</b>
        {clip.modified != null && <small>{clipWhen(clip.modified)}</small>}
      </span>
      <small className={match ? "fix-yes" : "muted"}>
        {match ? "Sound matches" : state === "no" ? "Another moment" : state === "waiting" ? "Waiting" : state ? "Couldn't read it" : "Checking…"}
      </small>
    </button>
  );
}

/** One sound's shape between two moments. */
function Wave({ wave, from, to, mine }: { wave: Waveform | undefined; from: number; to: number; mine?: boolean }) {
  const n = 160;
  const at = (i: number) => wave?.levels[Math.round((from + ((to - from) * i) / n) / wave.step)] ?? 0;
  return (
    <svg className={`fix-wave ${mine ? "mine" : ""}`} viewBox={`0 0 ${n} 32`} preserveAspectRatio="none" aria-hidden="true">
      <path d={Array.from({ length: n }, (_, i) => `M${i + 0.5} ${16 - at(i) / 17}V${16.5 + at(i) / 17}`).join("")} />
    </svg>
  );
}

const gameSound = (w: Waveform[]) => w[1] ?? w[0];

/**
 * A frozen clip gets the picture of its match's replay: choose the recording of the
 * replay (its sound says whether it's the same moment), check the timing, save.
 * `found`: the recording and where it lines up, when Hindsight noticed by itself.
 */
export function ReplayFix({
  clip,
  clips,
  found,
  onClose,
  onSaved,
}: {
  clip: string;
  clips: ClipFile[];
  found?: { replay: string; at: ReplayMatch };
  onClose: () => void;
  /** `done`: the originals, when they should be deleted now. */
  onSaved: (path: string, done: string[]) => void;
}) {
  useTitles();
  const [list, setList] = useState<{ path: string; modified?: number }[] | null>(null);
  const [checked, setChecked] = useState<Record<string, Checked>>(found ? { [found.replay]: found.at } : {});
  const [pick, setPick] = useState<string | null>(found?.replay ?? null);
  const [step, setStep] = useState<1 | 2>(found ? 2 : 1);
  const [later, setLater] = useState(0);
  const [preview, setPreview] = useState<string | null>(null);
  const [waves, setWaves] = useState<[Waveform[], Waveform[]] | null>(null);
  const [remove, setRemove] = useState(() => remembered<"yes" | "no">("fixDeletes", "yes") === "yes");
  const [saving, setSaving] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  const dialog = useRef<HTMLDivElement>(null);
  const got = pick ? checked[pick] : undefined;
  const at = typeof got === "object" && "offset" in got ? got : null;

  useEffect(() => dialog.current?.focus(), []);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || saving) return;
      e.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose, saving]);

  // The recordings that could be the replay, once.
  const first = useRef(clips);
  useEffect(() => {
    api
      .frozenClips()
      .catch(() => [] as string[])
      .then((names) => setList(replaysFor(clip, first.current, names)));
  }, [clip]);

  // Compare their sound one at a time; in a match, again every 15 s until you're out of it.
  const next = step === 1 ? list?.find((c) => !checked[c.path] || checked[c.path] === "waiting")?.path : undefined;
  useEffect(() => {
    if (!next) return;
    let on = true;
    let again = 0;
    const say = (c: Checked) => on && setChecked((m) => ({ ...m, [next]: c }));
    api.replayMatch(clip, next).then(
      (m) => {
        say(m ?? "no");
        if (m && on) setPick((p) => p ?? next);
      },
      (e) => {
        if (!waiting(e)) return say({ err: errText(e) });
        say("waiting");
        if (on) again = window.setTimeout(() => setTries((n) => n + 1), 15_000);
      },
    );
    return () => {
      on = false;
      clearTimeout(again);
    };
  }, [clip, next, tries]);

  // The two together, to play; made again a moment after the sound is moved.
  useEffect(() => {
    if (step !== 2 || !pick || !at) return;
    let on = true;
    const t = window.setTimeout(() => {
      setErr(null);
      api.replayCombine(clip, pick, at, later, true).then(
        (p) => on && setPreview(p),
        (e) => on && setErr(errText(e)),
      );
    }, preview ? 500 : 0);
    return () => {
      on = false;
      clearTimeout(t);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `preview` only sets the wait
  }, [step, clip, pick, at, later]);
  useEffect(() => {
    if (step !== 2 || !pick) return;
    let on = true;
    Promise.all([api.clipWaveforms(pick), api.clipWaveforms(clip)]).then((w) => on && setWaves(w), () => {});
    return () => {
      on = false;
    };
  }, [step, clip, pick]);

  const browse = async () => {
    const f = await open({ multiple: false, filters: [{ name: "Video", extensions: ["mkv", "mp4", "mov", "webm"] }] }).catch(() => null);
    if (typeof f !== "string") return;
    setPick(null);
    setList((l) => [{ path: f }, ...(l ?? []).filter((c) => c.path !== f)]);
  };
  const save = async () => {
    if (!pick || !at) return;
    setSaving(true);
    setErr(null);
    try {
      const made = await api.replayCombine(clip, pick, at, later, false);
      // Only clips in the library: a file picked from elsewhere stays.
      onSaved(made, remove ? [clip, pick].filter((p) => clips.some((c) => c.path === p)) : []);
    } catch (e) {
      setErr(errText(e));
      setSaving(false);
    }
  };
  const inMatch = list?.some((c) => checked[c.path] === "waiting");
  return createPortal(
    <div className="modal-backdrop" onClick={() => !saving && onClose()}>
      <div ref={dialog} tabIndex={-1} className="modal fix-modal" role="dialog" aria-modal="true" aria-labelledby="fix-title" onClick={(e) => e.stopPropagation()}>
        {step === 1 ? (
          <>
            <h2 id="fix-title">Which clip has the picture?</h2>
            <p className="muted">
              In your game, play the match's replay at normal speed with its sound on, and save a clip of the same moment. It should be in this list.
            </p>
            <div className="fix-list">
              {list?.map((c) => <Row key={c.path} clip={c} state={checked[c.path]} on={pick === c.path} onPick={() => setPick(c.path)} />)}
              {list?.length === 0 && <p className="muted">No newer clips of this game yet.</p>}
            </div>
            {inMatch && <p className="muted">Hindsight compares the sound once you're out of your match, so it never costs you FPS.</p>}
            <div className="row">
              <button className="btn" onClick={() => void browse()}>
                Pick a file…
              </button>
              <span style={{ flex: 1 }} />
              <button className="btn" onClick={onClose}>
                Cancel
              </button>
              <button className="btn primary" disabled={!at} title={at ? undefined : "Choose a clip whose sound matches"} onClick={() => setStep(2)}>
                Line them up
              </button>
            </div>
          </>
        ) : (
          at && (
            <>
              <h2 id="fix-title">Check the timing</h2>
              <div className="fix-video">
                {preview ? <video key={preview} src={mediaSrc(preview)} controls autoPlay playsInline /> : !err && <span className="muted">Putting them together…</span>}
              </div>
              <div className="fix-waves">
                <span>Replay's sound</span>
                <Wave wave={waves ? gameSound(waves[0]) : undefined} from={at.from} to={at.to} />
                <span>Your sound</span>
                <Wave wave={waves ? gameSound(waves[1]) : undefined} from={at.from + at.offset - later} to={at.to + at.offset - later} mine />
              </div>
              <label className="fix-move">
                <span>Move your sound</span>
                <Slider min={-0.5} max={0.5} step={0.01} value={later} disabled={saving} onValue={setLater} aria-valuetext={`${Math.abs(later).toFixed(2)} seconds ${later < 0 ? "earlier" : "later"}`} />
                <small>{later ? `${Math.abs(later).toFixed(2)} s ${later < 0 ? "earlier" : "later"}` : "Lined up"}</small>
              </label>
              <p className="muted">Saves a new clip of about {fmtDuration(at.to - at.from)}, with every sound still on its own track.{remove ? "" : " Both originals stay."}</p>
              <label className="fix-delete">
                <input
                  type="checkbox"
                  checked={remove}
                  disabled={saving}
                  onChange={(e) => {
                    setRemove(e.target.checked);
                    remember("fixDeletes", e.target.checked ? "yes" : "no");
                  }}
                />
                <span>
                  Delete both originals after saving
                  <small>The frozen clip and the replay's recording, on the NAS too. Only the part above is kept. You can undo it.</small>
                </span>
              </label>
              {err && <p className="err-text">{err}</p>}
              <div className="row">
                <button className="btn" disabled={saving} onClick={() => { setPreview(null); setLater(0); setStep(1); }}>
                  Choose another
                </button>
                <span style={{ flex: 1 }} />
                <button className="btn" disabled={saving} onClick={onClose}>
                  Cancel
                </button>
                <button className="btn primary" disabled={saving} onClick={() => void save()}>
                  {saving ? "Saving…" : "Save new clip"}
                </button>
              </div>
            </>
          )
        )}
      </div>
    </div>,
    document.body,
  );
}
