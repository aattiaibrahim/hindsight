import { useEffect, useLayoutEffect, useRef, useSyncExternalStore, type ReactNode } from "react";
import { Arm, ARM_STEP, armLayout, drawFan, drawRing, type ArmKey, type ArmLayout } from "./arm";
import { CardStrip } from "./CardStrip";

export type CardAction = {
  key: ArmKey;
  /** Shown on or by the button, and a shorter one for smaller cards */
  name: string;
  short?: string;
  /** For screen readers: what it does */
  label: string;
  icon: ReactNode;
  danger?: boolean;
  count?: number;
  run: (e: React.MouseEvent) => void;
};

/** Pointed at this long before the arm comes out, so crossing the page stays calm. */
const REST_MS = 320;
/** Out for this long under a mouse that hasn't moved: the button under it lights up and takes its click. */
const STILL_MS = 900;
/** Not moved for this long: the arm holds still, and nothing is drawn any more. */
const IDLE_MS = 5000;

/** Where the mouse came onto a card that had no menu yet: that menu is built too late to see it itself. */
const entered = { x: 0, y: 0 };
export const enteredAt = (e: React.PointerEvent) => {
  entered.x = e.clientX;
  entered.y = e.clientY;
};

// One watcher for every card: Settings' switch and "Animations: Off" are attributes on <html> (hooks.ts).
const listeners = new Set<() => void>();
let watcher: MutationObserver | null = null;
const subscribe = (f: () => void) => {
  listeners.add(f);
  if (!watcher) {
    watcher = new MutationObserver(() => listeners.forEach((l) => l()));
    watcher.observe(document.documentElement, { attributes: true, attributeFilter: ["data-arm", "data-motion"] });
  }
  return () => {
    listeners.delete(f);
  };
};
/** On in Settings. It moves even when Windows has its animations off, but not when Hindsight's own are. */
const armOn = () => document.documentElement.dataset.arm !== "off" && document.documentElement.dataset.motion !== "reduce";

/** Enter and Space press a button that isn't a real one (a card is a <button>, so these can't be). */
const press = (e: React.KeyboardEvent<HTMLElement>) => {
  if (e.key !== "Enter" && e.key !== " ") return;
  e.preventDefault();
  e.stopPropagation();
  if (!e.repeat) e.currentTarget.click();
};

/** What you can do with a clip, over its picture while you point at it. */
export function CardMenu({ actions, plain = false }: { actions: CardAction[]; plain?: boolean }) {
  const arm = useSyncExternalStore(subscribe, armOn);
  if (arm && !plain) return <ArmMenu actions={actions} />;
  return (
    <CardStrip>
      {actions.map((a) => (
        <span
          key={a.key}
          role="button"
          tabIndex={0}
          className={a.danger ? "danger" : undefined}
          aria-label={a.label}
          data-tip={a.name}
          onKeyDown={press}
          onClick={(e) => {
            e.stopPropagation();
            a.run(e);
          }}
        >
          {a.icon}
          {a.count && a.count > 1 ? <b>{a.count}</b> : null}
        </span>
      ))}
    </CardStrip>
  );
}

function ArmMenu({ actions }: { actions: CardAction[] }) {
  const box = useRef<HTMLDivElement>(null);
  const veil = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const tip = useRef<HTMLSpanElement>(null);
  const changed = useRef<() => void>(() => {});
  // Its buttons can change while it's open ("Spoiler" to "Not a spoiler"): measured again.
  useLayoutEffect(() => changed.current());

  useEffect(() => {
    const el = box.current;
    const cv = canvas.current;
    const g = cv?.getContext("2d");
    const card = el?.closest<HTMLElement>(".card");
    if (!el || !cv || !g || !card) return;

    type B = { el: HTMLElement; w: number; h: number; scale: number };
    let buttons: B[] = [];
    let lay: ArmLayout | null = null;
    let w = 0;
    let h = 0;
    let arm: Arm | null = null;
    let hot: HTMLElement | null = null;
    let opened = false;
    let openedAt = 0;
    let closedAt = 0;
    let shown = 0; // 0 hidden .. 1 all out
    let inside = false;
    let timer = 0;
    let frame = 0;
    let last = 0;
    let acc = 0;
    let t = Math.random() * 20;
    let awake = 1;
    let movedAt = 0;
    let ringX = 0;
    let ringY = 0;
    const mouse = { x: 0, y: 0, has: false };
    const restAt = { x: 0, y: 0 };

    const measure = () => {
      w = el.clientWidth;
      h = el.clientHeight;
      const found = [...el.querySelectorAll<HTMLElement>("[data-k]")];
      lay = armLayout(w, h, found.map((b) => b.dataset.k as ArmKey));
      el.dataset.names = lay.names;
      el.style.setProperty("--arm-size", `${lay.size}px`);
      buttons = found.map((b) => ({ el: b, w: b.offsetWidth, h: b.offsetHeight, scale: buttons.find((o) => o.el === b)?.scale ?? 1 }));
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const pw = Math.round(w * dpr);
      const ph = Math.round(h * dpr);
      if (cv.width !== pw || cv.height !== ph) {
        cv.width = pw;
        cv.height = ph;
      }
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    const wake = () => {
      movedAt = performance.now();
      if (frame || !arm) return;
      last = performance.now();
      frame = requestAnimationFrame(tick);
    };
    const open = (now: boolean) => {
      window.clearTimeout(timer);
      if (!opened) {
        opened = true;
        openedAt = performance.now();
        measure();
        if (!lay || w < 1) {
          opened = false;
          return;
        }
        if (!arm) {
          arm = new Arm(-18 * lay.scale, h + 18 * lay.scale, lay.scale);
          ringX = lay.cx;
          ringY = lay.cy;
          shown = 0;
        }
        restAt.x = mouse.x;
        restAt.y = mouse.y;
        el.classList.add("on");
        card.dataset.arm = "open";
      }
      if (now) el.classList.add("ready");
      wake();
    };
    const close = () => {
      window.clearTimeout(timer);
      if (!opened) return;
      opened = false;
      closedAt = performance.now();
      hot = null;
      el.classList.remove("ready");
      delete card.dataset.arm;
      wake();
    };
    const gone = () => {
      frame = 0;
      arm = null;
      shown = 0;
      el.classList.remove("on");
      g.clearRect(0, 0, w, h);
    };

    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      if (!arm || !lay) return;
      const dt = Math.min(0.05, Math.max(0, (now - last) / 1000));
      last = now;
      acc += dt;
      if (acc < ARM_STEP) return; // a very fast screen: no need to draw more often than it moves
      if (opened && now - openedAt > STILL_MS && !el.classList.contains("ready")) {
        el.classList.add("ready");
        // The mouse didn't move, so nothing says it's on a button now: look.
        const r = el.getBoundingClientRect();
        const b = mouse.has ? document.elementFromPoint(r.left + mouse.x, r.top + mouse.y)?.closest<HTMLElement>("[data-k]") : null;
        if (b && el.contains(b)) hot = b;
      }
      const idle = opened && now - movedAt > IDLE_MS;
      const L = lay;
      const at = hot ? buttons.findIndex((b) => b.el === hot) : -1;
      const spot = at >= 0 ? L.spots[at] : null;
      const home = { x: -18 * L.scale, y: h + 18 * L.scale };
      let steps = 0;
      while (acc >= ARM_STEP) {
        acc -= ARM_STEP;
        steps++;
        awake += ((idle ? 0 : 1) - awake) * 0.03;
        t += ARM_STEP * awake;
        arm.root.x = home.x + Math.sin(t * 0.5) * 6 * L.scale;
        arm.root.y = home.y;
        if (!opened) {
          arm.step(home.x, home.y, 2.2, t, false);
          continue;
        }
        const x = L.cx + Math.sin(t) * 2 * L.scale;
        const y = L.cy + Math.cos(t * 1.2) * 2 * L.scale;
        // It looks at the button you point at, else at your mouse.
        const b = spot ? buttons[at] : null;
        const lookX = spot && b ? spot.x + (spot.side * b.w) / 4 : mouse.x;
        const lookY = spot ? spot.y : mouse.y;
        const far = Math.hypot(lookX - x, lookY - y);
        const angle = spot || (mouse.has && far > L.ring * 0.5) ? Math.atan2(lookY - y, lookX - x) : arm.angle;
        const lean = spot ? 5 * L.scale : 0;
        arm.step(x + Math.cos(angle) * lean, y + Math.sin(angle) * lean, angle, t, !!spot);
      }
      const gap = steps * ARM_STEP;
      const ease = (rate: number) => 1 - Math.pow(1 - rate, gap * 60);
      shown = Math.max(0, Math.min(1, shown + (opened ? (now - openedAt > 140 ? gap * 4.5 : 0) : -gap * 7)));
      ringX += (arm.x - ringX) * ease(0.2);
      ringY += (arm.y - ringY) * ease(0.2);

      if (veil.current) veil.current.style.opacity = String(shown * 0.74);
      g.clearRect(0, 0, w, h);
      const drift = (i: number) => ({ x: Math.cos(t * 0.9 + i * 1.3) * 1.5 * L.scale, y: Math.sin(t * 1.2 + i * 1.7) * 2 * L.scale });
      buttons.forEach((b, i) => {
        const s = L.spots[i];
        if (!s) return;
        const d = drift(i);
        const v = Math.max(0, Math.min(1, (shown - i * 0.06) / 0.7));
        const isHot = i === at;
        // Swells towards the edge of the picture, never past it.
        const room = s.side < 0 ? s.x - 4 : s.side > 0 ? w - s.x - 4 : w;
        const want = isHot ? Math.min(1.14, Math.max(1, room / Math.max(1, b.w))) : at >= 0 ? 0.96 : 1;
        b.scale += (want - b.scale) * ease(0.2);
        const size = b.scale * (0.6 + 0.4 * v);
        const left = s.side < 0 ? s.x - b.w : s.side > 0 ? s.x : s.x - b.w / 2;
        b.el.style.transformOrigin = s.side < 0 ? "100% 50%" : s.side > 0 ? "0 50%" : "50% 50%";
        b.el.style.transform = `translate(${left + d.x}px, ${s.y - b.h / 2 + d.y + (1 - v) * 10}px) scale(${size})`;
        b.el.style.opacity = String(v * (at < 0 || isHot ? 1 : 0.75));
        b.el.classList.toggle("hot", isHot);
        if (L.names !== "none" && s.side !== 0) drawFan(g, s.x - s.side * 9 * L.scale + d.x, s.y + d.y, 4.5 * L.scale, v, t * (isHot ? 2.4 : 0.4) + i);
      });
      arm.draw(g);
      drawRing(g, ringX, ringY, L.ring * (0.6 + 0.4 * shown), shown, Math.sin(t * 0.7) * 0.15);

      const name = tip.current;
      if (name) {
        const on = L.names === "none" && at >= 0 && shown > 0.5 && !!spot;
        name.classList.toggle("on", on);
        if (on && spot) {
          const b = buttons[at];
          const text = b.el.dataset.name ?? "";
          if (name.textContent !== text) name.textContent = text;
          const mid = spot.x + (spot.side * b.w) / 2;
          const x = spot.side === 0 ? spot.x + b.w / 2 + 5 : Math.max(3, Math.min(w - name.offsetWidth - 3, mid - name.offsetWidth / 2));
          const y = spot.side === 0 ? spot.y - name.offsetHeight / 2 : spot.y + b.h / 2 + 3;
          name.style.transform = `translate(${x}px, ${y}px)`;
        }
      }

      if (!opened && shown === 0 && (Math.hypot(arm.x - home.x, arm.y - home.y) < 14 * L.scale || now - closedAt > 700)) {
        cancelAnimationFrame(frame);
        gone();
      } else if (idle && awake < 0.01) {
        cancelAnimationFrame(frame);
        frame = 0;
      }
    };

    const place = (e: { clientX: number; clientY: number }) => {
      const r = el.getBoundingClientRect();
      mouse.x = e.clientX - r.left;
      mouse.y = e.clientY - r.top;
      mouse.has = true;
    };
    const rest = () => {
      inside = true;
      window.clearTimeout(timer);
      if (opened) wake();
      else timer = window.setTimeout(() => open(false), REST_MS);
    };
    const enter = (e: PointerEvent) => {
      if (e.pointerType === "touch") return;
      place(e);
      rest();
    };
    const move = (e: PointerEvent) => {
      if (!inside) return;
      place(e);
      if (!opened) return;
      // A button that came up under a still mouse doesn't take its click at once: that opens the clip, as you meant.
      if (performance.now() - openedAt > 200 && Math.hypot(mouse.x - restAt.x, mouse.y - restAt.y) > 4) el.classList.add("ready");
      wake();
    };
    const focused = () => card.matches(":focus-visible") || !!card.querySelector(":focus-visible");
    const leave = () => {
      inside = false;
      mouse.has = false;
      window.clearTimeout(timer);
      if (!focused()) close();
    };
    const over = (e: Event) => {
      hot = (e.target as Element).closest<HTMLElement>("[data-k]");
      wake();
    };
    const out = () => {
      hot = null;
      wake();
    };
    const focusIn = (e: FocusEvent) => {
      const b = e.target as HTMLElement;
      if (!b.matches(":focus-visible")) return;
      open(true);
      hot = b.closest<HTMLElement>("[data-k]");
      wake();
    };
    const focusOut = (e: FocusEvent) => {
      if (card.contains(e.relatedTarget as Node | null)) return;
      hot = null;
      if (!inside) close();
    };

    changed.current = () => {
      if (!opened) return;
      measure();
      if (hot && !el.contains(hot)) hot = null;
      wake();
    };
    const resized = new ResizeObserver(() => opened && (el.clientWidth !== w || el.clientHeight !== h) && changed.current());
    resized.observe(el);
    card.addEventListener("pointerenter", enter);
    card.addEventListener("pointermove", move);
    card.addEventListener("pointerleave", leave);
    card.addEventListener("focusin", focusIn);
    card.addEventListener("focusout", focusOut);
    el.addEventListener("pointerover", over);
    el.addEventListener("pointerout", out);
    // It's built the moment its card is first pointed at (or focused): that one already happened.
    if (card.matches(":hover")) {
      place({ clientX: entered.x, clientY: entered.y });
      rest();
    }
    if (focused()) open(true);

    return () => {
      window.clearTimeout(timer);
      cancelAnimationFrame(frame);
      changed.current = () => {};
      resized.disconnect();
      delete card.dataset.arm;
      card.removeEventListener("pointerenter", enter);
      card.removeEventListener("pointermove", move);
      card.removeEventListener("pointerleave", leave);
      card.removeEventListener("focusin", focusIn);
      card.removeEventListener("focusout", focusOut);
      el.removeEventListener("pointerover", over);
      el.removeEventListener("pointerout", out);
    };
  }, []);

  return (
    <div className="arm-menu" ref={box}>
      <div className="arm-veil" ref={veil} />
      <canvas ref={canvas} aria-hidden="true" />
      {actions.map((a) => {
        const more = a.count && a.count > 1 ? ` ${a.count}` : "";
        return (
          <span
            key={a.key}
            className={`arm-btn ${a.danger ? "danger" : ""}`}
            role="button"
            tabIndex={0}
            title=""
            data-k={a.key}
            data-name={a.short ?? a.name}
            aria-label={a.label}
            onKeyDown={press}
            onClick={(e) => {
              e.stopPropagation();
              a.run(e);
            }}
          >
            {a.icon}
            <span className="full">{a.name}</span>
            <span className="short">{a.short ?? a.name}</span>
            {more && <b className="count">{more}</b>}
          </span>
        );
      })}
      <span className="arm-tip" ref={tip} aria-hidden="true" />
    </div>
  );
}
