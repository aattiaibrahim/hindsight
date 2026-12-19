import { AiProgress, useAiProgress } from "./AiProgress";
import { useSmoothPct } from "./smoothPct";
import { HighlightReview } from "./HighlightReview";
import { MomentsReview } from "./MomentsReview";
import { addScreenMoment, inOrder, isReal, keepReasons, pickBest, REASON_LABEL, since } from "./montageMoments";
import type { Found, Moment } from "./montageMoments";
import { buildHighlightProposal } from "./highlightProposal";
import type { ProposalTrim } from "./highlightProposal";
import { Select } from "./Select";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { Component, lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { api, ClipFile, errText, fmtDb, fmtTime, Waveform, mediaSrc } from "./api";
import { dbToGain, mediaCors, setLevel } from "./boost";
import { useMediaReady } from "./hooks";
import { Bookmark, Eye, Magnet, Pause, Play, Plus, SkipBack, SkipForward, Volume2 } from "lucide-react";
import { fitToBeats, loudestStart, onBeat, snapTrim, steady, timelineBeats } from "./beatGrid";
import type { Mark, Tempo } from "./beatGrid";
import { BeatReview } from "./BeatReview";
import type { BeatResult } from "./BeatReview";
import { GameIcon } from "./GameIcon";
import { useThumb } from "./hooks";
import { Slider } from "./Slider";
import { Music } from "lucide-react";
import { beatOffset, beatsFromWaveform, waveformPeak } from "./beatCandidates";
import { picksClips } from "./montagePromptPlan";
import type { MontagePromptPlan } from "./montagePromptPlan";
import { AiRequest, GAME_OPEN } from "./AiRequest";
const BeatSync = lazy(() => import("./BeatSync").then((m) => ({ default: m.BeatSync })));

class BeatTrialBoundary extends Component<{ children: ReactNode; onClose: () => void }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  render() {
    return this.state.failed ? createPortal(<div className="modal-backdrop"><div className="modal" role="alert">
      <h2>Couldn't open the beat-sync trial</h2>
      <p>You can continue editing your montage.</p>
      <button className="btn" onClick={this.props.onClose}>Close</button>
    </div></div>, document.body) : this.props.children;
  }
}

/** One piece of the montage: part of a clip. */
type Piece = { id: number; clip: ClipFile; start: number; end: number; length: number; volumeDb?: number };
type Transition = "cut" | "fade" | "crossfade" | "ramp";
type RampStrength = "subtle" | "medium" | "strong";
type Source = "random" | "range" | "edited" | "unedited";
type Take = "end" | "middle" | "start";
/** Make one for me's music choices, carried into the editor, which applies them once
 *  the song's beat is known. `peaks`: each piece's big moment, in its clip. */
type BeatPlan = { cuts: "bar" | "2bar" | "off"; start: "begin" | "loud"; peaks: number[]; ids: number[] };

const LENGTHS: [number, string][] = [
  [30, "30 s"],
  [60, "1 min"],
  [120, "2 min"],
  [180, "3 min"],
  [300, "5 min"],
  [600, "10 min"],
];
const PER_CLIP: [number, string][] = [
  [5, "5 s"],
  [10, "10 s"],
  [15, "15 s"],
  [20, "20 s"],
  [30, "30 s"],
  [0, "Whole clip"],
];

/** Names that say a clip came out of an edit. */
const EDIT_MARK = /\((trim|H\.264|rescued|audio|\d+ MB)( \d+)?\)|\(trim\)/i;

let nextId = 1;
const SONG_TYPES = ["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus"];

/** A typed request's sound and transition, carried from Make one for me into the editor. */
type StartStyle = Pick<MontagePromptPlan, "transition" | "songVolumeDb" | "clipVolumeDb">;
const key = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");
/** The newest 40 clips of a game between two times (ms), montages left out. */
function poolFor(clips: ClipFile[], game: string, start: number, end: number) {
  return clips
    .filter((c) => c.folder !== "Montages" && (game === "All" || key(c.folder) === key(game)) && c.modified >= start && c.modified <= end)
    .sort((a, b) => b.modified - a.modified)
    .slice(0, 40);
}
type Picked = { picked: Found<ClipFile>[]; skipped: Found<ClipFile>[]; steps: string[]; note: string };
/** The best real moments (kills, saves, marks) for up to `length` s, oldest first (or
 *  with the strongest last). Spots that are only loud count when the screen-reading AI
 *  sees a kill there (`feed`). Never padded: too few gives a shorter montage and a note.
 *  Null when stopped part way. */
async function bestMoments(pool: ClipFile[], length: number, order: MontagePromptPlan["order"], status: (s: string) => void, stopped: () => boolean, feed: boolean): Promise<Picked | null> {
  const found: Found<ClipFile>[] = [];
  const list = [...pool].reverse(); // oldest first, so it plays in the order it happened
  for (let k = 0; k < list.length; k++) {
    if (stopped()) return null;
    status(`Listening to clip ${k + 1} of ${list.length}…`);
    const clip = list[k];
    const [moments, info] = await Promise.all([api.clipMoments(clip.path).catch(() => []), api.probe(clip.path, String(clip.modified)).catch(() => null)]);
    if (!info || info.duration < 1) continue;
    for (const moment of moments) found.push({ clip, length: info.duration, order: k, moment });
  }
  if (stopped()) return null;
  let note = "";
  const steps = [];
  const kills = found.filter((f) => f.moment.reasons.includes("kill"));
  const killClips = new Set(kills.map((f) => f.clip.path)).size;
  steps.push(killClips ? `Kill times: ${killClips} auto clip${killClips === 1 ? "" : "s"}` : "Kill times: no auto clips here");
  steps.push(`Saves and marks: ${found.filter((f) => f.moment.reasons.some((r) => r === "saved" || r === "marked")).length}`);
  // The loudest spots with nothing real, checked by the screen-reading AI (at most 20, about 2 minutes).
  const loud = found.filter((f) => !isReal(f.moment)).sort((a, b) => b.moment.score - a.moment.score).slice(0, 20);
  if (!feed) steps.push("Kill feed: off");
  else if (loud.length && !(await api.montageVisionReady().catch(() => false))) {
    steps.push("Kill feed: not set up");
    note += "Set up Montage AI above to also read the kill feed. ";
  } else if (loud.length) {
    status(`Reading the kill feed at ${loud.length} loud spot${loud.length === 1 ? "" : "s"} (about ${Math.max(1, Math.round(loud.length / 9))} min)…`);
    try {
      const hits = await api.montageHighlights(loud.map((f) => ({ path: f.clip.path, start: f.moment.start, end: f.moment.end })));
      if (stopped()) return null;
      const seen = new Set<number>();
      for (const h of hits) {
        const f = loud[h.index];
        if (!f || h.kind === "win" || seen.has(h.index)) continue; // a round win alone isn't a highlight
        seen.add(h.index);
        f.moment = { ...f.moment, reasons: [...f.moment.reasons, "screen"], score: f.moment.score + 4, evidence: h.evidence };
      }
      steps.push(`Kill feed: ${loud.length} spots checked, ${seen.size} kill${seen.size === 1 ? "" : "s"}`);
    } catch (e) {
      if (stopped()) return null;
      if (errText(e) !== GAME_OPEN) throw e;
      steps.push("Kill feed: skipped, a game is open");
    }
  }
  const real = found.filter((f) => isReal(f.moment));
  let picked = pickBest(real, length);
  if (order === "bestLast" && picked.length > 1) {
    const best = picked.reduce((a, b) => (b.moment.score > a.moment.score ? b : a));
    picked = [...picked.filter((f) => f !== best), best];
  }
  const secs = picked.reduce((n, f) => n + f.moment.end - f.moment.start, 0);
  if (picked.length && secs < length - 5) note += `Only ${fmtTime(secs)} of real moments here, so the montage is shorter instead of padded. Pick more days for more.`;
  const skipped = found.filter((f) => !isReal(f.moment)).sort((a, b) => b.moment.score - a.moment.score).slice(0, 5);
  return { picked, skipped, steps, note: note.trim() };
}

/** Make one for me: one game, a stretch of days, the best moments by sound and saves. */
function MakeForMe({ clips, games, onCreate }: { clips: ClipFile[]; games: string[]; onCreate: (pieces: Piece[], song: string | null, plan: BeatPlan | null, style?: StartStyle) => void }) {
  // The game you played last, to start with.
  const [game, setGame] = useState(() => {
    const newest = clips.filter((c) => c.folder !== "Montages").sort((a, b) => b.modified - a.modified)[0];
    return games.find((g) => newest && key(g) === key(newest.folder)) ?? "All";
  });
  const [when, setWhen] = useState<"today" | "week" | "month" | "range">("week");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [length, setLength] = useState(60);
  const [song, setSong] = useState<string | null>(null);
  const [cuts, setCuts] = useState<BeatPlan["cuts"]>("bar");
  const [songStart, setSongStart] = useState<BeatPlan["start"]>("loud");
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [feed, setFeed] = useState(true);
  const [result, setResult] = useState<(Picked & { use: (picked: Found<ClipFile>[]) => void }) | null>(null);
  const stopped = useRef(0);
  const range = (w: typeof when, f: string, t: string) => [w === "range" ? (f ? new Date(f).getTime() : 0) : since(w), w === "range" && t ? new Date(t).getTime() + 86_400_000 : Infinity] as const;
  const pool = useMemo(() => poolFor(clips, game, ...range(when, from, to)), [clips, game, when, from, to]);
  const pickSong = async () => {
    const f = await open({ title: "Choose a song", filters: [{ name: "Music", extensions: SONG_TYPES }] });
    if (typeof f === "string") setSong(f);
  };
  const make = async (o?: { pool: ClipFile[]; length: number; cuts: BeatPlan["cuts"]; order?: MontagePromptPlan["order"]; style?: StartStyle }) => {
    const run = ++stopped.current;
    setError("");
    try {
      const r = await bestMoments(o?.pool ?? pool, o?.length ?? length, o?.order, setBusy, () => run !== stopped.current, feed);
      if (!r) return;
      if (!r.picked.length && !r.skipped.length) {
        setError("No kills, saves or marks found in these clips. Try a longer stretch of days, or build one yourself below.");
        return;
      }
      const use = (picked: Found<ClipFile>[]) => {
        const pieces = picked.map((f) => ({ id: nextId++, clip: f.clip, start: f.moment.start, end: f.moment.end, length: f.length }));
        const plan: BeatPlan | null = song ? { cuts: o?.cuts ?? cuts, start: songStart, peaks: picked.map((f) => f.moment.at), ids: pieces.map((p) => p.id) } : null;
        onCreate(pieces, song, plan, o?.style);
      };
      setResult({ ...r, use });
    } catch (e) {
      if (run === stopped.current) setError(errText(e));
    } finally {
      if (run === stopped.current) setBusy(null);
    }
  };
  return (
    <div className="make-for-me">
      <div className="mfm-head">
        <div>
          <h3>Make one for me</h3>
          <small className="muted">Hindsight picks your kills, the moments you saved or marked, and, with the kill feed on, kills the AI sees on screen. Loud sound on its own doesn't count.</small>
        </div>
      </div>
      <AiRequest
        games={games.filter((g) => g !== "All")}
        hasSong={!!song}
        songDb={-6}
        clipDb={0}
        busy={!!busy}
        onApply={(p) => {
          const g = p.game ?? game;
          const w = p.when === "all" ? "range" : (p.when ?? when);
          const f = p.when === "all" ? "" : from;
          const t = p.when === "all" ? "" : to;
          setGame(g);
          setWhen(w);
          setFrom(f);
          setTo(t);
          if (p.lengthSec) setLength(p.lengthSec);
          if (p.beatCuts) setCuts(p.beatCuts);
          void make({ pool: poolFor(clips, g, ...range(w, f, t)), length: p.lengthSec ?? length, cuts: p.beatCuts ?? cuts, order: p.order, style: { transition: p.transition, songVolumeDb: p.songVolumeDb, clipVolumeDb: p.clipVolumeDb } });
        }}
      />
      <div className="mfm-grid">
        <span className="mfm-label">Game</span>
        <div className="chips">
          {games.map((g) => (
            <button key={g} className={`chip game-chip ${game === g ? "on" : ""}`} onClick={() => setGame(g)}>
              {g !== "All" && <GameIcon name={g} size={16} />}
              {g}
            </button>
          ))}
        </div>
        <span className="mfm-label">When</span>
        <div className="chips">
          {([["today", "Today"], ["week", "This week"], ["month", "This month"], ["range", "Pick dates"]] as const).map(([v, l]) => (
            <button key={v} className={`chip ${when === v ? "on" : ""}`} onClick={() => setWhen(v)}>{l}</button>
          ))}
          {when === "range" && (
            <span className="row" style={{ gap: 8 }}>
              <input type="date" className="text-input date" value={from} onChange={(e) => setFrom(e.target.value)} aria-label="From" />
              <span className="muted">to</span>
              <input type="date" className="text-input date" value={to} onChange={(e) => setTo(e.target.value)} aria-label="To" />
            </span>
          )}
        </div>
        <span className="mfm-label">Length</span>
        <div className="chips">
          {([[30, "30 s"], [60, "1 min"], [120, "2 min"], [300, "5 min"]] as const).map(([s, l]) => (
            <button key={s} className={`chip ${length === s ? "on" : ""}`} onClick={() => setLength(s)}>{l}</button>
          ))}
        </div>
        <span className="mfm-label">Song</span>
        <div className="chips">
          <button className="chip" onClick={pickSong}><Music size={14} /> {song ? song.split(String.fromCharCode(92)).pop() : "Add a song (optional)"}</button>
          {song && <button className="chip" onClick={() => setSong(null)}>No song</button>}
        </div>
        {song && (
          <>
            <span className="mfm-label">Cuts</span>
            <div className="chips">
              {([["bar", "On the beat, every bar"], ["2bar", "Slower, every 2 bars"], ["off", "Not to the music"]] as const).map(([v, l]) => (
                <button key={v} className={`chip ${cuts === v ? "on" : ""}`} onClick={() => setCuts(v)}>{l}</button>
              ))}
            </div>
            <span className="mfm-label">Song starts</span>
            <div className="chips">
              {([["begin", "From the beginning"], ["loud", "At the loudest part"]] as const).map(([v, l]) => (
                <button key={v} className={`chip ${songStart === v ? "on" : ""}`} onClick={() => setSongStart(v)}>{l}</button>
              ))}
            </div>
          </>
        )}
      </div>
      <label className="row mfm-feed">
        <input type="checkbox" className="switch" checked={feed} onChange={(e) => setFeed(e.target.checked)} />
        <span>
          Read the kill feed with AI
          <small className="muted">For clips without kill times: checks the loudest spots for a kill on screen. Takes a minute or two.</small>
        </span>
      </label>
      {result && (
        <MomentsReview
          found={result.picked}
          skipped={result.skipped}
          summary={{ title: result.picked.length ? `Picked ${result.picked.length} moment${result.picked.length === 1 ? "" : "s"} · ${fmtTime(result.picked.reduce((n, f) => n + f.moment.end - f.moment.start, 0))}` : "No real moments found", steps: result.steps, note: result.picked.length ? result.note : `Nothing here had a kill, save or mark. Tick a skipped spot to use it anyway, or pick more days.${result.note ? " " + result.note : ""}` }}
          onUse={(picked) => { setResult(null); result.use(picked); }}
          onClose={() => setResult(null)}
        />
      )}
      <div className="row mfm-go">
        <span className="muted" role="status">{busy ?? error ?? ""}{!busy && !error ? `${pool.length} clip${pool.length === 1 ? "" : "s"} to look through${pool.length === 40 ? " (the newest 40)" : ""}.` : ""}</span>
        {busy && <button className="btn" onClick={() => { stopped.current++; setBusy(null); void api.cancelMontagePrompt().catch(() => {}); }}>Stop</button>}
        <button className="btn primary" disabled={!!busy || pool.length === 0} onClick={() => void make()}>{busy ? "Finding moments…" : "Make my montage"}</button>
      </div>
    </div>
  );
}

/** Shuffled, then taking turns between games (one from each in turn), so a game
 *  with most of the clips doesn't fill the whole montage. */
function spread(list: ClipFile[]) {
  const key = (c: ClipFile) => c.folder.toLowerCase().replace(/[^a-z0-9]/g, "");
  const groups = new Map<string, ClipFile[]>();
  for (const c of shuffle(list)) {
    const k = key(c);
    if (!groups.has(k)) groups.set(k, []);
    groups.get(k)!.push(c);
  }
  const queues = shuffle([...groups.values()]);
  const out: ClipFile[] = [];
  while (queues.some((q) => q.length)) for (const q of queues) if (q.length) out.push(q.shift()!);
  return out;
}

function shuffle<T>(list: T[]) {
  const a = [...list];
  for (let i = a.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [a[i], a[j]] = [a[j], a[i]];
  }
  return a;
}

/** The part of a clip to use: the last N seconds (where a replay's action usually is), the middle or the start. */
function cut(length: number, seconds: number, take: Take): [number, number] {
  if (!seconds || seconds >= length) return [0, length];
  if (take === "start") return [0, seconds];
  if (take === "middle") return [(length - seconds) / 2, (length + seconds) / 2];
  return [length - seconds, length];
}

const total = (p: Piece[]) => p.reduce((n, x) => n + (x.end - x.start), 0);

/** Step 1: what kind of montage. */
function Setup({ clips, untrimmed, onCreate }: { clips: ClipFile[]; untrimmed: ClipFile[] | null; onCreate: (pieces: Piece[], song?: string | null, plan?: BeatPlan | null, style?: StartStyle) => void }) {
  const [length, setLength] = useState(120);
  const [source, setSource] = useState<Source>("random");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [game, setGame] = useState("All");
  const [perClip, setPerClip] = useState(15);
  const [take, setTake] = useState<Take>("end");
  const [edited, setEdited] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.editedClips().then((l) => setEdited(new Set(l))).catch(() => {});
  }, []);
  // One chip per game, whatever the folder's spelling ("VALORANT" and "Valorant").
  const key = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");
  const games = useMemo(() => {
    const by = new Map<string, string>();
    for (const c of clips) if (c.folder !== "Montages" && !by.has(key(c.folder))) by.set(key(c.folder), c.folder);
    return ["All", ...[...by.values()].sort()];
  }, [clips]);
  // Trimmed or not, by the same rule as To trim (so "Untrimmed" is exactly that list).
  const waiting = useMemo(() => (untrimmed ? new Set(untrimmed.map((c) => c.path)) : null), [untrimmed]);
  const isEdited = (c: ClipFile) => (waiting ? !waiting.has(c.path) : edited.has(c.path) || EDIT_MARK.test(c.name) || /^edits$/i.test(c.folder));
  const pool = clips.filter((c) => {
    if (c.folder === "Montages") return false;
    if (game !== "All" && key(c.folder) !== key(game)) return false;
    if (source === "edited" && !isEdited(c)) return false;
    if (source === "unedited" && isEdited(c)) return false;
    if (source === "range") {
      if (from && c.modified < new Date(from).getTime()) return false;
      if (to && c.modified > new Date(to).getTime() + 86_400_000) return false;
    }
    return true;
  });

  const create = async () => {
    setBusy(true);
    // A time frame plays in order; everything else is a fair mix across your games.
    const order = source === "range" ? [...pool].sort((a, b) => a.modified - b.modified) : spread(pool);
    const out: Piece[] = [];
    for (const clip of order) {
      if (total(out) >= length) break;
      const info = await api.probe(clip.path, String(clip.modified)).catch(() => null);
      if (!info || info.duration < 1) continue;
      const [start, end] = cut(info.duration, perClip, take);
      out.push({ id: nextId++, clip, start, end, length: info.duration });
    }
    // Trim the last piece so the montage lands on the length asked for.
    const over = total(out) - length;
    const last = out[out.length - 1];
    if (last && over > 0 && last.end - last.start - over >= 2) last.start += over;
    setBusy(false);
    onCreate(out);
  };

  return (
    <div className="montage-setup">
      <MakeForMe clips={clips} games={games} onCreate={onCreate} />
      <div className="setup-or"><span>or build one yourself</span></div>
      <div className="setup-q">
        <h3>How long should it be?</h3>
        <div className="chips">
          {LENGTHS.map(([s, l]) => (
            <button key={s} className={`chip ${length === s ? "on" : ""}`} onClick={() => setLength(s)}>
              {l}
            </button>
          ))}
        </div>
      </div>
      <div className="setup-q">
        <h3>Which clips?</h3>
        <div className="setup-cards">
          {(
            [
              ["random", "Random clips", "A shuffle of your library"],
              ["range", "From a time frame", "Between two dates, in order"],
              ["edited", "Trimmed clips", "Ones you've trimmed or kept whole"],
              ["unedited", "Untrimmed clips", "The ones waiting in To trim"],
            ] as [Source, string, string][]
          ).map(([v, t, d]) => (
            <button key={v} className={`setup-card ${source === v ? "on" : ""}`} onClick={() => setSource(v)}>
              <strong>{t}</strong>
              <small>{d}</small>
            </button>
          ))}
        </div>
        {source === "range" && (
          <div className="row" style={{ gap: 8 }}>
            <input type="date" className="text-input date" value={from} onChange={(e) => setFrom(e.target.value)} aria-label="From" />
            <span className="muted">to</span>
            <input type="date" className="text-input date" value={to} onChange={(e) => setTo(e.target.value)} aria-label="To" />
          </div>
        )}
      </div>
      <div className="setup-q">
        <h3>Game</h3>
        <div className="chips">
          {games.map((g) => (
            <button key={g} className={`chip game-chip ${game === g ? "on" : ""}`} onClick={() => setGame(g)}>
              {g !== "All" && <GameIcon name={g} size={16} />}
              {g}
            </button>
          ))}
        </div>
      </div>
      <div className="setup-q">
        <h3>How much of each clip?</h3>
        <div className="chips">
          {PER_CLIP.map(([s, l]) => (
            <button key={s} className={`chip ${perClip === s ? "on" : ""}`} onClick={() => setPerClip(s)}>
              {l}
            </button>
          ))}
        </div>
        {perClip > 0 && (
          <div className="seg" role="group" aria-label="Which part">
            {(
              [
                ["end", "The end (where replays put the action)"],
                ["middle", "The middle"],
                ["start", "The start"],
              ] as [Take, string][]
            ).map(([v, l]) => (
              <button key={v} className={take === v ? "on" : ""} onClick={() => setTake(v)}>
                {l}
              </button>
            ))}
          </div>
        )}
      </div>
      <div className="row" style={{ justifyContent: "flex-end", gap: 12 }}>
        <span className="muted">
          {pool.length} clip{pool.length === 1 ? "" : "s"} to choose from. You can change everything afterwards.
        </span>
        <button className="btn primary" disabled={busy || pool.length === 0} onClick={create}>
          {busy ? "Picking clips…" : "Create montage"}
        </button>
      </div>
    </div>
  );
}

/** One kind of highlight to look for, as a tickable card. */
function LookOpt({ icon, title, sub, on, set }: { icon: ReactNode; title: string; sub: string; on: boolean; set: (v: boolean) => void }) {
  return (
    <label className={`look-opt ${on ? "on" : ""}`}>
      <span className="look-icon" aria-hidden="true">{icon}</span>
      <span className="look-text">
        <b>{title}</b>
        <small>{sub}</small>
      </span>
      <input type="checkbox" checked={on} onChange={(e) => set(e.target.checked)} />
    </label>
  );
}

/** A clip block on the video track. */
function Block({
  p,
  px,
  selected,
  onSelect,
  onTrim,
  onDragStart,
}: {
  p: Piece;
  px: number;
  selected: boolean;
  onSelect: () => void;
  onTrim: (edge: "start" | "end", e: React.PointerEvent) => void;
  onDragStart: (e: React.PointerEvent) => void;
}) {
  const thumb = useThumb(p.clip.path, p.clip.modified);
  const w = Math.max(18, (p.end - p.start) * px);
  return (
    <div
      className={`tl-block ${selected ? "on" : ""}`}
      style={{ width: w, backgroundImage: thumb ? `url("${thumb}")` : undefined }}
      onPointerDown={(e) => {
        if ((e.target as HTMLElement).classList.contains("tl-handle")) return;
        onSelect();
        onDragStart(e);
      }}
      title={`${p.clip.name}: ${fmtTime(p.start)}–${fmtTime(p.end)}`}
    >
      <span className="tl-handle left" onPointerDown={(e) => onTrim("start", e)} />
      <span className="tl-block-name">
        <GameIcon name={p.clip.folder} size={13} />
        {w > 70 && p.clip.name}
      </span>
      <span className="tl-handle right" onPointerDown={(e) => onTrim("end", e)} />
    </div>
  );
}

function SongWave({ wave, width, songDuration, offset, timelineLength, marks }: { wave: Waveform | null; width: number; songDuration: number; offset: number; timelineLength: number; marks?: Mark[] }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c || !wave || !width || !Number.isFinite(wave.step) || wave.step <= 0 || songDuration <= 0 || timelineLength <= 0) return;
    const dpr = window.devicePixelRatio || 1;
    const h = c.clientHeight;
    c.width = Math.round(width * dpr);
    c.height = Math.round(h * dpr);
    const g = c.getContext("2d")!;
    g.scale(dpr, dpr);
    // The beat behind the wave: a faint tick every beat, a brighter one every bar
    // (beats only when there's room between them).
    if (marks?.length) {
      const pxBeat = marks.length > 1 ? ((marks[1].at - marks[0].at) / timelineLength) * width : width;
      for (const m of marks) {
        if (!m.bar && pxBeat < 6) continue;
        const x = Math.round((m.at / timelineLength) * width) + 0.5;
        if (x > width) break;
        g.fillStyle = m.bar ? "rgba(255, 255, 255, 0.42)" : "rgba(255, 255, 255, 0.14)";
        g.fillRect(x, m.bar ? 0 : h * 0.6, 1, m.bar ? h : h * 0.4);
      }
    }
    g.fillStyle = getComputedStyle(c).color;
    for (let x = 0; x < width; x += 3) {
      const start = offset + (x / width) * timelineLength;
      const end = offset + (Math.min(width, x + 3) / width) * timelineLength;
      const peak = waveformPeak(wave.levels, wave.step, songDuration, start, end);
      const bh = Math.max(1, (peak / 255) * (h - 4));
      g.fillRect(x, (h - bh) / 2, 2, bh);
    }
  }, [wave, width, songDuration, offset, timelineLength, marks]);
  return <canvas ref={ref} className="song-wave" style={{ width }} />;
}

/** Step 2: the editor. Preview, a video track, a music track, export. */
function Editor({
  pieces,
  setPieces,
  clips,
  onBack,
  onOpen,
  initialSong,
  beatPlan,
  onPlanUsed,
  startStyle,
}: {
  pieces: Piece[];
  setPieces: (p: Piece[]) => void;
  clips: ClipFile[];
  onBack: () => void;
  onOpen: (path: string) => void;
  initialSong?: string | null;
  beatPlan?: BeatPlan | null;
  onPlanUsed?: () => void;
  startStyle?: StartStyle | null;
}) {
  const [sel, setSel] = useState<number | null>(pieces[0]?.id ?? null);
  const [px, setPx] = useState(12); // pixels per second
  const [time, setTime] = useState(0);
  const timeNow = useRef(0);
  timeNow.current = time;
  const [playing, setPlaying] = useState(false);
  const [song, setSong] = useState<{ path: string; name: string; duration: number; wave: Waveform | null } | null>(null);
  const [songDb, setSongDb] = useState(startStyle?.songVolumeDb ?? -6);
  const [songOffset, setSongOffset] = useState(0);
  const [syncOpen, setSyncOpen] = useState(false);
  const [visionReady, setVisionReady] = useState(false);
  const [highlightBusy, setHighlightBusy] = useState(false);
  const [highlightError, setHighlightError] = useState("");
  const [proposal, setProposal] = useState<{pieces:(Piece & ProposalTrim)[]; signature:string; fromMoments?: boolean} | null>(null);
  const [audioOpen, setAudioOpen] = useState(false);
  const audioTouched = useRef(false);
  const highlightPending = useRef(false);
  const requestEpoch = useRef(0);
  const progress = useAiProgress(highlightBusy);
  useEffect(() => {
    let alive = true;
    void api.montageVisionReady().then(r => { if (alive) setVisionReady(r); }).catch(() => {});
    void api.getSettings().then(s => { if (alive && !audioTouched.current) setAudioOpen(!!s.showAudioControls); }).catch(() => {});
    return () => { alive = false; requestEpoch.current++; if (highlightPending.current) void api.cancelMontagePrompt().catch(() => {}); };
  }, []);
  const [songWaveState, setSongWaveState] = useState<"idle" | "loading" | "ready" | "error">("idle");
  const songRequest = useRef(0);
  // The song's beat: found when it's added, for snapping cuts and Make one for me.
  const [tempo, setTempo] = useState<Tempo | null>(null);
  const [tempoState, setTempoState] = useState<"idle" | "loading" | "ready">("idle");
  const [snap, setSnap] = useState(true);
  const [beatNote, setBeatNote] = useState("");
  const [beatReview, setBeatReview] = useState<{ result: BeatResult; pieces: Piece[]; signature: string } | null>(null);
  const [clipDb, setClipDb] = useState(startStyle?.clipVolumeDb ?? 0);
  const [height, setHeight] = useState(1080);
  const [fps, setFps] = useState(60);
  const [transition, setTransition] = useState<Transition>(startStyle?.transition ?? "cut");
  const [transitionSecs, setTransitionSecs] = useState(0.5);
  const [rampStrength, setRampStrength] = useState<RampStrength>("medium");
  const [render, setRender] = useState<{ progress: number; out?: string; err?: string } | null>(null);
  const renderPct = useSmoothPct(render && !render.out && !render.err ? render.progress * 100 : null);
  const [binQuery, setBinQuery] = useState("");
  const [picking, setPicking] = useState(false);
  const mediaReady = useMediaReady();
  const video = useRef<HTMLVideoElement>(null);
  const audio = useRef<HTMLAudioElement>(null);
  const playingIdx = useRef(-1);
  const length = total(pieces);
  // Cuts on the beat need straight joins: crossfades and speed ramps move them on export.
  const beatJoins = transition === "cut" || transition === "fade" || pieces.length < 2;
  const beatOn = !!song && song.duration > 0 && steady(tempo);
  // A minute past the end, so a trim that lengthens the montage still finds beats.
  const marks = useMemo(() => (song && song.duration > 0 && steady(tempo) ? timelineBeats(tempo, song.duration, songOffset, length + 60) : []), [song, tempo, songOffset, length]);
  const marksNow = useRef(marks);
  marksNow.current = marks;
  const snapping = beatOn && beatJoins && snap;
  const snappingNow = useRef(snapping);
  snappingNow.current = snapping;
  const songBeats = useMemo(() => song?.wave && song.duration > 0
    ? beatsFromWaveform(song.wave.levels, song.wave.step, song.duration) : [], [song?.wave, song?.duration]);
  const nearbyBeats = useMemo(() => songBeats
    .filter((beat) => song && beatOffset(time, beat, song.duration) !== null)
    .sort((a, b) => Math.abs(a - (songOffset + time)) - Math.abs(b - (songOffset + time)))
    .slice(0, 12).sort((a, b) => a - b), [songBeats, song, time, songOffset]);

  const proposalSignature = JSON.stringify({pieces, song:song?.path, duration:song?.duration, songOffset, songDb, clipDb, transition});
  const signatureNow = useRef(proposalSignature); signatureNow.current = proposalSignature;
  const findHighlights = async (allowGame = false) => {
    if (highlightPending.current) return;
    const epoch = ++requestEpoch.current;
    highlightPending.current = true; setHighlightBusy(true); setHighlightError("");
    video.current?.pause(); audio.current?.pause(); setPlaying(false);
    const signature = proposalSignature;
    try {
      if (!visionReady) { await api.setupMontageVision(allowGame); setVisionReady(await api.montageVisionReady()); return; }
      const found = await api.montageHighlights(pieces.map(p => ({path:p.clip.path,start:p.start,end:p.end})), allowGame);
      if (epoch !== requestEpoch.current) return;
      if (signature !== signatureNow.current) throw new Error("Your montage changed during analysis. Run suggestions again to use the current edit.");
      if (!found.length) { setHighlightError("No consistent visual highlights found in these selections. Try a different clip or range; your montage is unchanged."); return; }
      const trims = buildHighlightProposal(pieces, found, songBeats, song?.duration ?? 0, songOffset);
      setProposal({pieces:pieces.map((p,i) => ({...p,...trims[i]})),signature});
    } catch(e) { if(epoch === requestEpoch.current) setHighlightError(errText(e)); }
    finally { if(epoch === requestEpoch.current) { highlightPending.current=false;setHighlightBusy(false); } }
  };
  // Find highlights by sound, saves and marks (and the screen, if ticked): every clip in
  // the montage, the whole clip, then a list to pick from.
  const [look, setLook] = useState({ sound: true, saves: true, screen: false });
  const [momentBusy, setMomentBusy] = useState<string | null>(null);
  const [momentList, setMomentList] = useState<Found<ClipFile>[] | null>(null);
  const [markKey, setMarkKey] = useState("");
  useEffect(() => { void api.getSettings().then((s) => setMarkKey(s.markHotkey ?? "")).catch(() => {}); }, []);
  // allowGame: the user chose Run anyway while a game is open.
  const findAll = async (allowGame = false) => {
    if (look.screen && !visionReady) return findHighlights(allowGame); // sets it up first
    if (highlightPending.current || momentBusy !== null) return;
    const epoch = ++requestEpoch.current;
    setHighlightError("");
    video.current?.pause(); audio.current?.pause(); setPlaying(false);
    const order = [...new Map(pieces.map((p, i) => [p.clip.path, { clip: p.clip, i }])).values()];
    const byClip = new Map<string, { clip: ClipFile; order: number; length: number; list: Moment[] }>();
    try {
      if (look.sound || look.saves) {
        for (let k = 0; k < order.length; k++) {
          if (epoch !== requestEpoch.current) return;
          setMomentBusy(`Listening to clip ${k + 1} of ${order.length}…`);
          const { clip, i } = order[k];
          const [found, info] = await Promise.all([api.clipMoments(clip.path), api.probe(clip.path, String(clip.modified))]);
          const list = found.map((m) => keepReasons(m, look)).filter((m): m is Moment => !!m);
          byClip.set(clip.path, { clip, order: i, length: info.duration, list });
        }
      }
      if (look.screen) {
        setMomentBusy(null);
        highlightPending.current = true; setHighlightBusy(true);
        const hits = await api.montageHighlights(pieces.map((p) => ({ path: p.clip.path, start: p.start, end: p.end })), allowGame);
        if (epoch !== requestEpoch.current) return;
        for (const h of hits) {
          const p = pieces[h.index];
          if (!p) continue;
          const c = byClip.get(p.clip.path) ?? { clip: p.clip, order: h.index, length: p.length, list: [] };
          c.list = addScreenMoment(c.list, h.moment, c.length, h.evidence);
          byClip.set(p.clip.path, c);
        }
      }
      if (epoch !== requestEpoch.current) return;
      const found = inOrder([...byClip.values()].flatMap((c) => c.list.map((moment) => ({ clip: c.clip, length: c.length, order: c.order, moment }))));
      if (!found.length) setHighlightError("No highlights found in these clips. Try ticking more kinds, or other clips. Your montage is unchanged.");
      else setMomentList(found);
    } catch (e) {
      if (epoch === requestEpoch.current) setHighlightError(errText(e));
    } finally {
      if (epoch === requestEpoch.current) { setMomentBusy(null); highlightPending.current = false; setHighlightBusy(false); }
    }
  };
  const stopFinding = async () => {
    if (highlightBusy) return stopAi();
    requestEpoch.current++;
    setMomentBusy(null);
    setHighlightError("Stopped. Nothing was changed.");
  };
  const momentPieces = (picked: Found<ClipFile>[]): Piece[] => picked.map((f) => ({ id: nextId++, clip: f.clip, start: f.moment.start, end: f.moment.end, length: f.length }));
  const applyMoments = (picked: Found<ClipFile>[]) => {
    video.current?.pause(); audio.current?.pause(); setPlaying(false); setTime(0); playingIdx.current = -1;
    const next = momentPieces(picked);
    setPieces(next); setSel(next[0]?.id ?? null); setMomentList(null);
  };
  const previewMoments = (picked: Found<ClipFile>[]) => {
    video.current?.pause(); audio.current?.pause(); setPlaying(false);
    setProposal({ pieces: momentPieces(picked).map((p, i) => ({ ...p, moment: picked[i].moment.at, evidence: picked[i].moment.reasons.map((r) => REASON_LABEL[r]).join(", "), aligned: false })), signature: proposalSignature, fromMoments: true });
  };
  const stopAi = async () => { requestEpoch.current++; try { await api.cancelMontagePrompt(); } catch(e) {setHighlightError(errText(e));} finally {highlightPending.current=false;setHighlightBusy(false);setHighlightError("Analysis stopped. Nothing was changed.");} };

  // Where the playhead is: which piece, and how far into the clip.
  const locate = useCallback(
    (t: number) => {
      let acc = 0;
      for (let i = 0; i < pieces.length; i++) {
        const d = pieces[i].end - pieces[i].start;
        if (t < acc + d || i === pieces.length - 1) return { i, local: pieces[i].start + Math.min(d, Math.max(0, t - acc)), base: acc };
        acc += d;
      }
      return null;
    },
    [pieces],
  );
  const show = useCallback(
    (t: number, play: boolean) => {
      const v = video.current;
      const at = locate(t);
      if (!v || !at) return;
      const p = pieces[at.i];
      const src = mediaSrc(p.clip.path);
      if (!src) return; // the player's address isn't known yet
      if (playingIdx.current !== at.i || !v.src.endsWith(encodeURI(src).split("/").pop() ?? "")) {
        playingIdx.current = at.i;
        const cors = mediaCors(src);
        if (cors && v.crossOrigin !== cors) v.crossOrigin = cors;
        v.src = src;
      }
      v.currentTime = at.local;
      setLevel(v, gainOf(p), false);
      if (play) v.play().catch(() => {});
      const a = audio.current;
      if (a && song) {
        a.currentTime = (songOffset + t) % Math.max(1, song.duration);
        setLevel(a, dbToGain(songDb), false);
        if (play) a.play().catch(() => {});
        else a.pause();
      }
    },
    [locate, pieces, clipDb, song, songOffset, songDb],
  );
  // A clip's volume in the preview: the overall clips volume plus its own (above 100%
  // too: boost.ts plays it louder, as the saved montage will be).
  function gainOf(p: Piece) {
    if (clipDb <= -60 || (p.volumeDb ?? 0) <= -60) return 0;
    return dbToGain(clipDb + (p.volumeDb ?? 0));
  }
  const seek = (t: number) => {
    const c = Math.max(0, Math.min(length, t));
    setTime(c);
    show(c, playing);
  };
  const togglePlay = () => {
    if (playing) {
      video.current?.pause();
      audio.current?.pause();
      setPlaying(false);
    } else {
      setPlaying(true);
      show(time >= length - 0.05 ? 0 : time, true);
    }
  };
  // Follow the video while it plays, and step to the next piece at each piece's end.
  const onTime = () => {
    const v = video.current;
    const at = playingIdx.current;
    if (!v || at < 0 || !pieces[at]) return;
    const p = pieces[at];
    const base = pieces.slice(0, at).reduce((n, x) => n + (x.end - x.start), 0);
    setTime(base + Math.max(0, v.currentTime - p.start));
    if (v.currentTime >= p.end - 0.03 && playing) {
      if (at + 1 < pieces.length) show(base + (p.end - p.start) + 0.001, true);
      else {
        v.pause();
        audio.current?.pause();
        setPlaying(false);
      }
    }
  };
  // Show the first frame as soon as the player can load clips (it may not be ready
  // when the editor opens), and again when the montage changes under the playhead.
  useEffect(() => {
    if (mediaReady && !playing) show(Math.min(time, Math.max(0, length - 0.05)), false);
  }, [mediaReady, pieces]); // eslint-disable-line react-hooks/exhaustive-deps
  // Volumes apply straight away while it plays (they used to wait for the next play).
  useEffect(() => {
    const v = video.current;
    const at = locate(time);
    if (v && at) setLevel(v, gainOf(pieces[at.i]), false);
  }, [clipDb, pieces]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (audio.current) setLevel(audio.current, dbToGain(songDb), false);
  }, [songDb]);
  // Changing the song start or adding a song must update the current preview,
  // not wait for the next seek. Metadata may not be ready on the first render.
  useEffect(() => {
    const a = audio.current;
    if (!a || !song || song.duration <= 0) return;
    const sync = () => {
      try { a.currentTime = (songOffset + timeNow.current) % song.duration; } catch { return; }
      setLevel(a, dbToGain(songDb), false);
      if (playing) void a.play().catch(() => {});
    };
    if (a.readyState >= 1) sync();
    else a.addEventListener("loadedmetadata", sync, { once: true });
    return () => a.removeEventListener("loadedmetadata", sync);
  }, [song?.path, song?.duration, songOffset, songDb, playing]); // eslint-disable-line react-hooks/exhaustive-deps
  // The start of each piece on the montage's clock, for jumping clip to clip.
  const starts = useMemo(() => {
    let acc = 0;
    return pieces.map((p) => {
      const s = acc;
      acc += p.end - p.start;
      return s;
    });
  }, [pieces]);
  const jump = (dir: -1 | 1) => {
    const cur = locate(time)?.i ?? 0;
    // Back: to this clip's start, or the one before if already there.
    const i = dir < 0 ? (time - (starts[cur] ?? 0) > 0.5 ? cur : cur - 1) : cur + 1;
    if (i < 0) return seek(0);
    if (i >= pieces.length) return seek(length);
    seek(starts[i] + 0.001);
  };
  // Space plays and pauses (not while typing).
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (syncOpen || proposal || beatReview || e.code !== "Space" || /INPUT|TEXTAREA|SELECT/.test(t.tagName) || t.isContentEditable) return;
      e.preventDefault();
      togglePlay();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });

  useEffect(() => {
    const un = listen<number>("montage-progress", (e) => setRender((r) => (r && !r.out && !r.err ? { progress: e.payload } : r)));
    return () => {
      un.then((f) => f());
    };
  }, []);

  const update = (id: number, f: (p: Piece) => Piece) => setPieces(pieces.map((p) => (p.id === id ? f(p) : p)));
  const selected = pieces.find((p) => p.id === sel) ?? null;

  // Trim a block by dragging its edge.
  const trim = (p: Piece, edge: "start" | "end") => (e: React.PointerEvent) => {
    e.stopPropagation();
    setSel(p.id);
    const x0 = e.clientX;
    const s0 = p.start;
    const e0 = p.end;
    // Where this clip starts on the timeline (what's before it doesn't change while trimming).
    const idx = pieces.findIndex((q) => q.id === p.id);
    const cursor = pieces.slice(0, Math.max(0, idx)).reduce((n, q) => n + (q.end - q.start), 0);
    const move = (ev: PointerEvent) => {
      const d = (ev.clientX - x0) / px;
      update(p.id, (q) => {
        const next = edge === "start" ? { ...q, start: Math.max(0, Math.min(e0 - 0.5, s0 + d)) } : { ...q, end: Math.min(q.length, Math.max(s0 + 0.5, e0 + d)) };
        // Snap the cut after this clip to the nearest beat (within 8 px; hold Alt not to).
        if (!snappingNow.current || ev.altKey) return next;
        const [start, end] = snapTrim(cursor, next.start, next.end, next.length, edge, marksNow.current, 8 / px);
        return { ...next, start, end };
      });
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  // Drag a block sideways to move it.
  const track = useRef<HTMLDivElement>(null);
  const drag = (p: Piece) => (e: React.PointerEvent) => {
    const x0 = e.clientX;
    let moved = false;
    let order = pieces;
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - x0) < 6) return;
      moved = true;
      const blocks = Array.from(track.current?.querySelectorAll<HTMLElement>(".tl-block") ?? []);
      const target = blocks.findIndex((b) => {
        const r = b.getBoundingClientRect();
        return ev.clientX < r.left + r.width / 2;
      });
      const from = order.findIndex((q) => q.id === p.id);
      const to = target < 0 ? order.length - 1 : target > from ? target - 1 : target;
      if (to !== from) {
        const next = [...order];
        next.splice(to, 0, next.splice(from, 1)[0]);
        order = next;
        setPieces(next);
      }
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  // Drag the playhead (or along the ruler) to move through the montage.
  const area = useRef<HTMLDivElement>(null);
  const scrub = (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const at = (x: number) => {
      const r = area.current?.getBoundingClientRect();
      return r ? (x - r.left - 36) / px : 0;
    };
    seek(at(e.clientX));
    // At most every 40 ms: each seek reloads a frame from the clip.
    let last = 0;
    let pending = 0;
    const move = (ev: PointerEvent) => {
      clearTimeout(pending);
      const wait = 40 - (performance.now() - last);
      const go = () => {
        last = performance.now();
        seek(at(ev.clientX));
      };
      if (wait <= 0) go();
      else pending = window.setTimeout(go, wait);
    };
    const up = () => {
      clearTimeout(pending);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const addClip = async (c: ClipFile) => {
    setPicking(false);
    const info = await api.probe(c.path, String(c.modified)).catch(() => null);
    if (!info) return;
    const [start, end] = cut(info.duration, 15, "end");
    const p = { id: nextId++, clip: c, start, end, length: info.duration };
    setPieces([...pieces, p]);
    setSel(p.id);
  };

  const chooseSong = async () => {
    const f = await open({ title: "Choose a song", filters: [{ name: "Music", extensions: SONG_TYPES }] });
    if (typeof f !== "string") return;
    await loadSong(f);
  };
  // The song picked in Make one for me, once.
  const songTaken = useRef(false);
  useEffect(() => {
    if (initialSong && !songTaken.current) { songTaken.current = true; void loadSong(initialSong); }
  }, [initialSong]);
  const loadSong = async (f: string) => {
    const request = ++songRequest.current;
    setSongOffset(0);
    setSongWaveState("loading");
    setTempo(null);
    setTempoState("loading");
    setBeatNote("");
    api.songTempo(f).then((t) => {
      if (request !== songRequest.current) return;
      setTempo(t);
      setTempoState("ready");
    }).catch(() => {
      if (request !== songRequest.current) return;
      setTempo(null);
      setTempoState("ready");
    });
    const info = await api.probe(f).catch(() => null);
    if (request !== songRequest.current) return;
    setSong({ path: f, name: f.split("\\").pop() ?? f, duration: info?.duration ?? 0, wave: null });
    api.clipWaveforms(f).then((w) => {
      if (request !== songRequest.current) return;
      const wave = w[0] ?? null;
      setSong((s) => (s && s.path === f ? { ...s, wave } : s));
      setSongWaveState(wave ? "ready" : "error");
    }).catch(() => { if (request === songRequest.current) setSongWaveState("error"); });
  };

  // Make one for me's music choices, once the song's beat and waveform are in: where
  // the song starts, and the clips fitted to the beat (shown before they're used).
  const planTaken = useRef(false);
  useEffect(() => {
    const plan = beatPlan;
    if (!plan || planTaken.current || !song || song.path !== initialSong || tempoState !== "ready" || songWaveState === "loading" || songWaveState === "idle") return;
    planTaken.current = true;
    onPlanUsed?.();
    const t = steady(tempo) ? tempo : null;
    const offset = plan.start === "loud" && song.wave && song.duration > 0 ? loudestStart(song.wave.levels, song.wave.step, song.duration, t) : 0;
    setSongOffset(offset);
    // Edited already (it takes a moment to hear the song): leave the edit alone.
    const asMade = pieces.length === plan.ids.length && pieces.every((p, i) => p.id === plan.ids[i]);
    if (plan.cuts === "off" || !asMade || !pieces.length) return;
    if (!t || song.duration <= 0) {
      setBeatNote("Couldn't find a steady beat in this song, so the cuts aren't timed to it.");
      return;
    }
    const span = pieces.reduce((n, p) => n + p.length, 0) + 60;
    const fit = fitToBeats(pieces.map((p, i) => ({ start: p.start, end: p.end, length: p.length, at: plan.peaks[i], source: p.clip.path })), timelineBeats(t, song.duration, offset, span), plan.cuts === "2bar" ? 2 : 1);
    const next = pieces.map((p, i) => ({ ...p, start: fit[i].start, end: fit[i].end }));
    setBeatReview({
      result: {
        moments: next.length,
        length: total(next),
        joins: Math.max(0, next.length - 1),
        joinsOn: fit.slice(0, -1).filter((f) => f.cutOnBeat).length,
        peaksOn: fit.filter((f) => f.peakOnBeat).length,
        bpm: t.bpm,
      },
      pieces: next,
      signature: JSON.stringify(pieces.map((p) => [p.id, p.start, p.end])),
    });
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [beatPlan, song, tempo, tempoState, songWaveState]);
  const applyBeatFit = () => {
    if (!beatReview) return;
    setBeatReview(null);
    if (beatReview.signature !== JSON.stringify(pieces.map((p) => [p.id, p.start, p.end]))) {
      setBeatNote("The montage changed, so the cuts weren't timed to the beat.");
      return;
    }
    video.current?.pause(); audio.current?.pause(); setPlaying(false); setTime(0); playingIdx.current = -1;
    setPieces(beatReview.pieces);
    setTransition("cut");
  };
  const nudgeBpm = (d: number) => setTempo((t) => (t ? { ...t, bpm: Math.min(300, Math.max(30, Math.round(t.bpm) + d)) } : t));

  // A typed request's plan: sound and transitions straight away; picking clips builds
  // a new montage from this week's (or the asked-for) best moments.
  const applyPlan = async (p: MontagePromptPlan) => {
    if (p.transition) setTransition(p.transition);
    if (p.clipVolumeDb !== undefined) setClipDb(p.clipVolumeDb);
    if (p.songVolumeDb !== undefined && song) setSongDb(p.songVolumeDb);
    if (p.beatCuts) setSnap(p.beatCuts !== "off");
    if (!picksClips(p)) return;
    const epoch = ++requestEpoch.current;
    setHighlightError("");
    try {
      const start = p.when === "all" ? 0 : since(p.when ?? "week");
      const r = await bestMoments(poolFor(clips, p.game ?? "All", start, Infinity), p.lengthSec ?? 60, p.order, setMomentBusy, () => epoch !== requestEpoch.current, true);
      if (!r) return;
      if (!r.picked.length) {
        setHighlightError("No kills, saves or marks found in those clips. Try a longer stretch of days or another game; your montage is unchanged.");
        return;
      }
      applyMoments(r.picked);
      if (r.note) setHighlightError(r.note);
    } catch (e) {
      if (epoch === requestEpoch.current) setHighlightError(errText(e));
    } finally {
      if (epoch === requestEpoch.current) setMomentBusy(null);
    }
  };

  const exportIt = async () => {
    video.current?.pause();
    audio.current?.pause();
    setPlaying(false);
    setRender({ progress: 0 });
    try {
      const out = await api.renderMontage({
        pieces: pieces.map((p) => ({ path: p.clip.path, start: p.start, end: p.end, volumeDb: p.volumeDb ?? 0 })),
        music: song ? { path: song.path, offset: songOffset, volumeDb: songDb } : null,
        clipVolumeDb: clipDb,
        height,
        fps,
        transition,
        transitionSecs,
        ramp: rampStrength,
      });
      setRender({ progress: 1, out });
    } catch (e) {
      setRender({ progress: 0, err: errText(e) });
    }
  };

  const bin = clips.filter((c) => c.folder !== "Montages" && (!binQuery || `${c.name} ${c.folder}`.toLowerCase().includes(binQuery.toLowerCase()))).slice(0, 80);
  const width = Math.max(600, length * px + 40);
  const ticks: number[] = [];
  const step = px >= 30 ? 5 : px >= 12 ? 10 : px >= 5 ? 30 : 60;
  for (let t = 0; t <= length + step; t += step) ticks.push(t);

  return (
    <div className="montage-editor">
      {beatReview && song && <BeatReview r={beatReview.result} song={song.name} onUse={applyBeatFit} onKeep={() => setBeatReview(null)} />}
      {momentList && <MomentsReview found={momentList} onUse={applyMoments} onPreview={previewMoments} onClose={() => setMomentList(null)} />}
      {proposal && <HighlightReview straightCuts={!proposal.fromMoments} note={proposal.fromMoments ? "Picked from sound, saves and marks. Listen to the whole sequence before using it." : undefined} pieces={proposal.pieces} song={song} songOffset={songOffset} songDb={songDb} clipDb={clipDb} onClose={() => setProposal(null)} onAccept={() => {
        if (proposal.signature !== signatureNow.current) { setHighlightError("The montage changed. Generate a fresh proposal before applying it."); setProposal(null); return; }
        video.current?.pause();audio.current?.pause();setPlaying(false);setTime(0);playingIdx.current=-1;
        setPieces(proposal.pieces.map(({moment: _moment,evidence: _evidence,aligned: _aligned,...p})=>p));if(!proposal.fromMoments)setTransition("cut");setProposal(null);setMomentList(null);
      }} />}
      <div className="me-top">
        <div className="me-monitor">
          <div className="me-screen" onClick={togglePlay}>
            <video ref={video} className="me-video" onTimeUpdate={onTime} playsInline preload="auto" />
          </div>
          {song && <audio ref={audio} crossOrigin={mediaCors(mediaSrc(song.path))} src={mediaSrc(song.path)} loop preload="auto" />}
          <div className="me-transport">
            <button className="round" onClick={() => jump(-1)} aria-label="Previous clip" title="Previous clip">
              <SkipBack size={16} aria-hidden="true" />
            </button>
            <button className="round me-play" onClick={togglePlay} aria-label={playing ? "Pause (Space)" : "Play (Space)"} title={playing ? "Pause (Space)" : "Play (Space)"}>
              {playing ? <Pause size={18} aria-hidden="true" /> : <Play size={18} aria-hidden="true" />}
            </button>
            <button className="round" onClick={() => jump(1)} aria-label="Next clip" title="Next clip">
              <SkipForward size={16} aria-hidden="true" />
            </button>
            <span className="mono me-time">
              {fmtTime(time)} / {fmtTime(length)}
            </span>
            <span className="muted me-now">{pieces[locate(time)?.i ?? -1]?.clip.name ?? ""}</span>
          </div>
        </div>
        <div className="me-inspector">
          <div className="label">Find highlights <span className="beta-tag">BETA</span></div>
          <small className="muted">Look through the clips in this montage for the big moments. Runs on your PC.</small>
          <div className="look-opts">
            <LookOpt icon={<Volume2 size={17} />} title="Sound" sub="Gunfire bursts, explosions, you or your friends getting loud" on={look.sound} set={(v) => setLook((l) => ({ ...l, sound: v }))} />
            <LookOpt icon={<Bookmark size={17} />} title="Your saves" sub={markKey ? `The moment you pressed the save key, or ${markKey} to mark one mid-game` : "The moment you pressed the save key"} on={look.saves} set={(v) => setLook((l) => ({ ...l, saves: v }))} />
            <LookOpt icon={<Eye size={17} />} title="Read the screen" sub={visionReady ? "Kill banners like ELIMINATED or ACE. Slower, and never while you play" : "Kill banners like ELIMINATED or ACE. Slower, needs a 3.3 GB download"} on={look.screen} set={(v) => setLook((l) => ({ ...l, screen: v }))} />
          </div>
          <div className="row"><button className="btn small primary" disabled={momentBusy !== null || highlightBusy || !pieces.length || !(look.sound || look.saves || look.screen)} onClick={() => void findAll()}>{look.screen && !visionReady ? "Set up screen reading" : "Find highlights"}</button>
          {(highlightBusy || momentBusy !== null) && <button className="btn small" onClick={() => void stopFinding()}>Stop</button>}</div>
          {momentBusy !== null && <small className="muted" role="status">{momentBusy}</small>}
          {highlightBusy && <AiProgress value={progress} />}
          {highlightError === GAME_OPEN ? (
            <div className="ai-warn" role="alert">
              <span>{GAME_OPEN}</span>
              <div className="row">
                <button className="btn small" onClick={() => setHighlightError("")}>Wait until I close it</button>
                <button className="btn small primary" onClick={() => { setHighlightError(""); void findAll(true); }}>Run anyway</button>
              </div>
            </div>
          ) : highlightError && <small className="err-text" role="status">{highlightError}</small>}
          <div className="label">Describe your montage <span className="beta-tag">BETA</span></div>
          <small className="muted">Say what you want: which game, how far back, how long, the beat and the style. You see the plan before anything changes.</small>
          <AiRequest games={[...new Set(clips.filter((c) => c.folder !== "Montages").map((c) => c.folder))]} hasSong={!!song} songDb={songDb} clipDb={clipDb} busy={highlightBusy || momentBusy !== null} onApply={(p) => void applyPlan(p)} placeholder="For example: fade between clips and lower the music, or: best Valorant clips this week, 1 minute" />
          {selected ? (
            <>
              <div className="label">Selected clip</div>
              <strong className="me-name">{selected.clip.name}</strong>
              <small className="muted">
                {selected.clip.folder} · uses {fmtTime(selected.end - selected.start)} of {fmtTime(selected.length)}
              </small>
              <label className="me-field">
                In
                <Slider value={selected.start} min={0} max={selected.length} step={0.1} onValue={(v) => update(selected.id, (q) => ({ ...q, start: Math.min(v, q.end - 0.5) }))} />
                <span className="mono">{fmtTime(selected.start, true)}</span>
              </label>
              <label className="me-field">
                Out
                <Slider value={selected.end} min={0} max={selected.length} step={0.1} onValue={(v) => update(selected.id, (q) => ({ ...q, end: Math.max(v, q.start + 0.5) }))} />
                <span className="mono">{fmtTime(selected.end, true)}</span>
              </label>
              {audioOpen && <label className="me-field">
                Volume
                <Slider
                  value={selected.volumeDb ?? 0}
                  min={-60}
                  max={10}
                  step={1}
                  onValue={(v) => update(selected.id, (q) => ({ ...q, volumeDb: v }))}
                  onDoubleClick={() => update(selected.id, (q) => ({ ...q, volumeDb: 0 }))}
                  aria-label="This clip's volume"
                />
                <span className="mono">{(selected.volumeDb ?? 0) <= -60 ? "Off" : fmtDb(selected.volumeDb ?? 0)}</span>
              </label>}
              <div className="row">
                <button className="btn small" onClick={() => onOpen(selected.clip.path)}>
                  Open in editor
                </button>
                <button
                  className="btn small danger"
                  onClick={() => {
                    setPieces(pieces.filter((p) => p.id !== selected.id));
                    setSel(null);
                  }}
                >
                  Remove
                </button>
              </div>
            </>
          ) : (
            <small className="muted">Click a clip on the timeline to trim it, or drag it to move it.</small>
          )}
          <button className="btn small" aria-expanded={audioOpen} aria-controls="montage-audio" onClick={() => {audioTouched.current=true;setAudioOpen(v=>!v);}}>{audioOpen ? "Hide audio" : "Audio"}</button>
          <div id="montage-audio" hidden={!audioOpen}>
          <div className="label">Sound</div>
          <label className="me-field">
            Clips
            <Slider value={clipDb} min={-60} max={10} step={1} onValue={setClipDb} onDoubleClick={() => setClipDb(0)} />
            <span className="mono">{clipDb <= -60 ? "Off" : fmtDb(clipDb)}</span>
          </label>
          {song && (
            <>
              <label className="me-field">
                Song
                <Slider value={songDb} min={-40} max={10} step={1} onValue={setSongDb} onDoubleClick={() => setSongDb(-6)} />
                <span className="mono">{fmtDb(songDb)}</span>
              </label>
              <label className="me-field">
                Starts at
                <Slider value={songOffset} min={0} max={Math.max(0, song.duration - 0.001)} step={0.01} onValue={setSongOffset} />
                <span className="mono">{fmtTime(songOffset, true)}</span>
              </label>
              <div className="label">Align a moment to music</div>
              <small className="muted">Pause and move the playhead to a moment, then choose a suggested beat. The song start will adjust to match.</small>
              {pieces.length > 1 && (transition === "crossfade" || transition === "ramp") ? (
                <small className="muted">Choose Cut or Fade through black to align multiple clips. Crossfades and speed ramps change their timing on export.</small>
              ) : songWaveState === "loading" ? <small className="muted">Preparing beat suggestions…</small>
                : songWaveState === "error" ? <small className="muted">Couldn't analyze this song. Try choosing it again.</small>
                : <div className="beat-sync-beats">{nearbyBeats.map((beat) => <button key={beat} className="chip" disabled={playing || time >= length} onClick={() => {
                  const offset = beatOffset(time, beat, song.duration);
                  if (offset !== null) setSongOffset(offset);
                }} title={`Align ${beat.toFixed(2)} seconds in the song with the playhead`}>{beat.toFixed(2)} s</button>)}</div>}
              {songWaveState === "ready" && nearbyBeats.length === 0 && <small className="muted">No matching beats at this moment. Try an earlier moment or another song.</small>}
              <small className="muted">Suggestions may include other sounds; listen to check the timing.</small>
              <button className="btn small" disabled={pieces.length !== 1 || !mediaReady || !song.duration || !song.wave} onClick={() => {
                video.current?.pause();
                audio.current?.pause();
                setPlaying(false);
                setSyncOpen(true);
              }}>Sync a moment to music</button>
              <small className="muted">{pieces.length !== 1 ? "The trial works with a one-clip montage." : !song.duration ? "Couldn't read the song's length. Try another song." : !mediaReady ? "Preparing the media player…" : songWaveState === "loading" ? "Preparing the song waveform…" : songWaveState === "error" ? "Couldn't analyze this song. Try choosing it again." : "Pick a moment and a suggested beat to line up."}</small>
            </>
          )}
          </div>
          <div className="label">Between clips</div>
          <div className="row">
            <Select className="select" value={transition} onChange={(e) => setTransition(e.target.value as Transition)} aria-label="Transition">
              <option value="cut">Cut</option>
              <option value="fade">Fade through black</option>
              <option value="crossfade">Crossfade</option>
              <option value="ramp">Speed ramp</option>
            </Select>
            {transition === "ramp" && (
              <Select className="select" value={rampStrength} onChange={(e) => setRampStrength(e.target.value as RampStrength)} aria-label="Speed ramp strength">
                <option value="subtle">Subtle</option>
                <option value="medium">Medium</option>
                <option value="strong">Strong</option>
              </Select>
            )}
            {transition !== "cut" && transition !== "ramp" && (
              <Select className="select" value={transitionSecs} onChange={(e) => setTransitionSecs(Number(e.target.value))} aria-label="Transition length">
                <option value={0.3}>0.3 s</option>
                <option value={0.5}>0.5 s</option>
                <option value={1}>1 s</option>
              </Select>
            )}
          </div>
          {transition !== "cut" && (
            <small className="muted">
              Shows in the exported video
              {transition === "crossfade"
                ? "; each join overlaps, so it's a little shorter"
                : transition === "ramp"
                  ? ": each clip speeds up into the join and the next slows back down from it (sound too), so it's a little shorter"
                  : ""}
              .
            </small>
          )}
          <div className="label">Export</div>
          <div className="row">
            <Select className="select" value={height} onChange={(e) => setHeight(Number(e.target.value))} aria-label="Size">
              <option value={720}>720p</option>
              <option value={1080}>1080p</option>
              <option value={1440}>1440p</option>
              <option value={2160}>4K (2160p)</option>
            </Select>
            <Select className="select" value={fps} onChange={(e) => setFps(Number(e.target.value))} aria-label="Frame rate">
              <option value={30}>30 fps</option>
              <option value={60}>60 fps</option>
              <option value={120}>120 fps</option>
            </Select>
          </div>
        </div>
      </div>

      <div className="me-timeline">
        <div className="row me-tl-bar">
          <button className="btn small" onClick={onBack} title="Leave this montage (you can save it as a draft)">
            New montage…
          </button>
          <div className="me-pick-wrap">
            <button className="btn small" onClick={() => setPicking((v) => !v)} aria-expanded={picking}>
              <Plus size={14} aria-hidden="true" /> Add clips
            </button>
            {picking && (
              <div className="me-pick" role="dialog" aria-label="Add clips">
                <input className="text-input" autoFocus placeholder="Search clips…" value={binQuery} onChange={(e) => setBinQuery(e.target.value)} />
                <div className="me-bin-list">
                  {bin.map((c) => (
                    <button key={c.path} className="me-bin-item" onClick={() => addClip(c)} title="Add to the end of the montage">
                      <GameIcon name={c.folder} size={16} />
                      <span>{c.name}</span>
                      <b>+</b>
                    </button>
                  ))}
                  {!bin.length && <small className="muted">No clips match.</small>}
                </div>
              </div>
            )}
          </div>
          <span className="muted">
            {pieces.length} clips · {fmtTime(length)}
          </span>
          {song && tempoState === "loading" && <span className="muted">Finding the beat…</span>}
          {song && tempoState === "ready" && (!beatOn ? (
            <span className="muted">No steady beat in this song</span>
          ) : !beatJoins ? (
            <span className="muted">Choose Cut or Fade through black to cut on the beat</span>
          ) : (
            <span className="beat-tools">
              <button className={`chip small ${snap ? "on" : ""}`} aria-pressed={snap} onClick={() => setSnap((v) => !v)} title="Trimming a clip snaps its cut to the nearest beat. Hold Alt while dragging not to.">
                <Magnet size={13} aria-hidden="true" /> Snap to the beat
              </button>
              <span className="beat-bpm mono" title="The song's tempo as Hindsight heard it. Nudge it if the beat ticks drift off the music.">{Math.round(tempo!.bpm)} BPM</span>
              <button className="chip small" onClick={() => nudgeBpm(-1)} aria-label="Slower beat" title="Slower beat">−</button>
              <button className="chip small" onClick={() => nudgeBpm(1)} aria-label="Faster beat" title="Faster beat">+</button>
            </span>
          ))}
          {beatNote && <span className="muted" role="status">{beatNote}</span>}
          <span style={{ flex: 1 }} />
          <span className="muted">Zoom</span>
          <Slider value={px} min={2} max={60} step={1} onValue={setPx} style={{ width: 120 }} aria-label="Zoom" />
          {render && !render.out && !render.err ? (
            <>
              <span className="mono">{renderPct ?? 0}%</span>
              <button className="btn small" onClick={() => api.cancelMontage()}>
                Cancel
              </button>
            </>
          ) : (
            <button className="btn primary" disabled={!pieces.length} onClick={exportIt}>
              Export montage
            </button>
          )}
        </div>
        {render?.out && (
          <div className="result">
            Saved {render.out.split("\\").pop()} in your Montages folder.
            <div className="row" style={{ marginTop: 8 }}>
              <button className="btn small" onClick={() => onOpen(render.out!)}>
                Open it
              </button>
              <button className="btn small" onClick={() => api.reveal(render.out!)}>
                Show
              </button>
            </div>
          </div>
        )}
        {render?.err && <div className="result err">{render.err}</div>}
        {render && !render.out && !render.err && (
          <div className="meter">
            <div style={{ width: `${renderPct ?? 0}%` }} />
          </div>
        )}
        <div className="me-scroll">
          <div style={{ width, position: "relative" }} ref={area}>
            <div className="me-ruler" onPointerDown={scrub}>
              {ticks.map((t) => (
                <span key={t} style={{ left: t * px }}>
                  {fmtTime(t).replace(/\.\d+$/, "")}
                </span>
              ))}
            </div>
            <div className="me-track">
              <span className="me-track-label">V1</span>
              <div className="me-lane" ref={track}>
                {pieces.map((p) => (
                  <Block
                    key={p.id}
                    p={p}
                    px={px}
                    selected={p.id === sel}
                    onSelect={() => setSel(p.id)}
                    onTrim={(edge, e) => trim(p, edge)(e)}
                    onDragStart={drag(p)}
                  />
                ))}
                {snapping && pieces.length > 1 && (() => {
                  // A dot at each join: green on the beat, red off it. Placed by the
                  // blocks' widths (each at least 18 px, 2 px apart) so it sits in the gap.
                  let left = 0;
                  return pieces.slice(0, -1).map((p, i) => {
                    left += Math.max(18, (p.end - p.start) * px) + 2;
                    const on = onBeat(starts[i + 1], marks);
                    return <span key={p.id} className={`cut-dot ${on ? "on" : "off"}`} style={{ left: left - 1 }} title={on ? "This cut is on the beat" : "This cut is off the beat"} />;
                  });
                })()}
              </div>
            </div>
            <div className="me-track">
              <span className="me-track-label">A1</span>
              <div className="me-lane">
                {song ? (
                  <div className="song-block" style={{ width: Math.max(40, length * px) }} title={song.name}>
                    <SongWave wave={song.wave} width={Math.max(40, length * px)} songDuration={song.duration} offset={songOffset} timelineLength={length} marks={beatJoins ? marks : undefined} />
                    <span className="song-name with-icon"><Music size={12} aria-hidden="true" />{song.name}</span>
                    <button className="song-x" onClick={() => { songRequest.current++; setSong(null); setSongOffset(0); setSongWaveState("idle"); setTempo(null); setTempoState("idle"); setBeatNote(""); }} aria-label="Remove the song">
                      ×
                    </button>
                  </div>
                ) : (
                  <button className="btn small me-add-song" onClick={chooseSong}>
                    + Add a song
                  </button>
                )}
              </div>
            </div>
            <div className="me-playhead" style={{ left: 36 + time * px }} onPointerDown={scrub} title="Drag to move through the montage" />
          </div>
        </div>
      </div>
      {syncOpen && song?.wave && pieces.length === 1 && <BeatTrialBoundary onClose={() => setSyncOpen(false)}>
        <Suspense fallback={<div className="modal-backdrop"><div className="modal"><p>Opening beat-sync trial…</p><button className="btn" onClick={() => setSyncOpen(false)}>Cancel</button></div></div>}>
        <BeatSync clipPath={pieces[0].clip.path} clipStart={pieces[0].start} clipLength={pieces[0].end - pieces[0].start}
          songPath={song.path} songDuration={song.duration} waveform={song.wave} initialMoment={Math.min(time, Math.max(0, length - 0.01))}
          clipVolumeDb={clipDb <= -60 || (pieces[0].volumeDb ?? 0) <= -60 ? -60 : clipDb + (pieces[0].volumeDb ?? 0)} songVolumeDb={songDb}
          onClose={() => setSyncOpen(false)} onApply={(offset, moment) => {
            setSongOffset(offset);
            setTime(moment);
            setSyncOpen(false);
            // The paused editor reflects the new position immediately; export reads the same offset.
            try { if (video.current) video.current.currentTime = pieces[0].start + moment; } catch { /* Media is still loading. */ }
          }} />
        </Suspense>
      </BeatTrialBoundary>}
    </div>
  );
}

/** The montage creator: pick what goes in, then edit it on a timeline. */
// Kept while you pop into the clip editor and come back.
let kept: Piece[] | null = null;

// A montage saved to pick up later (Back → Save draft): the clips and their in and out
// points, kept on this PC.
type Draft = { savedAt: number; pieces: { path: string; start: number; end: number; length: number; volumeDb?: number }[] };
const DRAFT_KEY = "rewind.montageDraft";
function readDraft(): Draft | null {
  try {
    const d = JSON.parse(localStorage.getItem(DRAFT_KEY) ?? "null") as Draft | null;
    return d && Array.isArray(d.pieces) && d.pieces.length ? d : null;
  } catch {
    return null;
  }
}
function writeDraft(d: Draft | null) {
  try {
    if (d) localStorage.setItem(DRAFT_KEY, JSON.stringify(d));
    else localStorage.removeItem(DRAFT_KEY);
  } catch {
    /* only kept for this session then */
  }
}

export function MontageView({ clips, untrimmed, onOpen }: { clips: ClipFile[] | null; untrimmed: ClipFile[] | null; onOpen: (path: string) => void }) {
  const [pieces, setPiecesState] = useState<Piece[] | null>(kept);
  const [leaving, setLeaving] = useState(false);
  const [startSong, setStartSong] = useState<string | null>(null);
  const [startPlan, setStartPlan] = useState<BeatPlan | null>(null);
  const [startStyle, setStartStyle] = useState<StartStyle | null>(null);
  const [draft, setDraft] = useState<Draft | null>(readDraft);
  const setPieces = (p: Piece[] | null) => {
    kept = p;
    setPiecesState(p);
  };
  const saveDraft = () => {
    if (!pieces) return;
    const d: Draft = { savedAt: Date.now(), pieces: pieces.map((p) => ({ path: p.clip.path, start: p.start, end: p.end, length: p.length, volumeDb: p.volumeDb })) };
    writeDraft(d);
    setDraft(d);
  };
  // The draft's clips, as they are now (a clip deleted since is left out).
  const resume = () => {
    if (!draft || !clips) return;
    const by = new Map(clips.map((c) => [c.path, c]));
    const back = draft.pieces.flatMap((p) => {
      const clip = by.get(p.path);
      return clip ? [{ id: nextId++, clip, start: p.start, end: p.end, length: p.length, volumeDb: p.volumeDb }] : [];
    });
    if (back.length) { setStartSong(null); setPieces(back); }
  };
  const dLen = draft ? draft.pieces.reduce((n, p) => n + (p.end - p.start), 0) : 0;
  return (
    <div className="page montage-page">
      <div className="toolbar">
        {pieces && (
          <button className="btn back" onClick={() => setLeaving(true)} title="Back to the montage setup">
            ← Back
          </button>
        )}
        <h1 style={{ flex: 1 }}>
          Montage
          <span className="beta-tag" title="Montage doesn't fully work yet: some clips or effects may not come out right">BETA</span>
        </h1>
      </div>
      {!clips ? null : pieces ? (
        <Editor pieces={pieces} setPieces={setPieces} clips={clips} onBack={() => setLeaving(true)} onOpen={onOpen} initialSong={startSong} beatPlan={startPlan} onPlanUsed={() => setStartPlan(null)} startStyle={startStyle} />
      ) : (
        <>
          {draft && (
            <div className="me-draft">
              <div>
                <strong>Your draft</strong>
                <small className="muted">
                  {draft.pieces.length} clips · {fmtTime(dLen).replace(/\.\d+$/, "")} · saved {new Date(draft.savedAt).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })}
                </small>
              </div>
              <button className="btn small" onClick={() => {
                writeDraft(null);
                setDraft(null);
              }}>
                Delete draft
              </button>
              <button className="btn small primary" onClick={resume}>
                Continue editing
              </button>
            </div>
          )}
          <Setup clips={clips} untrimmed={untrimmed} onCreate={(p, s, plan, style) => { setStartSong(s ?? null); setStartPlan(plan ?? null); setStartStyle(style ?? null); setPieces(p); }} />
        </>
      )}
      {leaving && (
        <LeaveDialog
          onDraft={() => {
            saveDraft();
            setLeaving(false);
            setPieces(null);
          }}
          onDiscard={() => {
            setLeaving(false);
            setPieces(null);
          }}
          onStay={() => setLeaving(false)}
        />
      )}
    </div>
  );
}

/** Leaving the editor: keep it as a draft, throw it away, or stay. */
function LeaveDialog({ onDraft, onDiscard, onStay }: { onDraft: () => void; onDiscard: () => void; onStay: () => void }) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onStay();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onStay]);
  return createPortal(
    <div className="modal-backdrop" onClick={onStay}>
      <div className="modal" role="alertdialog" aria-modal="true" aria-labelledby="leave-title" onClick={(e) => e.stopPropagation()}>
        <h2 id="leave-title">Leave this montage?</h2>
        <p className="muted">Save it as a draft to pick up later from the montage page, or discard it. Exported montages aren't affected.</p>
        <div className="row" style={{ justifyContent: "flex-end" }}>
          <button className="btn" onClick={onStay} autoFocus>
            Keep editing
          </button>
          <button className="btn danger" onClick={onDiscard}>
            Discard
          </button>
          <button className="btn primary" onClick={onDraft}>
            Save draft
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
