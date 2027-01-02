/** Game folder and file name, without the extension: the same after a clip moves to the NAS or becomes an MP4. */
const tail = (p: string) => p.replace(/\//g, "\\").split("\\").slice(-2).join("\\").toLowerCase().replace(/\.[^.\\]+$/, "");

/** The clips before and after the open one, in the list it was opened from (`list`), skipping
 *  any that are gone. Opened from somewhere else: in `all`, every clip there is. */
export function besideClip(path: string | null, list: string[], all: string[]): [string | null, string | null] {
  if (!path) return [null, null];
  const here = new Set(all);
  const byTail = new Map(all.map((p) => [tail(p), p]));
  const at = (l: string[]) => (l.includes(path) ? l.indexOf(path) : l.findIndex((p) => tail(p) === tail(path)));
  const order = at(list) >= 0 ? list : all;
  const i = at(order);
  if (i < 0) return [null, null];
  const there = (p: string) => (here.has(p) ? p : byTail.get(tail(p)));
  const next = (l: string[]) => l.map(there).find((p) => p && p !== path) ?? null;
  return [next(order.slice(0, i).reverse()), next(order.slice(i + 1))];
}
