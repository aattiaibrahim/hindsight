import { useEffect, useRef, useState } from "react";
import { useSmoothPct } from "./smoothPct";
import { listen } from "@tauri-apps/api/event";
export type AiProgressEvent = { stage: string; completed: number; total: number; unit: "bytes" | "frames"; clip?: number; clips?: number };
export function useAiProgress(active: boolean) {
  const [progress, setProgress] = useState<(AiProgressEvent & { rate: number }) | null>(null);
  const last = useRef<{ stage: string; done: number; time: number; rate: number } | null>(null);
  useEffect(() => { if (active) { last.current = null; setProgress(null); } }, [active]);
  useEffect(() => {
    const un = listen<AiProgressEvent>("montage-ai-progress", ({ payload: p }) => {
      if (!Number.isFinite(p.completed) || !Number.isFinite(p.total) || p.completed < 0 || p.total < 0) return;
      const now = performance.now(); const prev = last.current;
      let rate = 0;
      if (prev && prev.stage === p.stage && p.completed >= prev.done) {
        const elapsed = (now - prev.time) / 1000;
        rate = elapsed > 0.1 ? (p.completed - prev.done) / elapsed : prev.rate;
        if (prev.rate > 0) rate = prev.rate * .7 + rate * .3;
      }
      last.current = { stage: p.stage, done: p.completed, time: now, rate };
      setProgress({ ...p, rate });
    });
    return () => { void un.then(f => f()); };
  }, []);
  return progress;
}
export function AiProgress({ value }: { value: (AiProgressEvent & { rate: number }) | null }) {
  const fraction = value && value.total > 0 ? Math.min(1, value.completed / value.total) : null;
  const shownPct = useSmoothPct(fraction === null ? null : fraction * 100);
  const seconds = value && value.rate > 0 && value.total > value.completed ? (value.total - value.completed) / value.rate : null;
  const eta = seconds === null ? "Calculating time remaining…" : seconds < 60 ? "Less than a minute remaining" : `About ${Math.ceil(seconds / 60)} min remaining`;
  const size = (n: number) => n >= 1e9 ? `${(n / 1e9).toFixed(2)} GB` : `${(n / 1e6).toFixed(1)} MB`;
  return <div className="ai-progress" role="status"><div className="row"><strong>{value?.stage ?? "Starting…"}</strong><span className="mono">{shownPct === null ? "…" : `${shownPct}%`}</span></div>
    <progress aria-label={value?.stage ?? "AI progress"} max={1} value={fraction ?? undefined} />
    <small className="muted">{fraction === 1 ? "Finishing…" : eta}</small>
    {value?.unit === "bytes" && value.total > 1 && <small>{size(value.completed)} of {size(value.total)}{value.rate > 0 ? ` · ${size(value.rate)}/s` : ""}</small>}
    {value?.unit === "frames" && <small>{value.clip && value.clips ? `Clip ${value.clip} of ${value.clips} · ` : ""}{value.completed} / {value.total} frames</small>}
  </div>;
}
