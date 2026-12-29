import { useEffect, useRef, useState } from "react";
import { api } from "./api";

/**
 * The start-up animation: the H's bars rise, the rewind arrow slides in, then the name,
 * and it fades into the app (about 2 s; a click skips it). Only when Hindsight starts
 * with its window open (lib.rs take_intro): never when it starts in the tray or is opened
 * from there. Off only when Hindsight's own Animations setting is Off: it's drawn frame by
 * frame, so Windows' "animation effects" switch doesn't hide it.
 */
const LENGTH = 1.9;

const clamp = (p: number, a: number, b: number) => Math.max(0, Math.min(1, (p - a) / (b - a)));
const ease = (x: number) => 1 - Math.pow(1 - x, 3);
const back = (x: number) => 1 + 2.6 * Math.pow(x - 1, 3) + 1.6 * Math.pow(x - 1, 2);

/** The logo at `t` seconds in. */
function Logo({ t }: { t: number }) {
  const b1 = ease(clamp(t, 0, 0.45));
  const b2 = ease(clamp(t, 0.08, 0.53));
  const rw = clamp(t, 0.45, 0.95);
  return (
    <svg width="120" height="120" viewBox="0 0 1024 1024" aria-hidden="true">
      <rect x="32" y="32" width="960" height="960" rx="224" fill="#0d1220" />
      <g transform="translate(512 512) skewX(-12) translate(-512 -512)">
        <rect x="242" y={222 + 60 * (1 - b1)} width="150" height="580" rx="30" fill="#fff" opacity={b1} />
        <rect x="632" y={222 + 60 * (1 - b2)} width="150" height="580" rx="30" fill="#fff" opacity={b2} />
        <path
          transform={`translate(${rw === 0 ? 40 : 40 * (1 - back(rw))} 0)`}
          opacity={Math.min(1, rw * 1.7)}
          d="M 596 408 L 596 616 L 430 512 Z"
          fill="#3f7bff"
          stroke="#3f7bff"
          strokeWidth="24"
          strokeLinejoin="round"
        />
      </g>
    </svg>
  );
}

/** Hindsight's Animations set to Off (remembered from the last run, before settings load). */
function animationsOff() {
  try {
    return JSON.parse(localStorage.getItem("rewind.appearance") ?? "{}").motion === "reduce";
  } catch {
    return false;
  }
}

export function Intro() {
  const [t, setT] = useState<number | null>(null);
  const raf = useRef(0);
  useEffect(() => {
    let alive = true;
    api
      .takeIntro()
      .then((play) => {
        if (!alive || !play || animationsOff()) return;
        // The clock starts at the first frame: a hidden window gets none, so it plays
        // from the start when the window opens (once the library is drawn).
        let start = 0;
        const tick = (now: number) => {
          if (!start) start = now;
          const s = (now - start) / 1000;
          if (s >= LENGTH) return setT(null);
          setT(s);
          raf.current = requestAnimationFrame(tick);
        };
        setT(0);
        raf.current = requestAnimationFrame(tick);
      })
      .catch(() => {});
    return () => {
      alive = false;
      cancelAnimationFrame(raf.current);
    };
  }, []);
  if (t == null) return null;
  const word = ease(clamp(t, 0.75, 1.15));
  const out = clamp(t, 1.5, LENGTH);
  const skip = () => {
    cancelAnimationFrame(raf.current);
    setT(null);
  };
  return (
    <div className="intro" style={{ opacity: 1 - out }} onClick={skip} role="presentation" aria-hidden="true">
      <div className="intro-mark" style={{ transform: `scale(${1 + 0.04 * out})` }}>
        <Logo t={t} />
        <span className="intro-word" style={{ opacity: word, transform: `translateY(${6 * (1 - word)}px)` }}>
          Hindsight
        </span>
      </div>
    </div>
  );
}
