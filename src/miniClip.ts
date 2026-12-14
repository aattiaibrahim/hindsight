/**
 * A clip's name for small lists. One that Hindsight named by itself is only the game and
 * the time, so it's just the game here (the time goes beside it); a name of its own stays.
 */
export function clipTitle(name: string, folder: string): { title: string; own: boolean } {
  const bare = name.replace(/\.(mp4|mkv|mov|webm|avi|mp3|m4a|wav)$/i, "");
  if (bare.toLowerCase().startsWith(folder.toLowerCase()) && /^[\s\d._-]*([ap]m)?$/i.test(bare.slice(folder.length)))
    return { title: folder, own: false };
  return { title: bare, own: true };
}

/** "just now", "12 min ago", "Today, 3:54 AM", "Yesterday, 11:02 PM", "Dec 4, 3:54 AM" */
export function clipWhen(at: number, now = Date.now()): string {
  const min = Math.round((now - at) / 60000);
  if (min < 1) return "just now";
  if (min < 60) return `${min} min ago`;
  const d = new Date(at);
  const n = new Date(now);
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const days = Math.round((new Date(n.getFullYear(), n.getMonth(), n.getDate()).getTime() - new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()) / 86_400_000);
  if (days === 0) return `Today, ${time}`;
  if (days === 1) return `Yesterday, ${time}`;
  const year = d.getFullYear() === n.getFullYear() ? undefined : "numeric";
  return `${d.toLocaleDateString(undefined, { month: "short", day: "numeric", year })}, ${time}`;
}
