import { useEffect, useRef, useState } from "react";
import { api, errText, fmtDb } from "./api";
import { AiProgress, useAiProgress } from "./AiProgress";
import { picksClips, reconcileMusicRequest, validateMontagePromptPlan } from "./montagePromptPlan";
import type { MontagePromptPlan } from "./montagePromptPlan";

/** The exact text Rust sends when a game is open (montage_highlights::GAME_OPEN). */
export const GAME_OPEN = "A game is open. Running the AI now can lower your FPS for a minute or two.";

const WHEN: Record<string, string> = { today: "today", week: "this week", month: "this month", all: "any time" };
const CUTS: Record<string, string> = { bar: "cuts on the beat", "2bar": "cuts every two bars", off: "no beat cuts" };
const TRANSITION: Record<string, string> = { cut: "Hard cuts", fade: "Fade through black", crossfade: "Crossfade", ramp: "Speed ramp" };
const len = (s: number) => (s < 60 ? `${s} s` : `${s / 60} min`);

/** What the plan will do, line by line, in plain words. */
export function planLines(p: MontagePromptPlan): [string, string][] {
  const out: [string, string][] = [];
  if (picksClips(p)) out.push(["Clips", `${p.game && p.game !== "All" ? p.game : "Every game"}, ${WHEN[p.when ?? "week"]}`]);
  if (p.lengthSec !== undefined || p.order !== undefined)
    out.push(["Length", [p.lengthSec !== undefined ? len(p.lengthSec) : "", p.order === "bestLast" ? "best moment last" : p.order === "happened" ? "in the order played" : ""].filter(Boolean).join(" · ")]);
  const music = [p.beatCuts ? CUTS[p.beatCuts] : "", p.songVolumeDb !== undefined ? `song at ${fmtDb(p.songVolumeDb)}` : ""].filter(Boolean);
  if (music.length) out.push(["Music", music.join(" · ")]);
  const style = [p.transition ? TRANSITION[p.transition] : "", p.clipVolumeDb !== undefined ? `clips at ${fmtDb(p.clipVolumeDb)}` : ""].filter(Boolean);
  if (style.length) out.push(["Style", style.join(" · ")]);
  return out;
}

/** Type what you want: the local AI turns it into a plan you check before applying.
 *  Also sets up the AI (both models) and offers "Run anyway" when a game is open. */
export function AiRequest({ games, hasSong, songDb, clipDb, busy: busyElsewhere, onApply, placeholder }: {
  games: string[];
  hasSong: boolean;
  songDb: number;
  clipDb: number;
  busy?: boolean;
  onApply: (plan: MontagePromptPlan) => void;
  placeholder?: string;
}) {
  const [text, setText] = useState("");
  const [ready, setReady] = useState<{ ai: boolean; vision: boolean } | null>(null);
  const [busy, setBusy] = useState<"setup" | "think" | null>(null);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState<"setup" | "think" | null>(null);
  const [plan, setPlan] = useState<MontagePromptPlan | null>(null);
  const progress = useAiProgress(busy !== null);
  const pending = useRef(false);
  const check = async () => setReady({ ai: await api.montageAiReady().catch(() => false), vision: await api.montageVisionReady().catch(() => false) });
  useEffect(() => {
    void check();
    return () => { if (pending.current) void api.cancelMontagePrompt().catch(() => {}); };
  }, []);

  const run = async (what: "setup" | "think", allowGame = false) => {
    if (pending.current) return;
    pending.current = true;
    setBusy(what); setError(""); setRetry(null); setPlan(null);
    try {
      if (what === "setup") {
        if (!ready?.ai) await api.setupMontageAi(allowGame);
        if (!ready?.vision) await api.setupMontageVision(allowGame);
        await check();
      } else {
        const raw = await api.montagePrompt(text, hasSong, songDb, clipDb, games, allowGame);
        const found = validateMontagePromptPlan(JSON.parse(raw), games);
        if (!found) throw new Error("The AI's answer didn't fit what a montage can do. Try saying it a different way.");
        setPlan(reconcileMusicRequest(found, text, hasSong, songDb));
      }
    } catch (e) {
      const msg = errText(e);
      if (msg.includes(GAME_OPEN)) setRetry(what);
      else setError(msg);
      if (what === "setup") void check();
    } finally {
      pending.current = false;
      setBusy(null);
    }
  };
  const stop = () => void api.cancelMontagePrompt().catch(() => {});

  const setUp = ready !== null && !ready.ai;
  return (
    <div className="ai-request">
      {setUp ? (
        <div className="ai-setup">
          <small className="muted">Montage AI runs on your PC; nothing is uploaded. It needs two downloads, about 6 GB in all, and runs only when you ask, never while you record.</small>
          <div className="ai-models">
            <span>Request helper</span><span className={ready?.ai ? "ok" : "muted"}>{ready?.ai ? "Ready" : "Not downloaded"}</span>
            <span>Highlight finder</span><span className={ready?.vision ? "ok" : "muted"}>{ready?.vision ? "Ready" : "Not downloaded"}</span>
          </div>
          <div className="row">
            <button className="btn small primary" disabled={busy !== null || busyElsewhere} onClick={() => void run("setup")}>{busy === "setup" ? "Setting up…" : "Set up Montage AI"}</button>
            {busy === "setup" && <button className="btn small" onClick={stop}>Stop</button>}
          </div>
          <small className="muted">If it stops, Set up carries on from where it left off.</small>
        </div>
      ) : (
        <>
          <textarea className="text-input" aria-label="Describe your montage" maxLength={1000} rows={3} value={text}
            onChange={(e) => { setText(e.target.value); setPlan(null); }}
            placeholder={placeholder ?? "For example: best Valorant clips from this week, one minute, cut on the beat, best moment last"} />
          <div className="row">
            <button className="btn small primary" disabled={!ready?.ai || busy !== null || busyElsewhere || !text.trim()} onClick={() => void run("think")}>{busy === "think" ? "Thinking…" : "Make a plan"}</button>
            {busy === "think" && <button className="btn small" onClick={stop}>Stop</button>}
          </div>
        </>
      )}
      {busy !== null && <AiProgress value={progress} />}
      {retry && (
        <div className="ai-warn" role="alert">
          <span>{GAME_OPEN}</span>
          <div className="row">
            <button className="btn small" onClick={() => setRetry(null)}>Wait until I close it</button>
            <button className="btn small primary" onClick={() => void run(retry, true)}>Run anyway</button>
          </div>
          <small>It still stops at once if you start recording.</small>
        </div>
      )}
      {error && <small className="err-text" role="alert">{error}</small>}
      {plan && (
        <div className="ai-plan">
          <small>{plan.explanation}</small>
          <dl>{planLines(plan).map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
          <div className="row">
            <small className="muted">Nothing changes until you apply.</small>
            <button className="btn small" onClick={() => setPlan(null)}>Discard</button>
            <button className="btn small primary" disabled={busyElsewhere} onClick={() => { onApply(plan); setPlan(null); }}>Apply</button>
          </div>
        </div>
      )}
    </div>
  );
}
