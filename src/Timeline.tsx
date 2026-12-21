import { memo, RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Band, bandsOf, dayAt, Mark, marksOf, Place, toList, toRail, yearAtList, yearAtRail } from "./timelineLayout";

/** One day section in the library: its date, and how many clips. */
export type TimelineDay = { key: string; ts: number; count: number };
type Day = Place & { ts: number; count: number };

/** Nothing to redraw: the same marks, each within half a pixel. */
const sameMarks = (a: Mark[], b: Mark[]) =>
  a.length === b.length && a.every((x, i) => x.key === b[i].key && x.kind === b[i].kind && x.text === b[i].text && Math.abs(x.y - b[i].y) <= 0.5);

/** How far down the view the date that opens its year is (just under the pinned bars). */
const EYE = 60;
/** How long the years take to slide (App.css .timeline-rail). */
const SLIDE_MS = 320;

/**
 * Date scrubber down the right edge of the library, like Immich's: click or drag to
 * jump, with the date under the pointer in a bubble. The year in view is spread out,
 * with its months and days; every other year is only a label that opens it (see
 * timelineLayout). Memo: the library redraws as you scroll, and this only needs to when
 * its days change.
 */
export const Timeline = memo(function Timeline({ scroller, days }: { scroller: RefObject<HTMLDivElement | null>; days: TimelineDay[] }) {
  const rail = useRef<HTMLDivElement>(null);
  const viewBox = useRef<HTMLDivElement>(null);
  const [marks, setMarks] = useState<Mark[]>([]);
  const [hover, setHover] = useState<{ y: number; label: string; count: number } | null>(null);
  const dragging = useRef(false);
  // Where everything is now, and which year is open.
  const at = useRef<{ days: Day[]; bands: Band[]; total: number; open: number }>({ days: [], bands: [], total: 1, open: 0 });
  // A year you clicked stays open while the list is still about there: a short last year
  // can't scroll up to the top of the view, where the year is read from.
  const picked = useRef<{ year: number; scroll: number } | null>(null);

  // The "you are here" box moves on every scroll: set straight on the element,
  // once per frame, never through React (re-rendering every tick was the stutter).
  const placeView = useCallback(() => {
    const sc = scroller.current;
    const v = viewBox.current;
    const { bands } = at.current;
    if (!sc || !v || !bands.length) return;
    const y = toRail(bands, sc.scrollTop);
    v.style.transform = `translateY(${y}px)`;
    v.style.height = `${Math.max(3, toRail(bands, sc.scrollTop + sc.clientHeight) - y)}px`;
  }, [scroller]);

  const yearInView = useCallback(() => {
    const top = scroller.current?.scrollTop ?? 0;
    const { bands } = at.current;
    const p = picked.current;
    if (p && Math.abs(top - p.scroll) <= 200) {
      const i = bands.findIndex((b) => b.year === p.year);
      if (i >= 0) return i;
    } else picked.current = null;
    return yearAtList(bands, top + EYE);
  }, [scroller]);

  const layOut = useCallback(() => {
    const now = at.current;
    now.bands = bandsOf(now.days, now.total, rail.current?.clientHeight ?? 0, now.open);
    const out = marksOf(now.days, now.bands, now.open);
    setMarks((was) => (sameMarks(was, out) ? was : out));
    placeView();
  }, [placeView]);

  const sliding = useRef(0);
  // Scrolled: the box follows, and another year in view opens (never while dragging: the
  // rail would move under the pointer).
  const follow = useCallback(() => {
    const now = at.current;
    const open = dragging.current ? now.open : yearInView();
    if (open === now.open) return placeView();
    now.open = open;
    const v = viewBox.current;
    v?.classList.add("slide");
    window.clearTimeout(sliding.current);
    sliding.current = window.setTimeout(() => v?.classList.remove("slide"), SLIDE_MS);
    layOut();
  }, [yearInView, placeView, layOut]);

  // Each day's month and year, worked out once per list (formatting a date is slow, and
  // a big library has thousands of days).
  const named = useMemo(() => {
    const fmt = new Intl.DateTimeFormat(undefined, { month: "short" });
    return days.map((d) => {
      const date = new Date(d.ts);
      return { ...d, month: fmt.format(date), year: date.getFullYear() };
    });
  }, [days]);
  // Where each day section sits in the list. It runs as the page's height changes while
  // you scroll, so it finds the days in one pass and redraws only when a mark moved.
  const measure = useCallback(() => {
    const sc = scroller.current;
    if (!sc || !rail.current) return;
    const found = new Map<string, HTMLElement>();
    sc.querySelectorAll<HTMLElement>("[data-day]").forEach((el) => {
      if (!found.has(el.dataset.day ?? "")) found.set(el.dataset.day ?? "", el);
    });
    const now = at.current;
    now.days = named.flatMap((d) => {
      const el = found.get(d.key);
      return el ? [{ ...d, top: el.offsetTop }] : [];
    });
    now.total = Math.max(1, sc.scrollHeight);
    now.bands = bandsOf(now.days, now.total, rail.current.clientHeight, now.open);
    if (!dragging.current) now.open = yearInView();
    layOut();
  }, [scroller, named, yearInView, layOut]);

  useLayoutEffect(measure, [measure]);
  useEffect(() => {
    const sc = scroller.current;
    if (!sc) return;
    let frame = 0;
    const onScroll = () => {
      if (!frame)
        frame = requestAnimationFrame(() => {
          frame = 0;
          follow();
        });
    };
    sc.addEventListener("scroll", onScroll, { passive: true });
    // Thumbnails loading, the window resizing: re-measure, at most once a frame.
    let measuring = 0;
    const ro = new ResizeObserver(() => {
      if (!measuring)
        measuring = requestAnimationFrame(() => {
          measuring = 0;
          measure();
        });
    });
    ro.observe(sc);
    if (sc.firstElementChild) ro.observe(sc.firstElementChild);
    Array.from(sc.children).forEach((c) => ro.observe(c));
    return () => {
      sc.removeEventListener("scroll", onScroll);
      ro.disconnect();
      cancelAnimationFrame(frame);
      cancelAnimationFrame(measuring);
    };
  }, [scroller, measure, follow]);

  const label = (ts: number) =>
    new Date(ts).toLocaleDateString(undefined, {
      weekday: "short",
      month: "short",
      day: "numeric",
      year: new Date(ts).getFullYear() === new Date().getFullYear() ? undefined : "numeric",
    });
  const railY = (e: React.PointerEvent) => {
    const rect = rail.current!.getBoundingClientRect();
    return Math.max(0, Math.min(rect.height - 0.01, e.clientY - rect.top));
  };
  const move = (e: React.PointerEvent) => {
    const sc = scroller.current;
    const { days: list, bands, open } = at.current;
    if (!sc || !bands.length) return;
    const y = railY(e);
    const i = yearAtRail(bands, y);
    if (i !== open && !dragging.current) {
      const { year } = bands[i];
      return setHover({ y, label: `Open ${year}`, count: list.reduce((n, d) => n + (d.year === year ? d.count : 0), 0) });
    }
    const d = dayAt(list, toList(bands, y));
    setHover(d ? { y, label: label(d.ts), count: d.count } : null);
    // Dragging follows the pointer smoothly instead of hopping from day to day, and
    // keeps it in the middle of the "you are here" box.
    if (dragging.current) sc.scrollTop = toList(bands, y) - sc.clientHeight / 2;
  };
  const press = (e: React.PointerEvent<HTMLDivElement>) => {
    const sc = scroller.current;
    const { days: list, bands, open } = at.current;
    if (!sc || !bands.length) return;
    const y = railY(e);
    const i = yearAtRail(bands, y);
    // A closed year opens at its start; in the open one, a click goes to the start of the
    // day under the pointer.
    const d = i === open ? dayAt(list, toList(bands, y)) : list.find((x) => x.year === bands[i].year);
    if (d) sc.scrollTop = d.top - 8;
    if (i !== open) {
      picked.current = { year: bands[i].year, scroll: sc.scrollTop };
      setHover(null);
      return follow();
    }
    dragging.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const release = () => {
    if (!dragging.current) return;
    dragging.current = false;
    follow();
  };

  if (days.length < 2) return <div className="timeline-rail empty-rail" ref={rail} />;

  return (
    <div
      className={`timeline-rail ${hover ? "active" : ""}`}
      ref={rail}
      onPointerMove={move}
      onPointerLeave={() => !dragging.current && setHover(null)}
      onPointerDown={press}
      onPointerUp={release}
      onPointerCancel={release}
      role="scrollbar"
      aria-label="Jump to a date"
      aria-orientation="vertical"
    >
      <div className="tl-view" ref={viewBox} />
      {marks.map((m) => (
        <span key={m.key} className={`tl-day ${m.kind}`} style={{ transform: `translateY(${m.y}px)` }}>
          {m.text && <em>{m.kind === "year" ? <b>{m.text}</b> : m.text}</em>}
        </span>
      ))}
      {hover && (
        <div className="tl-bubble" style={{ top: hover.y }}>
          {hover.label}
          {hover.count > 0 && <small>{hover.count.toLocaleString()} clip{hover.count === 1 ? "" : "s"}</small>}
        </div>
      )}
    </div>
  );
});
