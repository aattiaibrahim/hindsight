import { useEffect, useState } from "react";
import pkg from "../package.json";
import { CHANGELOG, ChangelogEntry, Feature } from "./changelog";
import { Bookmark, ChevronDown, Keyboard, Play, Radio, Scissors, Tag } from "lucide-react";
import "./Notifications.css";

const FEATURE_ICONS = { tag: Tag, kept: Bookmark, trim: Scissors, live: Radio, intro: Play, keys: Keyboard };

/** A new feature's card in What's new; its button opens the page (App listens for "hindsight-go"). */
function FeatureCard({ f }: { f: Feature }) {
  const I = FEATURE_ICONS[f.icon] ?? Tag;
  return (
    <div className="feat-card">
      <span className="feat-ic" style={{ background: f.color }} aria-hidden="true">
        <I size={16} strokeWidth={2} />
      </span>
      <b>{f.title}</b>
      <span className="feat-text">{f.text}</span>
      {f.go && (
        <button className="btn small" onClick={() => window.dispatchEvent(new CustomEvent("hindsight-go", { detail: f.go }))}>
          {f.button ?? "Try it"}
        </button>
      )}
    </div>
  );
}
import { Icon, IconName } from "./icons";

export type NoticeKind = "update" | "folders" | "damaged" | "dupes" | "sort" | "nas" | "blocked";

export type Notice = {
  /** Stable while the notice says the same thing; hiding it hides this id. */
  id: string;
  kind: NoticeKind;
  title: string;
  detail?: string;
  tone?: "info" | "warn" | "good";
  actions?: { label: string; run: () => void; primary?: boolean }[];
};

const KEY = "rewind.noticesHidden";
/** When each notice first said what it says now (id -> ms). */
const SEEN_KEY = "rewind.noticesSeen";
/** The version whose "What's new" you closed. */
const NEWS_KEY = "rewind.whatsNewHidden";

function loadJson<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}
function saveJson(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* only remembered for this session */
  }
}

/** "just now", "5 min ago", "3 h ago", "yesterday", then the date. */
export function ago(ms: number, now = Date.now()) {
  const s = Math.max(0, (now - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  const d = new Date(ms);
  const y = new Date(now);
  y.setDate(y.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return "yesterday";
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", ...(d.getFullYear() !== new Date(now).getFullYear() ? { year: "numeric" } : {}) });
}
const fullDate = (ms: number) => new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

function loadHidden(): string[] {
  try {
    return JSON.parse(localStorage.getItem(KEY) || "[]");
  } catch {
    return [];
  }
}

function saveHidden(ids: string[]) {
  try {
    if (ids.length) localStorage.setItem(KEY, JSON.stringify(ids));
    else localStorage.removeItem(KEY);
  } catch {
    /* only remembered for this session */
  }
}

/** Which notices are hidden (remembered until a notice changes what it says). */
export function useNoticeState(notices: Notice[]) {
  const [hidden, setHidden] = useState<string[]>(loadHidden);
  // When each notice appeared (or last changed what it says), kept across restarts.
  const [seen, setSeen] = useState<Record<string, number>>(() => loadJson(SEEN_KEY, {}));
  const ids = notices.map((n) => n.id).join("\n");
  useEffect(() => {
    setSeen((old) => {
      const now = Date.now();
      const next: Record<string, number> = {};
      for (const n of notices) next[n.id] = old[n.id] ?? now;
      const same = Object.keys(next).length === Object.keys(old).length && Object.keys(next).every((k) => old[k] === next[k]);
      if (same) return old;
      saveJson(SEEN_KEY, next);
      return next;
    });
  }, [ids]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = notices.filter((n) => !hidden.includes(n.id));
  const set = (ids: string[]) => {
    // Forget ids no notice uses any more, so the list doesn't grow forever.
    const next = ids.filter((h) => notices.some((n) => n.id === h));
    setHidden(next);
    saveHidden(next);
  };
  return {
    seen,
    shown,
    hiddenCount: notices.length - shown.length,
    hide: (id: string) => set([...hidden, id]),
    hideAll: () => set(notices.map((n) => n.id)),
    showHidden: () => set([]),
  };
}

type Group = "all" | "library" | "nas" | "updates" | "whatsnew";
const GROUP_OF: Record<NoticeKind, Group> = { update: "updates", folders: "library", damaged: "library", dupes: "library", sort: "library", nas: "nas", blocked: "library" };
const GROUPS: [Group, string][] = [
  ["all", "All"],
  ["library", "Library"],
  ["nas", "NAS"],
  ["updates", "Updates"],
  ["whatsnew", "What's new"],
];

/** A version's notes, a line per sentence. */
const noteLines = (notes: string) =>
  notes
    .split(/(?<=[.!?])\s+(?=[A-Z"“])|\r?\n+/)
    .map((l) => l.replace(/^[-*•]\s*/, "").trim())
    .filter(Boolean);
/** A version's line in What's new: its title, else its first sentence. */
export function entryTitle(e: ChangelogEntry) {
  if (e.title) return e.title;
  const first = noteLines(e.notes)[0] ?? "";
  return first.length > 110 ? `${first.slice(0, 107).trimEnd()}…` : first;
}
/** Not read yet: newer than the version whose notes you last read (none read: this one). */
export const unreadVersion = (v: string, readUpTo: string, current: string) => (readUpTo ? compareVersions(v, readUpTo) > 0 : v === current);
const TAG_LABEL = { new: "New", improved: "Improved", fixed: "Fixed" } as const;

/** What's new: every version on a line, newest first, the unread ones marked; a click
 *  opens its notes. */
function WhatsNewList({ version, readUpTo }: { version: string; readUpTo: string }) {
  const all = CHANGELOG.filter((e) => compareVersions(e.version, version) <= 0).sort((a, b) => compareVersions(b.version, a.version));
  const [count, setCount] = useState(25);
  const [open, setOpen] = useState<string | null>(null);
  return (
    <div className="wn-list">
      {all.slice(0, count).map((e) => {
        const unread = unreadVersion(e.version, readUpTo, version);
        const isOpen = open === e.version;
        return (
          <div key={e.version} className={`wn-row ${unread ? "unread" : ""} ${isOpen ? "open" : ""}`}>
            <button className="wn-line" aria-expanded={isOpen} onClick={() => setOpen(isOpen ? null : e.version)}>
              <span className="wn-v">
                {unread && <span className="wn-dot" aria-label="New to you" />}
                {e.version}
              </span>
              {e.tag ? <span className={`wn-tag ${e.tag}`}>{TAG_LABEL[e.tag]}</span> : <span />}
              <span className="wn-title">{entryTitle(e)}</span>
              {e.date ? (
                <time className="wn-when" dateTime={e.date} title={fullDate(Date.parse(e.date))}>
                  {ago(Date.parse(e.date))}
                </time>
              ) : (
                <span />
              )}
              <ChevronDown size={15} className="wn-chev" aria-hidden="true" />
            </button>
            {isOpen && (
              <div className="wn-more">
                {!!e.features?.length && (
                  <div className="feat-grid">
                    {e.features.map((f) => (
                      <FeatureCard key={f.title} f={f} />
                    ))}
                  </div>
                )}
                <ul>
                  {noteLines(e.notes).map((l, i) => (
                    <li key={i}>{l}</li>
                  ))}
                </ul>
              </div>
            )}
          </div>
        );
      })}
      {all.length > count && (
        <button className="btn small wn-older" onClick={() => setCount((n) => n + 50)}>
          Show older versions
        </button>
      )}
    </div>
  );
}

const KIND_ICON: Record<NoticeKind, IconName> = { update: "download", folders: "folders", damaged: "damaged", dupes: "copy", sort: "cleanup", nas: "nas", blocked: "warn" };

function KindIcon({ kind }: { kind: NoticeKind }) {
  return (
    <span className={`notif-icon ${kind}`} aria-hidden="true">
      <Icon name={KIND_ICON[kind]} size={18} />
    </span>
  );
}

/**
 * Notifications, as a page of their own (there can be a lot of them). One row
 * per notice with its action and an × to hide it; filters along the top.
 */
/** -1, 0 or 1, like "0.1.9" against "0.1.10" (numbers, not text). */
export function compareVersions(a: string, b: string) {
  const x = a.split(".").map(Number), y = b.split(".").map(Number);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] || 0) - (y[i] || 0);
    if (d) return d < 0 ? -1 : 1;
  }
  return 0;
}

/** At most this many versions in "What's new", after skipping several updates. */
const NEWS_MAX = 6;

/**
 * What's new to show, newest first: from the changelog built into the app (no
 * internet), every version after the one whose notes you closed, up to the one you
 * have. Never closed any (a new install): only this version.
 */
export function newsSince(hidden: string, version = pkg.version, log: ChangelogEntry[] = CHANGELOG): ChangelogEntry[] {
  return log
    .filter((e) => compareVersions(e.version, version) <= 0 && (hidden ? compareVersions(e.version, hidden) > 0 : e.version === version))
    .sort((a, b) => compareVersions(b.version, a.version))
    .slice(0, NEWS_MAX);
}

/** The app's What's new (kept for App's prop; there's nothing to load any more). */
export function useWhatsNew() {
  return { version: pkg.version };
}

export function NotificationsPage({ state, whatsNew }: { state: ReturnType<typeof useNoticeState>; whatsNew: ReturnType<typeof useWhatsNew> }) {
  const [group, setGroup] = useState<Group>("all");
  const { shown, hiddenCount, hide, hideAll, showHidden, seen } = state;
  // Newest first, so the timestamps read top to bottom.
  const byTime = [...shown].sort((a, b) => (seen[b.id] ?? 0) - (seen[a.id] ?? 0));
  // Ticks the "5 min ago"s along while the page is open.
  const [, tick] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => tick((n) => n + 1), 60_000);
    return () => window.clearInterval(t);
  }, []);
  // What's new since the version whose notes you closed (several, after skipping
  // updates), until you close them.
  const [newsHidden, setNewsHidden] = useState<string>(() => loadJson(NEWS_KEY, ""));
  const news = newsSince(newsHidden, whatsNew.version);
  const showNews = news.length > 0 && (group === "all" || group === "updates");
  const list = group === "whatsnew" ? [] : byTime.filter((n) => group === "all" || GROUP_OF[n.kind] === group);
  const unreadCount = CHANGELOG.filter((e) => compareVersions(e.version, whatsNew.version) <= 0 && unreadVersion(e.version, newsHidden, whatsNew.version)).length;
  const count = (g: Group) => (g === "whatsnew" ? unreadCount : shown.filter((n) => g === "all" || GROUP_OF[n.kind] === g).length);
  const readNews = () => {
    setNewsHidden(whatsNew.version);
    saveJson(NEWS_KEY, whatsNew.version);
  };
  // Opening What's new reads it; the versions that were new stay marked while it's open.
  const [readUpTo, setReadUpTo] = useState<string | null>(null);
  useEffect(() => {
    if (group !== "whatsnew") return setReadUpTo(null);
    setReadUpTo(newsHidden);
    readNews();
  }, [group]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="page notif-page">
      <div className="notif-top">
        <h1>Notifications</h1>
        <div className="notif-filters" role="tablist" aria-label="Show">
          {GROUPS.map(([g, label]) => (
            <button key={g} role="tab" aria-selected={group === g} className={`chip ${group === g ? "on" : ""}`} onClick={() => setGroup(g)}>
              {label} <span className="chip-n">{count(g)}</span>
            </button>
          ))}
        </div>
        <span style={{ flex: 1 }} />
        {hiddenCount > 0 && (
          <button className="btn small" onClick={showHidden} title="Show hidden notices again">
            Show {hiddenCount} hidden
          </button>
        )}
        {shown.length > 0 && (
          <button className="btn small" onClick={hideAll}>
            Hide all
          </button>
        )}
      </div>
      {showNews && (
        <div className="notif-news">
          <KindIcon kind="update" />
          <div className="notif-text">
            <strong>{news.length === 1 ? `Updated to ${news[0].version}` : `${news.length} updates since ${newsHidden}`}</strong>
            <small>
              {news
                .slice(0, 2)
                .map((e) => entryTitle(e))
                .join(" · ")}
              {news.length > 2 ? " · …" : ""}
            </small>
          </div>
          <div className="notif-actions">
            <button className="btn small primary" onClick={() => setGroup("whatsnew")}>
              See what's new
            </button>
          </div>
          <button className="notif-x" onClick={readNews} title="Hide until the next version" aria-label="Hide what's new">
            <Icon name="close" size={16} />
          </button>
        </div>
      )}
      {group === "whatsnew" && <WhatsNewList version={whatsNew.version} readUpTo={readUpTo ?? newsHidden} />}
      {group === "whatsnew" ? null : list.length === 0 && !showNews ? (
        <div className="notif-empty">
          <strong>You're all caught up</strong>
          <span className="muted">New things to look at show up here.</span>
        </div>
      ) : list.length > 0 ? (
        <div className="notif-list">
          {list.map((n) => (
            <div key={n.id} className={`notif-row ${n.tone ?? "info"}`}>
              <KindIcon kind={n.kind} />
              <div className="notif-text">
                <strong>{n.title}</strong>
                {n.detail && <small>{n.detail}</small>}
                {seen[n.id] && (
                  <time className="notif-time" dateTime={new Date(seen[n.id]).toISOString()} title={fullDate(seen[n.id])}>
                    {ago(seen[n.id])}
                  </time>
                )}
              </div>
              <div className="notif-actions">
                {n.actions?.map((a) => (
                  <button key={a.label} className={`btn small ${a.primary ? "primary" : ""}`} onClick={a.run}>
                    {a.label}
                  </button>
                ))}
              </div>
              <button className="notif-x" onClick={() => hide(n.id)} title="Hide this until it changes" aria-label={`Hide “${n.title}”`}>
                <Icon name="close" size={16} />
              </button>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}
