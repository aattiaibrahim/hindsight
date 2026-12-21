import { useEffect, useRef } from "react";
import { Sparkles } from "lucide-react";

/**
 * A one-time tip pointing at a feature: a dark card with an icon, a title and "Got it",
 * and (except over the picture) a ring that glows around what it points at. The motion
 * uses the Web Animations API, which the "reduce motion" CSS doesn't switch off: a tip
 * nobody notices is no use.
 */
export function Tip({ place, title, onDone, more, pulses = Infinity, children }: {
  place: "below" | "below-left" | "above" | "picture" | "right" | "left";
  title: string;
  onDone: () => void;
  /** A quieter button beside "Got it" */
  more?: { label: string; run: () => void };
  /** How often the ring glows, then stays lit */
  pulses?: number;
  children: React.ReactNode;
}) {
  const card = useRef<HTMLDivElement>(null);
  const ring = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const shift = place === "above" ? 6 : -6;
    const center = place === "picture" ? "translateX(-50%) " : "";
    const all = [
      card.current?.animate(
        [{ opacity: 0, transform: `${center}translateY(${shift}px)` }, { opacity: 1, transform: `${center}translateY(0)` }],
        { duration: 220, easing: "ease-out", fill: "both" },
      ),
      ring.current?.animate(
        [
          { boxShadow: "0 0 0 2px var(--accent), 0 0 4px 0 color-mix(in srgb, var(--accent) 55%, transparent)" },
          { boxShadow: "0 0 0 2px var(--accent), 0 0 16px 4px color-mix(in srgb, var(--accent) 55%, transparent)" },
        ],
        { duration: 1000, direction: "alternate", iterations: pulses, easing: "ease-in-out", fill: "both" },
      ),
    ];
    return () => all.forEach((a) => a?.cancel());
  }, [place, pulses]);
  return (
    <>
      {place !== "picture" && <span ref={ring} className="tip-ring" aria-hidden="true" />}
      <div ref={card} className={`tip tip-${place}`} role="status" onPointerDown={(e) => e.stopPropagation()}>
        <div className="tip-main">
          <span className="tip-icon" aria-hidden="true">
            <Sparkles size={15} strokeWidth={2} />
          </span>
          <div>
            <div className="tip-title">{title}</div>
            <div className="tip-body">{children}</div>
          </div>
        </div>
        <div className="tip-actions">
          {more && (
            <button className="tip-more" onClick={more.run}>
              {more.label}
            </button>
          )}
          <button className="tip-ok" onClick={onDone}>
            Got it
          </button>
        </div>
      </div>
    </>
  );
}
