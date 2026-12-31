import { useMemo } from "react";
import { AudioLines } from "lucide-react";
import type { Waveform } from "./api";

/** An MP3 has no picture: its sound drawn instead, the part played so far brighter. */
export function StageWave({ wave, time, duration, count = 120 }: { wave?: Waveform; time: number; duration: number; count?: number }) {
  const bars = useMemo(() => {
    if (!wave || !wave.levels.length) return null;
    const per = wave.levels.length / count;
    return Array.from({ length: count }, (_, i) => {
      let m = 0;
      for (let j = Math.floor(i * per); j < Math.max(Math.floor((i + 1) * per), Math.floor(i * per) + 1) && j < wave.levels.length; j++) m = Math.max(m, wave.levels[j]);
      return Math.max(0.04, m / 255);
    });
  }, [wave, count]);
  const played = duration > 0 ? (time / duration) * count : 0;
  return (
    <div className="stage-wave" aria-hidden="true">
      {bars
        ? bars.map((h, i) => <i key={i} className={i < played ? "on" : ""} style={{ transform: `scaleY(${h})` }} />)
        : <AudioLines size={48} strokeWidth={1.4} />}
    </div>
  );
}
