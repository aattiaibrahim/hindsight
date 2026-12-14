import { useLayoutEffect, useRef, type ReactNode } from "react";

/**
 * The plain buttons over a clip's picture (audio cards, and clips when the arm is off): a small
 * group in its top right corner. The name of the one you point at shows just under it, kept
 * inside the picture and above everything else.
 */
export function CardStrip({ children }: { children: ReactNode }) {
  const label = useRef<HTMLSpanElement>(null);
  const at = useRef<HTMLElement | null>(null);

  const place = () => {
    const l = label.current;
    if (!l) return;
    const b = at.current?.isConnected ? at.current : null;
    l.classList.toggle("on", !!b);
    const box = l.offsetParent;
    if (!b || !box) return;
    l.textContent = b.dataset.tip ?? "";
    l.classList.toggle("danger", b.classList.contains("danger"));
    const r = b.getBoundingClientRect();
    const middle = r.left - box.getBoundingClientRect().left + r.width / 2;
    l.style.left = `${Math.max(4, Math.min(box.clientWidth - l.offsetWidth - 4, middle - l.offsetWidth / 2))}px`;
  };
  const point = (e: { target: EventTarget }, focus = false) => {
    const b = (e.target as Element).closest<HTMLElement>("[data-tip]");
    at.current = b && (!focus || b.matches(":focus-visible")) ? b : null;
    place();
  };
  const leave = () => {
    at.current = null;
    place();
  };
  // A button can change while it's pointed at ("Mark as spoiler" to "Not a spoiler").
  useLayoutEffect(() => {
    if (at.current) place();
  });

  return (
    <>
      {/* The empty title keeps the clip's path (the card's own tooltip) from covering the buttons. */}
      <div className="card-actions" title="" onPointerOver={point} onPointerLeave={leave} onFocus={(e) => point(e, true)} onBlur={leave}>
        {children}
      </div>
      <span className="card-tip" ref={label} aria-hidden="true" />
    </>
  );
}
