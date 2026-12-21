/** Which blocks of the clip list are built: those near the screen. */

/** Built this close to the screen, in px. */
export const NEAR = 1400;
/** Built ones stay until they're this much further away. Building or dropping a block can
 *  move the page a few pixels; with one limit for both, that could undo the change, over
 *  and over, until the page gave up. */
export const KEEP = 300;

export type Block = { top: number; h: number };
export type Range = readonly [number, number];

function within(layout: Block[], from: number, to: number): Range {
  let a = layout.findIndex((l) => l.top + l.h >= from);
  if (a < 0) a = Math.max(0, layout.length - 1);
  let b = a;
  while (b + 1 < layout.length && layout[b + 1].top <= to) b++;
  return [a, b];
}

/** The blocks to have built with the screen `y` px down the list. `was` itself if nothing changes. */
export function blockRange(layout: Block[], y: number, viewH: number, was: Range, keepBy = KEEP): Range {
  const need = within(layout, y - NEAR, y + viewH + NEAR);
  const keep = within(layout, y - NEAR - keepBy, y + viewH + NEAR + keepBy);
  const from = Math.min(need[0], Math.max(was[0], keep[0]));
  const to = Math.max(need[1], Math.min(was[1], keep[1]));
  return was[0] === from && was[1] === to ? was : [from, to];
}
