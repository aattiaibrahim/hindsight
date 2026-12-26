import { useEffect, useRef, useState } from "react";
import { Icon } from "./icons";

const GAP = 6;
const EDGE = 12;

/**
 * A setting's name, with a small "?" that opens its explanation in a bubble over the page,
 * so nothing moves. The explanation is always in the page (only hidden), so Settings search
 * still finds its words. Warnings and live status don't belong in it: put those after it,
 * in plain sight.
 */
export function SettingLabel({ children, help }: { children: React.ReactNode; help?: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const btn = useRef<HTMLSpanElement>(null);
  const bubble = useRef<HTMLElement>(null);
  // The press itself closes an open bubble, so its click mustn't open it again.
  const wasOpen = useRef(false);
  useEffect(() => {
    const el = bubble.current;
    if (!el) return;
    const on = () => setOpen(el.matches(":popover-open"));
    el.addEventListener("toggle", on);
    return () => el.removeEventListener("toggle", on);
  }, [help]);
  // It stays where it opened, so it closes once the page moves under it.
  useEffect(() => {
    if (!open) return;
    const close = (e: Event) => {
      if (e.target !== bubble.current) bubble.current?.hidePopover();
    };
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
    };
  }, [open]);
  const toggle = (e: React.SyntheticEvent) => {
    // Inside a <label>, this mustn't also flip the setting's switch.
    e.preventDefault();
    e.stopPropagation();
    const el = bubble.current;
    const b = btn.current?.getBoundingClientRect();
    if (!el || !b) return;
    const showing = wasOpen.current || el.matches(":popover-open");
    wasOpen.current = false;
    if (showing) return el.hidePopover();
    el.showPopover();
    const { width, height } = el.getBoundingClientRect();
    const below = b.bottom + GAP;
    el.style.left = `${Math.max(EDGE, Math.min(b.left - EDGE, window.innerWidth - width - EDGE))}px`;
    el.style.top = `${Math.max(EDGE, below + height > window.innerHeight - EDGE ? b.top - GAP - height : below)}px`;
  };
  if (!help) return <span className="set-name">{children}</span>;
  return (
    <>
      <span className="set-name">
        {children}
        {/* Not a <button>: a <label> hands a click on its text to the first one inside it,
            so clicking the setting's name would open this instead of using the setting. */}
        <span
          ref={btn}
          role="button"
          tabIndex={0}
          className="set-help-btn"
          aria-expanded={open}
          aria-label="What this does"
          title={open ? undefined : "What this does"}
          onPointerDown={() => (wasOpen.current = !!bubble.current?.matches(":popover-open"))}
          onClick={toggle}
          onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && toggle(e)}
        >
          <Icon name="help" size={14} />
        </span>
      </span>
      <small
        ref={bubble}
        className="set-help"
        popover="auto"
        onClick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          // What a button in it does shows in the row, which the bubble covers.
          if ((e.target as Element).closest("button")) e.currentTarget.hidePopover();
        }}
      >
        {help}
      </small>
    </>
  );
}
