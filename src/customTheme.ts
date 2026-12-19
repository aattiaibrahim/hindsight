/**
 * Settings › Look › Custom theme: your own CSS, laid over Hindsight's look. Made by hand
 * or by an AI ("Copy prompt for AI" says what each colour name paints). Only CSS: an
 * @import or a url() to anywhere but the theme itself is left out (the page's rules block
 * the web anyway). Holding Shift while Hindsight starts opens it without the theme.
 */

const ID = "hindsight-custom-theme";
/** Themes are small: anything bigger is very likely not a theme. */
export const MAX_THEME_BYTES = 200_000;

let safeStart = false;
/** Started with Shift held: the custom theme stays off until the next start. */
export const setThemeSafeStart = (on: boolean) => {
  safeStart = on;
};
export const themeSafeStart = () => safeStart;

/** The CSS as used: no @import, no url() other than data: (pictures in the theme itself),
 *  and :root made to outrank Hindsight's themes and accents (set on :root[data-theme=…]),
 *  so a theme's colours win without it having to know that. */
export function cleanThemeCss(css: string): string {
  return css
    .slice(0, MAX_THEME_BYTES)
    .replace(/@import[^;]*;?/gi, "/* @import left out */")
    .replace(/url\(\s*(?!["']?\s*data:)[^)]*\)/gi, "none")
    .replace(/:root(?![\w-])/g, ":root:root[data-theme]");
}

/** On: the theme's CSS over Hindsight's own. Off (or empty, or a Shift start): none. */
export function applyCustomTheme(on: boolean, css: string) {
  let el = document.getElementById(ID) as HTMLStyleElement | null;
  if (!on || !css.trim() || safeStart) {
    el?.remove();
    return;
  }
  if (!el) {
    el = document.createElement("style");
    el.id = ID;
    // Last in <head>, so it wins over Hindsight's own styles.
    document.head.appendChild(el);
  }
  const clean = cleanThemeCss(css);
  if (el.textContent !== clean) el.textContent = clean;
}

/** Hindsight's colour and shape names, and what each one paints. */
const NAMES: [string, string][] = [
  ["--bg", "the window's background"],
  ["--panel", "side panels and the timeline's background"],
  ["--raised", "cards, menus and boxes that sit on the background"],
  ["--card", "a clip card's background"],
  ["--stage", "behind the video in the Studio"],
  ["--frame", "the outer frame around the app"],
  ["--float", "pop-up menus and tooltips"],
  ["--float-line", "the edge of pop-up menus"],
  ["--line", "thin dividing lines"],
  ["--line-2", "slightly stronger lines and chip edges"],
  ["--border", "the edges of cards and boxes"],
  ["--border-soft", "faint edges"],
  ["--track", "slider and progress-bar tracks"],
  ["--scroll", "scroll bars"],
  ["--text", "main text"],
  ["--text-2", "secondary text"],
  ["--muted", "hints, times and labels"],
  ["--dim", "the faintest text"],
  ["--accent", "the highlight colour: selected things, progress, links"],
  ["--on-accent", "text on top of the highlight colour"],
  ["--primary", "main buttons (like Save clip)"],
  ["--on-primary", "text on main buttons"],
  ["--primary-hover", "main buttons under the mouse"],
  ["--playhead", "the timeline's playhead"],
  ["--danger", "warnings and delete text"],
  ["--danger-strong", "delete buttons"],
  ["--rec", "the recording dot"],
  ["--shadow", "shadows under menus and cards"],
  ["--radius", "how round corners are (for example 10px)"],
  ["--display", "the font for everything (a font installed on Windows)"],
  ["--mono", "the font for times and numbers"],
];

/** What to paste into an AI, with your idea after it, to get a theme back. */
export function themePrompt(): string {
  const cs = getComputedStyle(document.documentElement);
  const lines = NAMES.map(([n, what]) => `  ${n}: ${cs.getPropertyValue(n).trim() || "(not set)"};  /* ${what} */`);
  return [
    "Make a custom theme for Hindsight, a Windows app for game clips. Reply with CSS only, nothing else.",
    "",
    "How Hindsight's look works: every colour, the corner roundness and the fonts come from these CSS variables. Here they are with today's values and what each one paints:",
    "",
    ":root {",
    ...lines,
    "}",
    "",
    "Rules:",
    "- Change the look by setting these variables inside :root { … }. Set the ones the idea needs; leave the rest out.",
    "- Keep text easy to read: --text, --text-2 and --muted must contrast well with --bg, --panel, --raised and --card, and --on-accent with --accent.",
    "- Fonts must be ones already installed on Windows (no web fonts). No @import and no url() to the web: they're removed.",
    "- Only add rules for specific parts if the idea really needs it, and keep them few.",
    "",
    "The theme I'd like: ",
  ].join("\n");
}
