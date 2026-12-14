import type { Upload } from "./api";

/**
 * The link of a clip your Discord status can show: one anyone can open (not Discord's own,
 * which are for its channels and run out) that works for at least another hour. A link that
 * lasts wins over one that runs out; then the newest. The backend checks the same again.
 */
export function statusLink(links: Upload[] | undefined, now = Date.now()): Upload | null {
  const ok = (links ?? []).filter((u) => u.host !== "discord" && u.url.startsWith("https://") && u.url.length <= 512 && (u.expires == null || u.expires > now + 3_600_000));
  const newest = (l: Upload[]) => l.reduce<Upload | null>((a, b) => (!a || b.at >= a.at ? b : a), null);
  return newest(ok.filter((u) => u.expires == null)) ?? newest(ok);
}
