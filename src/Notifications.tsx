import { GameIcon } from "./GameIcon";
import { useEffect, useMemo, useState } from "react";
import type { ClipFile, NasState } from "./api";
import { Activity, ActivityKind, FEED_DAYS, clipActivity, dayHeading, feed, mergeNasLog, nasActivity, noteVersion, updateActivity } from "./activityFeed";
import { useNearView, useThumb } from "./hooks";
import pkg from "../package.json";
import { CHANGELOG, ChangelogEntry, Feature, ON_THE_LIST } from "./changelog";
import { AudioLines, Bookmark, Check, ChevronDown, Keyboard, MonitorSmartphone, Music, Play, Radio, Scissors, Tag, Tv, Volume2, X } from "lucide-react";
import { Place, settingsShowSetting } from "./settingsPages";
import "./Notifications.css";

const FEATURE_ICONS = { tag: Tag, kept: Bookmark, trim: Scissors, live: Radio, intro: Play, keys: Keyboard, tracks: AudioLines, music: Music, screen: MonitorSmartphone, sound: Volume2, stream: Tv };

/** A new feature's card in What's new; its button opens the page (App listens for "hindsight-go"). */
function FeatureCard({ f }: { f: Feature }) {
  const I = FEATURE_ICONS[f.icon] ?? Tag;
  return (
    <div className="feat-card">
      <span className="feat-ic" aria-hidden="true">
        <I size={16} strokeWidth={2} />
      </span>
      <b>{f.title}</b>
      <span className="feat-text">{f.text}</span>
      {f.setting ? (
        <button className="btn small feat-go" onClick={() => settingsShowSetting(f.setting!.place as Place, f.setting!.label)}>
          {f.button ?? "Show me"}
          <small>{f.setting.where}</small>
        </button>
      ) : (
        f.go && (
          <button className="btn small" onClick={() => window.dispatchEvent(new CustomEvent("hindsight-go", { detail: f.go }))}>
            {f.button ?? "Try it"}
          </button>
        )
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

/** The page shows the feed, or What's new (from the update card or an update's line). */
type Group = "all" | "whatsnew";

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
  // The newest things to try: the cards of the latest versions that have any, up to three.
  const tries = all.flatMap((e) => e.features ?? []).slice(0, 3);
  return (
    <div className="wn-list">
      {tries.length > 0 && (
        <section className="wn-try" aria-label="Try these">
          <h3 className="wn-sec">Try these</h3>
          <div className="feat-grid wn-try-grid" style={{ gridTemplateColumns: `repeat(${tries.length}, minmax(0, 1fr))` }}>
            {tries.map((f) => (
              <FeatureCard key={f.title} f={f} />
            ))}
          </div>
        </section>
      )}
      {ON_THE_LIST.length > 0 && (
        <p className="wn-next">
          <span>Coming next:</span> {ON_THE_LIST.join(" · ")}
        </p>
      )}
      <h3 className="wn-sec">Past updates</h3>
      <div className="wn-rows">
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
                {e.items?.length ? (
                  <ul className="wn-items">
                    {e.items.map((it, i) =>
                      it.reallyFixedIn ? (
                        <li key={i} className="didnt-hold">
                          <X size={13} aria-hidden="true" />
                          <s>{it.text}</s>
                          <span className="wn-later">Didn't hold: really fixed in {it.reallyFixedIn}</span>
                        </li>
                      ) : (
                        <li key={i} className="held">
                          <Check size={13} aria-hidden="true" />
                          {it.text}
                        </li>
                      ),
                    )}
                  </ul>
                ) : (
                  <ul>
                    {noteLines(e.notes).map((l, i) => (
                      <li key={i}>{l}</li>
                    ))}
                  </ul>
                )}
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

const NAS_LOG_KEY = "rewind.nasLog";
const VERSIONS_KEY = "rewind.versionsSeen";

/**
 * The feed's history that the app doesn't keep: what the NAS did (the app holds only its
 * last 30 events, and none after a restart) and when each version first ran here. Runs
 * in App, so it's noted while the page is closed too.
 */
export function useActivityLog(nas: NasState | null, version: string) {
  const [nasLog, setNasLog] = useState(() => loadJson<NonNullable<NasState["recent"]>>(NAS_LOG_KEY, []));
  const recent = nas?.recent;
  useEffect(() => {
    if (!recent?.length) return;
    setNasLog((kept) => {
      const next = mergeNasLog(kept, recent);
      // The NAS reports often while copying: saved only when an event was added or dropped.
      if (next.length === kept.length && next.every((e, i) => e.at === kept[i].at && e.text === kept[i].text)) return kept;
      saveJson(NAS_LOG_KEY, next);
      return next;
    });
  }, [recent]);
  const [versions] = useState(() => {
    const kept = loadJson<Record<string, number>>(VERSIONS_KEY, {});
    const next = noteVersion(kept, version);
    if (next !== kept) saveJson(VERSIONS_KEY, next);
    return next;
  });
  return { nasLog, versions };
}

const FEED_ICON: Record<Exclude<ActivityKind, "clips">, IconName> = { "nas-ok": "nas", "nas-info": "nas", "nas-bad": "warn", update: "download" };
const timeOfDay = (ms: number) => new Date(ms).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
/** The last few hours today say how long ago; the rest, the time of day (the day is the heading). */
const when = (ms: number) => (Date.now() - ms < 3 * 3600_000 && new Date(ms).toDateString() === new Date().toDateString() ? ago(ms) : timeOfDay(ms));

/** A saved clip's picture, loaded once the line comes near the screen. */
function FeedThumb({ clip }: { clip: ClipFile }) {
  const [ref, near] = useNearView<HTMLSpanElement>(".notif-page", "300px 0px");
  const src = useThumb(clip.path, clip.modified, near);
  return (
    <span ref={ref} className="feed-thumb" aria-hidden="true">
      {src ? <img src={src} alt="" draggable={false} /> : <Play size={14} />}
    </span>
  );
}

function FeedRow({ a, unread, onOpen, onNews }: { a: Activity; unread: boolean; onOpen: (path: string) => void; onNews: () => void }) {
  const icon = a.kind === "clips" ? <FeedThumb clip={a.clip!} /> : (
    <span className={`feed-icon ${a.kind}`} aria-hidden="true">
      {a.game && a.kind !== "nas-bad" ? <GameIcon name={a.game} size={22} /> : <Icon name={FEED_ICON[a.kind]} size={16} />}
    </span>
  );
  const text = (
    <>
      {icon}
      <span className="feed-text">
        <span className="feed-title">
          {a.kind === "clips" && <GameIcon name={a.game!} size={16} />}
          {a.title}
        </span>
        {a.detail && <small>{a.detail}</small>}
      </span>
      {unread && <span className="feed-new">New</span>}
      <time className="feed-when" dateTime={new Date(a.at).toISOString()} title={fullDate(a.at)}>
        {when(a.at)}
      </time>
    </>
  );
  if (a.kind === "clips")
    return (
      <button className="feed-row link" onClick={() => onOpen(a.clip!.path)} title={a.count === 1 ? "Open this clip" : "Open the newest of these clips"}>
        {text}
      </button>
    );
  if (a.kind === "update")
    return (
      <button className="feed-row link" onClick={onNews} title="See what changed">
        {text}
      </button>
    );
  return <div className={`feed-row ${a.kind}`}>{text}</div>;
}

/** How many lines the feed shows before "Show older". */
const FEED_PAGE = 60;

export function NotificationsPage({
  state,
  whatsNew,
  clips,
  log,
  onOpen,
}: {
  state: ReturnType<typeof useNoticeState>;
  whatsNew: ReturnType<typeof useWhatsNew>;
  clips: ClipFile[] | null;
  log: ReturnType<typeof useActivityLog>;
  onOpen: (path: string) => void;
}) {
  const [group, setGroup] = useState<Group>("all");
  const { shown, hiddenCount, hide, hideAll, showHidden, seen } = state;
  // Newest first, so the timestamps read top to bottom.
  const byTime = [...shown].sort((a, b) => (seen[b.id] ?? 0) - (seen[a.id] ?? 0));
  // Ticks the "5 min ago"s along while the page is open.
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(t);
  }, []);
  // What's new since the version whose notes you last read.
  const [newsHidden, setNewsHidden] = useState<string>(() => loadJson(NEWS_KEY, ""));
  const needsYou = group === "whatsnew" ? [] : byTime;
  const unread = CHANGELOG.filter((e) => compareVersions(e.version, whatsNew.version) <= 0 && unreadVersion(e.version, newsHidden, whatsNew.version));
  const unreadCount = unread.length;
  // The newest unread update, for the card on top.
  const latestNews = unread.reduce<(typeof unread)[number] | undefined>((a, e) => (!a || compareVersions(e.version, a.version) > 0 ? e : a), undefined);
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

  const all = useMemo(() => {
    const titleOf = (v: string) => {
      const e = CHANGELOG.find((x) => x.version === v);
      return e ? entryTitle(e) : undefined;
    };
    return feed(clipActivity(clips ?? [], now), nasActivity(log.nasLog, [...new Set((clips ?? []).map((c) => c.folder))]), updateActivity(log.versions, titleOf));
  }, [clips, log, now]);
  const lines = group === "whatsnew" ? [] : all;
  const [count, setCount] = useState(FEED_PAGE);
  useEffect(() => setCount(FEED_PAGE), [group]);
  // A day heading over each day's lines.
  const days: { heading: string; items: Activity[] }[] = [];
  for (const a of lines.slice(0, count)) {
    const h = dayHeading(a.at, now);
    if (days[days.length - 1]?.heading !== h) days.push({ heading: h, items: [] });
    days[days.length - 1].items.push(a);
  }
  return (
    <div className={`page notif-page ${group === "whatsnew" ? "wn-page" : ""}`}>
      <div className="notif-top">
        {group === "whatsnew" ? (
          <>
            <button className="notif-back" onClick={() => setGroup("all")} aria-label="Back to Notifications" title="Back to Notifications">
              <Icon name="chevron" size={18} className="notif-back-chev" />
            </button>
            <h1>What's new</h1>
          </>
        ) : (
          <h1>Notifications</h1>
        )}
        <span style={{ flex: 1 }} />
        {group !== "whatsnew" && hiddenCount > 0 && (
          <button className="btn small" onClick={showHidden} title="Show hidden notices again">
            Show {hiddenCount} hidden
          </button>
        )}
      </div>
      {group === "whatsnew" && <WhatsNewList version={whatsNew.version} readUpTo={readUpTo ?? newsHidden} />}
      {group !== "whatsnew" && unreadCount > 0 && latestNews && (
        <button className="news-card" onClick={() => setGroup("whatsnew")}>
          <span className="news-card-icon" aria-hidden="true">
            <Icon name="download" size={16} />
          </span>
          <span className="news-card-text">
            <strong>
              Hindsight {latestNews.version} · {entryTitle(latestNews)}
            </strong>
            <small>
              See what's new{unreadCount > 1 ? `, with ${unreadCount - 1} more update${unreadCount > 2 ? "s" : ""} since you last looked` : ""} →
            </small>
          </span>
        </button>
      )}
      {group !== "whatsnew" && !(unreadCount > 0 && latestNews) && (
        // Always a way in, also once everything is read.
        <button className="news-card quiet" onClick={() => setGroup("whatsnew")}>
          <span className="news-card-icon" aria-hidden="true">
            <Icon name="download" size={16} />
          </span>
          <span className="news-card-text">
            <strong>What's new</strong>
            <small>Things to try, what's on the list, and every past update →</small>
          </span>
        </button>
      )}
      {needsYou.length > 0 && (
        <section className="needs-you" aria-label="Needs you">
          <div className="feed-day">
            Needs you
            {needsYou.length > 1 && (
              <button className="feed-day-btn" onClick={hideAll}>
                Hide all
              </button>
            )}
          </div>
          {needsYou.map((n) => (
            <div key={n.id} className={`notif-row ${n.tone ?? "info"}`}>
              <KindIcon kind={n.kind} />
              <div className="notif-text">
                <strong>{n.title}</strong>
                {n.detail && <small>{n.detail}</small>}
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
        </section>
      )}
      {group !== "whatsnew" &&
        (days.length === 0 ? (
          needsYou.length === 0 && (
            <div className="notif-empty">
              <strong>Nothing in the last {FEED_DAYS} days</strong>
              <span className="muted">Saved clips, NAS copies and updates show up here.</span>
            </div>
          )
        ) : (
          <div className="feed">
            {days.map((d) => (
              <section key={d.heading} aria-label={d.heading}>
                <div className="feed-day">{d.heading}</div>
                {d.items.map((a) => (
                  <FeedRow
                    key={a.id}
                    a={a}
                    unread={a.kind === "update" && !!a.version && unreadVersion(a.version, newsHidden, whatsNew.version)}
                    onOpen={onOpen}
                    onNews={() => setGroup("whatsnew")}
                  />
                ))}
              </section>
            ))}
            {lines.length > count && (
              <button className="btn small feed-older" onClick={() => setCount((n) => n + FEED_PAGE * 2)}>
                Show older
              </button>
            )}
          </div>
        ))}
      {group !== "whatsnew" && (
        <button className="feed-notes" onClick={() => setGroup("whatsnew")}>
          All release notes
        </button>
      )}
    </div>
  );
}
