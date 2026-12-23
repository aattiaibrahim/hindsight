/** A colour of your own for the accent: "#6cb8ff", "6CB8FF" or (when `short`) "#6bf", as
 *  "#rrggbb"; null if it isn't one. */
export function parseHex(text: string, short = false): string | null {
  const t = text.trim().replace(/^#/, "").toLowerCase();
  if (/^[0-9a-f]{6}$/.test(t)) return `#${t}`;
  return short && /^[0-9a-f]{3}$/.test(t) ? `#${[...t].map((c) => c + c).join("")}` : null;
}

/** Black or white, whichever reads better on `hex` (WCAG contrast). */
export function textOn(hex: string): string {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  const light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return 1.05 / (light + 0.05) > (light + 0.05) / 0.05 ? "#ffffff" : "#000000";
}
