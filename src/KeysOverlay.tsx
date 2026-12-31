import { useEffect, useRef } from "react";
import type { KeySpan } from "./api";
import type { Crop } from "./CropBox";

const CAPS = [["Q", "Q", 0, 0, 58], ["E", "E", 128, 0, 58], ["W", "W", 64, 0, 58], ["A", "A", 0, 64, 58], ["S", "S", 64, 64, 58], ["D", "D", 128, 64, 58], ["J", "Space", 0, 128, 186]] as const;

/** The clip's keys over the player, as Save draws them (keys.rs's `subtitles`: same places and sizes). */
export function KeysOverlay({ keys, right, crop, video }: { keys: KeySpan[]; right: boolean; crop: Crop | null; video: React.RefObject<HTMLVideoElement | null> }) {
  const box = useRef<SVGSVGElement>(null);
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const t = video.current?.currentTime ?? 0;
      for (const el of box.current?.querySelectorAll<SVGElement>("[data-key]") ?? []) el.classList.toggle("down", keys.some(([k, from, to]) => k === el.dataset.key && t >= from && t < to));
      raf = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(raf);
  }, [keys, video]);
  // A new shape has the picture inside it already; a crop shows a part of it.
  const part = crop && !crop.fit ? crop : { x: 0, y: 0, w: 1, h: 1 };
  return (
    <div className="keys-over" style={{ left: `${part.x * 100}%`, top: `${part.y * 100}%`, width: `${part.w * 100}%`, height: `${part.h * 100}%` }} aria-hidden="true">
      <svg ref={box} className={right ? "right" : ""} viewBox="0 0 288 186">
        {CAPS.map(([k, name, x, y, w]) => (
          <g key={k} data-key={k}>
            <rect x={x} y={y} width={w} height={58} rx={8} />
            <text x={x + w / 2} y={y + 29}>{name}</text>
          </g>
        ))}
        <rect x={208} y={64} width={80} height={122} rx={38} />
        <path data-key="L" d="M247 65C226 65 209 82 209 103V114H247Z" />
        <path data-key="R" d="M249 65C270 65 287 82 287 103V114H249Z" />
        <path className="line" d="M208 115H288M248 65V114" />
        <rect className="wheel" x={243} y={80} width={10} height={20} rx={5} />
      </svg>
    </div>
  );
}
