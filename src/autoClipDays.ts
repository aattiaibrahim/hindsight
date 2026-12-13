const DAY = 86_400_000;

/** How long an auto clip has left ("deleted in 3 days"), or null when they're never deleted. */
export function daysLeft(savedMs: number, days: number, now: number): string | null {
  if (!days) return null;
  const left = Math.ceil((savedMs + days * DAY - now) / DAY);
  if (left <= 0) return "deleted soon";
  return left === 1 ? "deleted in a day" : `deleted in ${left} days`;
}
