import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { EllipsisVertical } from "lucide-react";

export type CardAction = {
  key: string;
  name: string;
  /** What it does, in full: its tooltip, and for screen readers */
  label: string;
  icon: ReactNode;
  danger?: boolean;
  run: (e: React.MouseEvent) => void;
};

/**
 * What you can do with a clip: a ⋮ in the corner of its picture while you point at it, and a
 * normal menu when you click that. The menu is over the whole window, so it fits any card.
 */
export function CardMenu({ actions, of }: { actions: CardAction[]; of: string }) {
  const button = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState<"mouse" | "keys" | null>(null);
  const close = (refocus: boolean) => {
    setOpen(null);
    if (refocus) button.current?.focus();
  };
  return (
    <>
      {/* Not a real button: the card around it is one. The empty title keeps the clip's path from covering it. */}
      <span
        ref={button}
        className={`card-more ${open ? "open" : ""}`}
        role="button"
        tabIndex={0}
        title=""
        aria-label={`More for ${of}`}
        aria-haspopup="menu"
        aria-expanded={!!open}
        onClick={(e) => {
          e.stopPropagation();
          setOpen("mouse");
        }}
        onKeyDown={(e) => {
          if (e.key !== "Enter" && e.key !== " " && e.key !== "ArrowDown") return;
          e.preventDefault();
          e.stopPropagation();
          if (!e.repeat) setOpen("keys");
        }}
      >
        <EllipsisVertical size={16} strokeWidth={2.25} aria-hidden="true" />
      </span>
      {open && button.current && <Menu actions={actions} from={button.current} keys={open === "keys"} onClose={close} />}
    </>
  );
}

function Menu({ actions, from, keys, onClose }: { actions: CardAction[]; from: HTMLElement; keys: boolean; onClose: (refocus: boolean) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const [at, setAt] = useState(keys ? 0 : -1);
  const closing = useRef(onClose);
  closing.current = onClose;

  // Under the ⋮, its right edges lined up; above it when there's no room below.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const b = from.getBoundingClientRect();
    const below = b.bottom + 4;
    setPos({
      left: Math.max(8, Math.min(b.right - el.offsetWidth, window.innerWidth - el.offsetWidth - 8)),
      top: below + el.offsetHeight + 8 > window.innerHeight ? Math.max(8, b.top - el.offsetHeight - 4) : below,
    });
  }, [from, actions.length]);
  // It takes the keyboard once it's placed (it's hidden until then).
  const placed = !!pos;
  useEffect(() => {
    if (placed) box.current?.focus({ preventScroll: true });
  }, [placed]);
  // It would stay behind while its clip moves away.
  useEffect(() => {
    const gone = () => closing.current(false);
    window.addEventListener("wheel", gone, { passive: true });
    window.addEventListener("resize", gone);
    window.addEventListener("blur", gone);
    return () => {
      window.removeEventListener("wheel", gone);
      window.removeEventListener("resize", gone);
      window.removeEventListener("blur", gone);
    };
  }, []);

  const items = () => [...(box.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
  const onKey = (e: React.KeyboardEvent) => {
    // Never the library's own keys (Enter opens a clip, Delete deletes it).
    e.stopPropagation();
    const n = actions.length;
    const to = { ArrowDown: (at + 1) % n, ArrowUp: at <= 0 ? n - 1 : at - 1, Home: 0, End: n - 1 }[e.key];
    if (to != null) {
      e.preventDefault();
      setAt(to);
    } else if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      onClose(true);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      if (!e.repeat && at >= 0) items()[at]?.click();
    }
  };
  // React passes events on to the card the menu came from: they stop here.
  const stop = (e: React.SyntheticEvent) => e.stopPropagation();

  return createPortal(
    <div onClick={stop} onPointerDown={stop} onMouseDown={stop} onDoubleClick={stop} onContextMenu={stop} onFocus={stop} onPointerOver={stop}>
      {/* A click anywhere else only closes the menu: it doesn't open a clip. */}
      <div className="card-menu-back" onClick={() => onClose(false)} onContextMenu={(e) => (e.preventDefault(), onClose(false))} />
      <div
        ref={box}
        className="card-menu"
        role="menu"
        tabIndex={-1}
        aria-activedescendant={at >= 0 ? `card-menu-${actions[at]?.key}` : undefined}
        style={pos ?? { left: 0, top: 0, visibility: "hidden" }}
        onKeyDown={onKey}
        onPointerLeave={() => setAt(-1)}
      >
        <span
          className={`card-menu-at ${actions[at]?.danger ? "danger" : ""}`}
          aria-hidden="true"
          style={{ opacity: at < 0 ? 0 : 1, transform: `translateY(${Math.max(0, at) * 32}px)` }}
        />
        {actions.map((a, i) => (
          <button
            key={a.key}
            id={`card-menu-${a.key}`}
            type="button"
            role="menuitem"
            tabIndex={-1}
            title={a.label}
            className={`${a.danger ? "danger" : ""} ${i === at ? "at" : ""}`}
            onPointerMove={() => i !== at && setAt(i)}
            onClick={(e) => {
              a.run(e);
              onClose(false);
            }}
          >
            {a.icon}
            {a.name}
          </button>
        ))}
      </div>
    </div>,
    document.body,
  );
}
