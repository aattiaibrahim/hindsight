import { parseHex, textOn } from "./accent";
import { listen } from "@tauri-apps/api/event";
import { applyCustomTheme, setThemeSafeStart } from "./customTheme";
import { useCallback, useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { blurred, useSpoiler } from "./spoiler";
import { forgetGone, isLeaving, leavesDone, slide, snapshot } from "./activity";
import { api, ClipFile, Settings, Status, UpdateState, NOT_NEEDED, markOnScreen, mediaReady, whenMediaReady, want as wantThumb } from "./api";

export function useUpdate() {
  const [u, setU] = useState<UpdateState | null>(null);
  useEffect(() => {
    api.getUpdateState().then(setU).catch(() => {});
    const un = listen<UpdateState>("update-state", (e) =>
      setU((prev) => ({ ...e.payload, current: prev?.current || e.payload.current })),
    );
    return () => {
      un.then((f) => f());
    };
  }, []);
  return u;
}

export function useStatus() {
  const [status, setStatus] = useState<Status | null>(null);
  useEffect(() => {
    api.getStatus().then(setStatus).catch(() => {});
    const un = listen<Status>("engine-status", (e) => setStatus(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);
  return status;
}

export function useSettings() {
  const [settings, setLocal] = useState<Settings | null>(null);
  const latest = useRef<Settings | null>(null);
  // Saves still on their way: until they're done, an older save's "settings-changed"
  // would put back what was there a keystroke (or a Ctrl +) ago.
  const saving = useRef(0);
  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        if (!latest.current) setLocal((latest.current = s));
      })
      .catch(() => {});
    const un = listen<Settings>("settings-changed", (e) => {
      if (saving.current === 0) setLocal((latest.current = e.payload));
    });
    return () => {
      un.then((f) => f());
    };
  }, []);
  const update = useCallback(async (patch: Partial<Settings>) => {
    // Shown at once, then saved.
    if (latest.current) setLocal((latest.current = { ...latest.current, ...patch }));
    saving.current++;
    try {
      const current = await api.getSettings();
      const next = { ...current, ...patch };
      if (!latest.current) setLocal((latest.current = next));
      await api.setSettings(next);
    } catch (e) {
      // Not saved (a clash of hotkeys, say): show what is.
      api.getSettings().then((s) => setLocal((latest.current = s))).catch(() => {});
      throw e;
    } finally {
      saving.current--;
    }
  }, []);
  return [settings, update] as const;
}

/** Calls `fn` when a setting `pick` reads changes (not for every setting saved). */
export function onSettingsChange(pick: (s: Settings) => unknown, fn: () => void) {
  let seen: string | null = null;
  api
    .getSettings()
    .then((s) => (seen ??= JSON.stringify(pick(s))))
    .catch(() => {});
  return listen<Settings>("settings-changed", (e) => {
    const now = JSON.stringify(pick(e.payload));
    if (now !== seen) {
      seen = now;
      fn();
    }
  });
}

/** The settings the clip list is made from. */
export const clipListSettings = (s: Settings) => [s.clipsDir, s.nasDir, s.linkedFolders, s.externalFiles];

/** The clip list, refreshed when a clip is saved or the clips folder changes. */
export function useClips() {
  const [clips, setClips] = useState<ClipFile[] | null>(null);
  const seen = useRef("");
  const refresh = useCallback(() => {
    api
      .listClips()
      .then(async (list) => {
        // Asked again on every window focus, and mostly nothing changed: a new list would
        // redraw every page that uses it (half a second with thousands of clips).
        const now = JSON.stringify(list);
        if (!isLeaving()) {
          if (now !== seen.current) setClips(list);
          seen.current = now;
          return;
        }
        seen.current = now;
        // Deleted clips: let their cards finish leaving, then slide the rest into place.
        await leavesDone();
        const before = snapshot();
        flushSync(() => setClips(list));
        slide(before);
        forgetGone(list.map((c) => c.path));
      })
      // Couldn't be read just now: what's shown stays, rather than an empty library.
      .catch(() => setClips((was) => was ?? []));
  }, []);
  useEffect(() => {
    refresh();
    const a = listen("clip-saved", refresh);
    const b = onSettingsChange(clipListSettings, refresh);
    const c = listen("clips-changed", refresh);
    window.addEventListener("focus", refresh);
    return () => {
      a.then((f) => f());
      b.then((f) => f());
      c.then((f) => f());
      window.removeEventListener("focus", refresh);
    };
  }, [refresh]);
  return [clips, refresh] as const;
}

/** The MP3s saved from Studio, refreshed like the clip list. Empty while `on` is false. */
export function useAudioSaves(on: boolean) {
  const [list, setList] = useState<ClipFile[]>([]);
  useEffect(() => {
    if (!on) return;
    let alive = true;
    let seen = "";
    const refresh = () =>
      api
        .listAudio()
        .then((l) => {
          // Only a real change redraws the list (it's asked again on every window focus).
          const now = JSON.stringify(l);
          if (alive && now !== seen) {
            seen = now;
            setList(l);
          }
        })
        .catch(() => {});
    refresh();
    const a = listen("clip-saved", refresh);
    const b = onSettingsChange(clipListSettings, refresh);
    const c = listen("clips-changed", refresh);
    window.addEventListener("focus", refresh);
    return () => {
      alive = false;
      a.then((f) => f());
      b.then((f) => f());
      c.then((f) => f());
      window.removeEventListener("focus", refresh);
    };
  }, [on]);
  return on ? list : NO_AUDIO;
}
const NO_AUDIO: ClipFile[] = [];

/**
 * Has this element come near the screen yet? Stays true once it has, so a
 * card loads its thumbnail once and keeps it. `root` is the scrolling box
 * (found by selector) and `margin` how far ahead to start.
 */
/**
 * The list this element scrolls in. Its own, not the first one on the page: every list
 * you open stays loaded, so "the first .lib-page" could be another, hidden list, and
 * cards watching it never counted as near the screen (no thumbnail, no details).
 */
function scroller(el: Element, selector: string) {
  return el.closest(selector) ?? document.querySelector(selector);
}

/** How long an element stays near the screen before it counts: in a fast scroll, cards
 *  that only fly past never ask for a thumbnail or details (each ask is a call to the
 *  app, and hundreds of them at once made fast scrolling stutter). */
const NEAR_SETTLE_MS = 90;

export function useNearView<T extends Element>(rootSelector = ".lib-page", margin = "900px 0px") {
  const ref = useRef<T>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    if (near) return;
    const el = ref.current;
    if (!el) return;
    if (typeof IntersectionObserver === "undefined") return setNear(true);
    let settle = 0;
    const io = new IntersectionObserver(
      (es) => {
        clearTimeout(settle);
        if (es[es.length - 1].isIntersecting) {
          settle = window.setTimeout(() => {
            setNear(true);
            io.disconnect();
          }, NEAR_SETTLE_MS);
        }
      },
      { root: scroller(el, rootSelector), rootMargin: margin },
    );
    io.observe(el);
    return () => {
      clearTimeout(settle);
      io.disconnect();
    };
  }, [near, rootSelector, margin]);
  return [ref, near] as const;
}

/**
 * A clip's thumbnail. One already loaded this session shows on the first frame
 * (going back to the library doesn't blank them all); otherwise it's fetched
 * once `want` is true (cards pass "near the screen").
 */
/**
 * Tell the request queue while this element is really on screen (not just near it),
 * so its thumbnail and details go before the ones it asked for ahead of the scroll.
 */
export function useOnScreen<T extends Element>(ref: React.RefObject<T | null>, keys: string[], rootSelector = ".lib-page") {
  const joined = keys.join("\n");
  useEffect(() => {
    const el = ref.current;
    const list = joined.split("\n");
    if (!el || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver((es) => markOnScreen(list, es.some((e) => e.isIntersecting)), { root: scroller(el, rootSelector) });
    io.observe(el);
    return () => {
      io.disconnect();
      markOnScreen(list, false);
    };
  }, [ref, joined, rootSelector]);
}

/** How long a card waits before asking again for a thumbnail or details that failed. */
export const RETRY_MS = [2500, 8000, 20000];

export function useThumb(path: string, key: string | number = "", want = true) {
  return useThumbStatus(path, key, want).src;
}

/**
 * useThumb, plus whether it's still coming: `loading` while it's wanted and not here
 * yet (cards shimmer), false once it's shown or every try has failed (a clip that
 * can't be read doesn't shimmer forever).
 */
export function useThumbStatus(path: string, key: string | number = "", want = true) {
  const [src, setSrc] = useState<string | null>(() => (path ? api.thumbNow(path, String(key)) : null));
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let alive = true;
    const now = path ? api.thumbNow(path, String(key)) : null;
    setSrc(now);
    setFailed(false);
    if (!path || now || !want) return;
    const k = "t:" + path + String(key);
    wantThumb(k, 1);
    let retry = 0;
    const load = (tries: number) =>
      api
        .thumbnail(path, String(key), true)
        .then((s) => alive && setSrc(s))
        .catch((e) => {
          if (!alive) return;
          // Still on screen but told "not needed" (a mix-up over who wants it): ask again now.
          // Otherwise (a slow drive, a busy NAS) try again a few times, waiting longer each time.
          if (String(e).includes(NOT_NEEDED)) retry = window.setTimeout(() => load(tries), 50);
          else if (tries < RETRY_MS.length) retry = window.setTimeout(() => load(tries + 1), RETRY_MS[tries]);
          else setFailed(true);
        });
    load(0);
    return () => {
      alive = false;
      clearTimeout(retry);
      wantThumb(k, -1); // left the screen: a request still waiting its turn is dropped
    };
  }, [path, key, want]);
  // A clip marked as a spoiler shows a blurred copy until it's clicked; nothing at
  // all until that copy is made, so the real picture never flashes up.
  const { hidden } = useSpoiler(path);
  const [blur, setBlur] = useState<{ of: string; url: string | null } | null>(null);
  useEffect(() => {
    if (!hidden || !src) return;
    let alive = true;
    blurred(src).then((url) => alive && setBlur({ of: src, url }));
    return () => {
      alive = false;
    };
  }, [hidden, src]);
  const shown = hidden ? (blur && blur.of === src ? blur.url : null) : src;
  return { src: shown, loading: !!path && want && !shown && !failed && !(hidden && blur?.of === src) };
}

/** The sharper thumbnail while `want` (a big card on screen, its usual thumbnail
 *  already showing): null until it's made, or if it can't be (the usual one stays). */
export function useSharpThumb(path: string, key: string | number, want: boolean) {
  const [src, setSrc] = useState<string | null>(() => api.sharpNow(path, String(key)));
  useEffect(() => {
    const now = api.sharpNow(path, String(key));
    setSrc(now);
    if (!path || now || !want) return;
    let alive = true;
    const k = "s:" + path + String(key);
    wantThumb(k, 1);
    let retry = 0;
    const load = (again: boolean) =>
      api
        .thumbnailSharp(path, String(key))
        .then((s) => alive && setSrc(s))
        .catch((e) => {
          // Told "not needed" while still wanted: ask again. Anything else: once more, later.
          if (alive && (String(e).includes(NOT_NEEDED) || again)) retry = window.setTimeout(() => load(false), String(e).includes(NOT_NEEDED) ? 50 : 3000);
        });
    load(true);
    return () => {
      alive = false;
      clearTimeout(retry);
      wantThumb(k, -1);
    };
  }, [path, key, want]);
  return src;
}

/** Theme, accent and motion as attributes on <html>, so the CSS can switch
 *  colours instantly (no re-render). Also remembered locally so the next
 *  launch paints in the right theme before settings have loaded. */
/** Asked once: was Shift held as Hindsight started (no custom theme this time)? */
const safeStartAsked: Promise<void> = api
  .safeStart()
  .then(setThemeSafeStart)
  .catch(() => {});

export function useAppearance(settings: Settings | null) {
  useEffect(() => {
    if (!settings) return;
    // "reduce": off. "on": on even when Windows has its animations off. "full": as Windows says.
    const mode = settings.animations || (settings.reduceMotion ? "off" : "system");
    const look = {
      theme: settings.theme ?? "night",
      accent: settings.accent ?? "theme",
      motion: mode === "off" ? "reduce" : mode === "on" ? "on" : "full",
      icons: settings.iconStyle ?? "plain",
    };
    applyAppearance(look);
    try {
      localStorage.setItem("rewind.appearance", JSON.stringify(look));
    } catch {
      /* only a start-up nicety */
    }
  }, [settings?.theme, settings?.accent, settings?.reduceMotion, settings?.animations, settings?.iconStyle]); // eslint-disable-line react-hooks/exhaustive-deps
  // Your custom theme (Settings › Look), unless Hindsight started with Shift held.
  useEffect(() => {
    if (!settings) return;
    let live = true;
    safeStartAsked.then(() => live && applyCustomTheme(!!settings.customCssOn, settings.customCss ?? ""));
    return () => {
      live = false;
    };
  }, [settings?.customCss, settings?.customCssOn]); // eslint-disable-line react-hooks/exhaustive-deps
  // "Follow Windows": Windows' accent, checked again whenever Hindsight comes back to the front.
  useEffect(() => {
    if (settings?.accent !== "system") return;
    const load = () =>
      api
        .systemAccent()
        .then((c) => {
          if (!c) return;
          document.documentElement.style.setProperty("--system-accent", c);
          try {
            localStorage.setItem("rewind.systemAccent", c);
          } catch {
            /* only a start-up nicety */
          }
        })
        .catch(() => {});
    load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [settings?.accent]);
}

export function applyAppearance(look: { theme: string; accent: string; motion: string; icons?: string }) {
  const el = document.documentElement;
  el.dataset.theme = look.theme;
  // A colour of your own is "#rrggbb"; the rest have their colours in App.css.
  const own = parseHex(look.accent);
  el.dataset.accent = own ? "own" : look.accent;
  if (own) {
    el.style.setProperty("--own-accent", own);
    el.style.setProperty("--on-own-accent", textOn(own));
  }
  el.dataset.motion = look.motion;
  el.dataset.icons = look.icons ?? "plain";
}

/** Paint in the last-used theme before anything loads. */
export function applyCachedAppearance() {
  try {
    const v = localStorage.getItem("rewind.appearance");
    // Nothing remembered (the first launch): the default look.
    applyAppearance(v ? JSON.parse(v) : { theme: "night", accent: "theme", motion: "full" });
    const sys = localStorage.getItem("rewind.systemAccent");
    if (sys) document.documentElement.style.setProperty("--system-accent", sys);
  } catch {
    /* first launch or storage unavailable: defaults */
  }
}

/** True once the player's address is known; the component re-renders then. */
export function useMediaReady() {
  const [ready, setReady] = useState(mediaReady);
  useEffect(() => (ready ? undefined : whenMediaReady(() => setReady(true))), [ready]);
  return ready;
}
