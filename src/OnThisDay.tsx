import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { moving } from "./activity";
import { ClipFile } from "./api";
import { GameIcon } from "./GameIcon";
import { useNearView, useThumb } from "./hooks";

export type Memory = { label: string; years: number; clips: ClipFile[] };

const DAY = 86_400_000;

/**
 * Clips from this date in earlier years, like Immich's "On this day":
 * "1 year ago today", "2 years ago". A year with nothing on the exact day
 * falls back to that week ("This week, 1 year ago"). Newest year first.
 */
export function memoriesFor(clips: ClipFile[], now = new Date()): Memory[] {
  const out: Memory[] = [];
  const years = new Map<number, ClipFile[]>();
  for (const c of clips) {
    const d = new Date(c.modified);
    const back = now.getFullYear() - d.getFullYear();
    if (back >= 1 && back <= 20) years.set(back, [...(years.get(back) ?? []), c]);
  }
  for (const back of [...years.keys()].sort((a, b) => a - b)) {
    const list = years.get(back)!;
    const sameDay = list.filter((c) => {
      const d = new Date(c.modified);
      return d.getMonth() === now.getMonth() && d.getDate() === now.getDate();
    });
    // The same date that year, ±3 days.
    const then = new Date(now);
    then.setFullYear(now.getFullYear() - back);
    const week = list.filter((c) => Math.abs(c.modified - then.getTime()) <= 3.5 * DAY);
    const ago = `${back} year${back === 1 ? "" : "s"} ago`;
    if (sameDay.length) out.push({ label: `${ago} today`, years: back, clips: sameDay.sort((a, b) => a.modified - b.modified) });
    else if (week.length) out.push({ label: `This week, ${ago}`, years: back, clips: week.sort((a, b) => a.modified - b.modified) });
  }
  return out;
}

/** Clips that fly on their own; a busier day's other clips fade in with the last of them. */
const DEALT = 12;
const CLOSE_MS = 340;
const SLIDE = "cubic-bezier(0.16, 1, 0.3, 1)";

/** Where a clip's picture sits in the stack of the card it's dealt from. */
function inStack(el: Element, pic: DOMRect) {
  const r = el.getBoundingClientRect();
  return { x: pic.left + pic.width / 2 - r.left - r.width / 2, y: pic.top + pic.height / 2 - r.top - r.height / 2, s: pic.width / (r.width || 1) };
}

/** The panel growing open (or shut), so what's under it slides instead of jumping. */
function foldPanel(panel: HTMLElement, shut: boolean) {
  const full = panel.offsetHeight;
  const closed = { height: "30px", marginBottom: "-42px", opacity: 0 }; // its padding, and the gap above it
  const opened = { height: `${full}px`, marginBottom: "0px", opacity: 1 };
  return panel.animate(shut ? [opened, closed] : [closed, opened], {
    duration: shut ? CLOSE_MS : 420,
    easing: shut ? "cubic-bezier(0.5, 0, 0.2, 1)" : SLIDE,
    fill: shut ? "forwards" : "none",
  });
}

/** The day's clips fly out of the card's stack and land in their places, one after another. */
function deal(panel: HTMLElement, card: HTMLElement): Animation[] {
  const pic = card.querySelector(".memory-pic")!.getBoundingClientRect();
  const clips = [...panel.querySelectorAll<HTMLElement>(".memory-clip")];
  const from = clips.slice(0, DEALT).map((c) => inStack(c.querySelector(".thumb")!, pic));
  const gap = Math.min(85, 500 / clips.length);
  const fade = (el: Element, delay: number) => el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 240, delay, easing: "ease-out", fill: "backwards" });
  const out = [
    card.animate([{ scale: "1" }, { scale: "0.95", offset: 0.3 }, { scale: "1" }], { duration: 420, easing: "ease-out" }),
    foldPanel(panel, false),
    fade(panel.querySelector(".memory-panel-head")!, 200),
  ];
  clips.forEach((c, i) => {
    const p = from[i];
    if (!p) return out.push(fade(c, 90 + DEALT * gap + 300));
    const delay = 90 + i * gap;
    out.push(
      c.querySelector(".thumb")!.animate(
        [
          { transform: `translate(${p.x}px, ${p.y}px) scale(${p.s * 0.94}) rotate(0deg)`, opacity: 0 },
          { opacity: 1, offset: 0.08 },
          { transform: `translate(${p.x * 0.45}px, ${p.y * 0.4 - 24}px) scale(${((p.s + 1) / 2) * 1.04}) rotate(${i % 2 ? 9 : -9}deg)`, offset: 0.45 },
          { transform: "translate(0px, 0px) scale(1) rotate(0deg)", opacity: 1 },
        ],
        { duration: 640, delay, easing: "cubic-bezier(0.3, 0.7, 0.2, 1)", fill: "backwards" },
      ),
      ...[...c.querySelectorAll(":scope > :not(.thumb)")].map((t) => fade(t, delay + 470)),
    );
  });
  return out;
}

/** And back into the stack. */
function gather(panel: HTMLElement, card: HTMLElement): Animation[] {
  const pic = card.querySelector(".memory-pic")!.getBoundingClientRect();
  const clips = [...panel.querySelectorAll<HTMLElement>(".memory-clip")];
  const to = clips.slice(0, DEALT).map((c) => inStack(c.querySelector(".thumb")!, pic));
  const gone = (el: Element, duration: number) => el.animate([{ opacity: 1 }, { opacity: 0 }], { duration, easing: "ease-out", fill: "forwards" });
  const out = [foldPanel(panel, true), gone(panel.querySelector(".memory-panel-head")!, 120)];
  clips.forEach((c, i) => {
    const p = to[i];
    if (!p) return out.push(gone(c, 120));
    out.push(
      c.querySelector(".thumb")!.animate(
        [{ transform: "none", opacity: 1 }, { opacity: 1, offset: 0.75 }, { transform: `translate(${p.x}px, ${p.y}px) scale(${p.s * 0.94})`, opacity: 0 }],
        { duration: CLOSE_MS - 20, easing: "cubic-bezier(0.5, 0, 0.3, 1)", fill: "forwards" },
      ),
      ...[...c.querySelectorAll(":scope > :not(.thumb)")].map((t) => gone(t, 90)),
    );
  });
  return out;
}

function MemoryCard({ m, on, onOpen }: { m: Memory; on: boolean; onOpen: () => void }) {
  const [ref, near] = useNearView<HTMLButtonElement>(".lib-page", "200px");
  const cover = m.clips[0];
  const thumb = useThumb(near ? cover.path : "", cover.modified);
  const games = [...new Set(m.clips.map((c) => c.folder))];
  const n = m.clips.length;
  return (
    <button
      ref={ref}
      className={`memory-card ${on ? "on" : ""} ${n > 1 ? "stack" : ""}`}
      data-memory={m.label}
      aria-expanded={on}
      onClick={onOpen}
      title={`${n} clip${n === 1 ? "" : "s"}: ${games.join(", ")}`}
    >
      <span className="memory-pic">
        {thumb && <img src={thumb} alt="" />}
        <span className="memory-shade" />
        <span className="memory-badge">{m.years === 1 ? "1 year ago" : `${m.years} years ago`}</span>
        {n > 1 && <span className="memory-count">{n} clips</span>}
        <span className="memory-text">
          <strong>{m.label.startsWith("This week") ? "That week" : "This day"}</strong>
          <small>{new Date(cover.modified).toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric", year: "numeric" })}</small>
        </span>
      </span>
      {/* The games, sticking out of the corner (fanned out when there are several). */}
      <span className="memory-games" aria-hidden="true">
        {games.slice(0, 3).map((g) => (
          <GameIcon key={g} name={g} size={30} />
        ))}
        {games.length > 3 && <span className="memory-more">+{games.length - 3}</span>}
      </span>
    </button>
  );
}

function MemoryClip({ clip, order, onOpen }: { clip: ClipFile; /** Earlier clips fly over later ones */ order: number; onOpen: () => void }) {
  const thumb = useThumb(clip.path, clip.modified);
  return (
    <button className="card memory-clip" style={{ zIndex: order }} onClick={onOpen} title={clip.path}>
      <div className={`thumb ${thumb ? "" : "loading"}`}>{thumb && <img src={thumb} alt="" />}</div>
      <span className="card-title">{clip.name}</span>
      <span className="card-meta">
        <GameIcon name={clip.folder} size={14} />
        <span>
          {clip.folder} · {new Date(clip.modified).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}
        </span>
      </span>
    </button>
  );
}

/** The "On this day" strip at the top of the library (nothing when there's nothing). */
export function OnThisDay({ clips, onOpenClip }: { clips: ClipFile[]; onOpenClip: (path: string) => void }) {
  const today = new Date().toDateString();
  const [hidden, setHidden] = useState(() => {
    try {
      return localStorage.getItem("rewind.memoriesHidden") === today;
    } catch {
      return false;
    }
  });
  const memories = useMemo(() => memoriesFor(clips), [clips]);
  const [open, setOpen] = useState<Memory | null>(null);
  // Going back into the stack: still drawn until its clips are there.
  const [closing, setClosing] = useState(false);
  const section = useRef<HTMLElement>(null);
  const running = useRef<Animation[]>([]);
  const closed = useRef(0);
  const settle = useCallback(() => {
    clearTimeout(closed.current);
    running.current.forEach((a) => a.cancel());
    running.current = [];
  }, []);
  const parts = useCallback((label: string) => {
    const panel = section.current?.querySelector<HTMLElement>(".memory-panel");
    const card = [...(section.current?.querySelectorAll<HTMLElement>(".memory-card") ?? [])].find((c) => c.dataset.memory === label);
    return panel && card ? { panel, card } : null;
  }, []);
  useLayoutEffect(() => {
    const p = open && !closing && moving() ? parts(open.label) : null;
    if (p) running.current = deal(p.panel, p.card);
    return settle;
  }, [open, closing, parts, settle]);
  const close = useCallback(() => setClosing(true), []);
  useLayoutEffect(() => {
    if (!open || !closing) return;
    const done = () => {
      setOpen(null);
      setClosing(false);
    };
    const p = moving() ? parts(open.label) : null;
    if (!p) return done();
    running.current = gather(p.panel, p.card);
    closed.current = window.setTimeout(done, CLOSE_MS);
  }, [open, closing, parts]);
  const toggle = (m: Memory) => {
    if (open?.label === m.label && !closing) return close();
    setOpen(m);
    setClosing(false);
  };
  // Esc closes the day's clips (unless a dialog or a text box has it).
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.querySelector(".modal-backdrop")) return;
      const tag = (e.target as HTMLElement).tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, close]);
  if (memories.length === 0) return null;
  // Hidden for today: one slim line, to bring it back.
  if (hidden)
    return (
      <div className="memories-hidden">
        <span className="muted">On this day is hidden for today</span>
        <button
          className="btn small ghost"
          onClick={() => {
            setHidden(false);
            try {
              localStorage.removeItem("rewind.memoriesHidden");
            } catch {
              /* shown for this visit */
            }
          }}
        >
          Show
        </button>
      </div>
    );
  return (
    <section ref={section} className="memories" aria-label="On this day">
      <div className="memories-head">
        <span className="memories-title">
          <h3>On this day</h3>
          <small className="muted">{new Date().toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" })}</small>
        </span>
        <button
          className="btn small ghost"
          onClick={() => {
            setHidden(true);
            try {
              localStorage.setItem("rewind.memoriesHidden", today);
            } catch {
              /* only hides it for today */
            }
          }}
          title="Hide until tomorrow"
        >
          Hide for today
        </button>
      </div>
      <div className="memories-row">
        {memories.map((m) => (
          <MemoryCard key={m.label} m={m} on={!closing && open?.label === m.label} onOpen={() => toggle(m)} />
        ))}
      </div>
      {/* That day's clips, like the gallery: each opens in Studio like any other clip. */}
      {open && (
        <div className="memory-panel">
          <div className="memory-panel-head">
            <strong>{open.label}</strong>
            <small className="muted">
              {open.clips.length} clip{open.clips.length === 1 ? "" : "s"}
            </small>
            <span style={{ flex: 1 }} />
            <button className="memory-close" aria-label="Close" title="Close (Esc)" onClick={close}>
              <span className="memory-close-x" aria-hidden="true">
                <svg viewBox="0 0 24 24" width="12" height="12">
                  <path d="M6 6l12 12M18 6L6 18" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" />
                </svg>
              </span>
              Close
            </button>
          </div>
          <div className="memory-clips">
            {open.clips.map((c, i) => (
              <MemoryClip key={c.path} clip={c} order={open.clips.length - i} onOpen={() => onOpenClip(c.path)} />
            ))}
          </div>
        </div>
      )}
    </section>
  );
}
