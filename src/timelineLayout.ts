// Where the library's date rail puts things: the year in view gets nearly all of it, with
// its months and days, and every other year is a short band with only its label. (One line
// per day, all in one screen, was a solid bar with a few years of clips.)

/** A day section: its date, and where it starts in the list (px). */
export type Place = { key: string; year: number; month: string; top: number };
/** One year's stretch of the list (top to end) and of the rail (y, h). */
export type Band = { year: number; top: number; end: number; y: number; h: number };
export type Mark = { key: string; y: number; kind: "day" | "month" | "year"; text?: string };

/** A closed year's height, and the least room between two labels and two day lines. */
const SHUT = 24;
const LABEL_GAP = 14;
const LINE_GAP = 2.5;

/** The years in the order the list has them, `open` (an index) spread out. */
export function bandsOf(days: Place[], total: number, height: number, open: number): Band[] {
  const out: Band[] = [];
  for (const d of days) {
    const last = out[out.length - 1];
    if (last?.year === d.year) continue;
    if (last) last.end = d.top;
    // What's above the first day (the page's top) belongs to it.
    out.push({ year: d.year, top: out.length ? d.top : 0, end: total, y: 0, h: 0 });
  }
  // Many years in a short window: thinner bands, so the open one keeps over half.
  const shut = out.length > 1 ? Math.min(SHUT, (height * 0.45) / (out.length - 1)) : 0;
  let y = 0;
  out.forEach((b, i) => {
    b.y = y;
    b.h = i === open ? height - shut * (out.length - 1) : shut;
    y += b.h;
  });
  return out;
}

const bandAt = (bands: Band[], hit: (b: Band) => boolean) => {
  const i = bands.findIndex(hit);
  return i < 0 ? bands.length - 1 : i;
};
/** The year (an index) at a place in the list, or on the rail. */
export const yearAtList = (bands: Band[], pos: number) => bandAt(bands, (b) => pos < b.end);
export const yearAtRail = (bands: Band[], y: number) => bandAt(bands, (b) => y < b.y + b.h);

export function toRail(bands: Band[], pos: number) {
  const b = bands[yearAtList(bands, pos)];
  return b ? b.y + ((pos - b.top) / Math.max(1, b.end - b.top)) * b.h : 0;
}
export function toList(bands: Band[], y: number) {
  const b = bands[yearAtRail(bands, y)];
  return b ? b.top + ((y - b.y) / Math.max(1, b.h)) * (b.end - b.top) : 0;
}

/** The day at a place in the list: the last one starting at or above it. */
export function dayAt<T extends { top: number }>(days: T[], pos: number): T | undefined {
  let a = 0, b = days.length - 1;
  while (a < b) {
    const c = (a + b + 1) >> 1;
    if (days[c].top <= pos) a = c;
    else b = c - 1;
  }
  return days[a];
}

/** The lines and labels: every year, and the open one's months and days where there's room. */
export function marksOf(days: Place[], bands: Band[], open: number): Mark[] {
  const out: Mark[] = [];
  let band = -1, month = "", line = -99, label = -99;
  let named: Mark | null = null; // the last one with a label
  for (const d of days) {
    const newYear = band < 0 || d.year !== bands[band].year;
    if (newYear) band++;
    const newMonth = newYear || d.month !== month;
    month = d.month;
    if (!newYear && band !== open) continue;
    const y = toRail(bands, d.top);
    if (newYear) {
      // A year always has its label: a month just above gives way.
      if (named?.kind === "month" && y - named.y < LABEL_GAP) named.text = undefined;
      out.push((named = { key: `year ${band}`, y, kind: "year", text: String(d.year) }));
      label = y;
    } else if (newMonth) {
      const room = y - label >= LABEL_GAP;
      const m: Mark = { key: d.key, y, kind: "month", text: room ? d.month : undefined };
      out.push(m);
      if (room) {
        named = m;
        label = y;
      }
    } else if (y - line >= LINE_GAP) out.push({ key: d.key, y, kind: "day" });
    else continue;
    line = y;
  }
  return out;
}
