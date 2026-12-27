/** Kills and deaths too close together for an icon each, for the timeline: one icon for them,
 * on the first. `list` is in order. The next icon is always further off than that (6% of the
 * clip), so icons never overlap. */
export function fightsOf<T extends { at: number }>(list: T[], duration: number): T[][] {
  const out: T[][] = [];
  for (const m of list) {
    const last = out[out.length - 1];
    if (last && m.at - last[0].at <= duration * 0.06) last.push(m);
    else out.push([m]);
  }
  return out;
}
