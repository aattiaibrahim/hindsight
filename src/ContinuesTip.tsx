import { RefObject, useLayoutEffect, useRef, useState } from "react";
import { useSettings } from "./hooks";
import { settingsGoTo } from "./settingsPages";
import { Tip } from "./Tip";

/** The tip's width and its gap to the card (App.css .tip) */
const ROOM = 284;

/**
 * Shown once ever, on the first clip on screen that continues another (no_repeat.rs):
 * why it's shorter. It lies among the clips, over its card, so it scrolls with it.
 */
export function ContinuesTip({ page, layout, active, onSettings }: { page: RefObject<HTMLDivElement | null>; layout: unknown; active: boolean; onSettings: () => void }) {
  const [settings, update] = useSettings();
  const [at, setAt] = useState<{ left: number; top: number; width: number; height: number; place: "right" | "left" | "below-left" } | null>(null);
  /** The clip it's on */
  const shown = useRef<string | undefined>(undefined);
  // One tip at a time: the side menu's come first.
  const wanted = active && !!settings && !!settings.tipsSeen?.includes("look") && !settings.tipsSeen.includes("continues");
  useLayoutEffect(() => {
    const sc = page.current;
    const list = sc?.querySelector(".lib-view-content");
    if (!wanted || !sc || !list) return;
    let timer = 0;
    const find = () => {
      const view = sc.getBoundingClientRect();
      const from = list.getBoundingClientRect();
      const cards = [...sc.querySelectorAll<HTMLElement>(".card .continues-tag, .card .combine-btn")].map((t) => {
        const el = t.closest<HTMLElement>(".card")!;
        return { path: el.dataset.path, r: el.querySelector(".thumb")!.getBoundingClientRect() };
      });
      // Once up it stays with its clip; the first time, that's one you can see.
      const card =
        cards.find((c) => shown.current && c.path === shown.current) ??
        cards.find(({ r }) => r.width > 0 && r.top >= view.top && r.bottom <= view.bottom);
      shown.current = card?.path;
      if (!card) return setAt(null);
      const { r } = card;
      setAt({
        left: r.left - from.left,
        top: r.top - from.top,
        width: r.width,
        height: r.height,
        place: view.right - r.right > ROOM ? "right" : r.left - view.left > ROOM ? "left" : "below-left",
      });
    };
    // Once the cards have settled: a new clip flies in, and a resize moves them all.
    const soon = () => {
      clearTimeout(timer);
      timer = window.setTimeout(find, shown.current ? 250 : 800);
    };
    soon();
    const ro = new ResizeObserver(soon);
    ro.observe(list);
    return () => {
      clearTimeout(timer);
      ro.disconnect();
    };
  }, [wanted, layout, page]);
  if (!wanted || !at) return null;
  const { place, ...box } = at;
  const done = () => void update({ tipsSeen: [...new Set([...(settings.tipsSeen ?? []), "continues"])] }).catch(() => {});
  return (
    <div className="tip-anchor continues-tip" style={box}>
      <Tip
        place={place}
        title="Only what's new"
        pulses={6}
        onDone={done}
        more={{
          label: "Change in Settings",
          run: () => {
            done();
            settingsGoTo("recording");
            onSettings();
          },
        }}
      >
        You saved this soon after another clip, so it starts where that one ended. Nothing is recorded twice.
      </Tip>
    </div>
  );
}
