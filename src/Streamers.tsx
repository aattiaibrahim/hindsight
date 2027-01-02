/** Streamers in your Valorant matches (streamers.rs): the setup in Settings → Streamers,
 *  the "In this match" panel in the editor, and the badge on clip cards. */
import { openUrl } from "@tauri-apps/plugin-opener";
import { SettingLabel } from "./SettingLabel";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, ClipFile, errText, LobbyPlayer, MatchMoment, Settings, StreamerHit, StreamersFound } from "./api";
import { clipSpan, joinFound } from "./clipTime";
import { goldCurve } from "./goldCurve";
import { Icon } from "./icons";
import { Select } from "./Select";

type Toggle = (p: { label: string; checked: boolean; onChange: (v: boolean) => void }) => React.ReactElement;

/** A ✓ when a setup step is done, else an empty dashed circle. */
function SetupMark({ done }: { done: boolean }) {
  return (
    <span className={`setup-mark${done ? " done" : ""}`} aria-label={done ? "Done" : "Not set up yet"} role="img">
      {done && <Icon name="check" size={11} />}
    </span>
  );
}

/** League of Legends regions, by op.gg's codes. */
const LEAGUE_REGIONS: [string, string][] = [
  ["na", "North America"],
  ["euw", "Europe West"],
  ["eune", "Europe Nordic & East"],
  ["kr", "Korea"],
  ["jp", "Japan"],
  ["br", "Brazil"],
  ["lan", "Latin America North"],
  ["las", "Latin America South"],
  ["oce", "Oceania"],
  ["tr", "Türkiye"],
  ["ru", "Russia"],
  ["me", "Middle East"],
  ["sg", "Southeast Asia"],
  ["tw", "Taiwan"],
  ["vn", "Vietnam"],
];

/** A Valorant clip (its game folder): its match comes from HenrikDev. */
export const isValorant = (c: ClipFile | undefined | null) => !!c && c.folder.toLowerCase().replace(/[^a-z]/g, "") === "valorant";
/** A Rainbow Six Siege clip ("Tom Clancy's Rainbow Six Siege", "Rainbow Six Siege", "R6"…):
 *  its match comes from Siege's replays on this PC. */
export const isSiege = (c: ClipFile | undefined | null) => {
  const k = c ? c.folder.toLowerCase().replace(/[^a-z0-9]/g, "") : "";
  return k.includes("rainbowsix") || k === "r6" || k === "r6s" || k === "r6siege";
};

/** A League of Legends clip: its game comes from what Hindsight noted while League ran. */
export const isLeague = (c: ClipFile | undefined | null) => {
  const k = c ? c.folder.toLowerCase().replace(/[^a-z0-9]/g, "") : "";
  return k === "leagueoflegends" || k === "lol";
};

export const isCs2 = (c: ClipFile | undefined | null) => {
  const k = c ? c.folder.toLowerCase().replace(/[^a-z0-9]/g, "") : "";
  return k.startsWith("counterstrike") || k === "cs2";
};

export const isTft = (c: ClipFile | undefined | null) => {
  const k = c ? c.folder.toLowerCase().replace(/[^a-z]/g, "") : "";
  return k === "teamfighttactics" || k === "tft";
};

/** A Deadlock clip: its match comes from deadlock-api.com, if that's on. */
const isDeadlock = (c: ClipFile | undefined | null) => c?.folder.toLowerCase() === "deadlock";

/** The lobby by team: yours first (you, then streamers, then the rest), or one list when
 *  you aren't in it (a replay recorded by someone else) or there are no teams (Deathmatch). */
export function lobbyGroups(f: StreamersFound): [string, LobbyPlayer[], "ally" | "enemy" | "all"][] {
  const live = new Set(f.streamers.filter((s) => s.how !== "unlikely").map((s) => s.player));
  const order = (xs: LobbyPlayer[]) => [...xs].sort((a, b) => Number(b.me) - Number(a.me) || Number(live.has(b.player)) - Number(live.has(a.player)));
  if (!f.lobby.some((l) => l.me) || !f.lobby.some((l) => l.ally)) return f.lobby.length ? [["Players", order(f.lobby), "all"]] : [];
  return (
    [
      ["Your team", order(f.lobby.filter((l) => l.ally)), "ally"],
      ["Enemy team", order(f.lobby.filter((l) => !l.ally)), "enemy"],
    ] as [string, LobbyPlayer[], "ally" | "enemy"][]
  ).filter(([, xs]) => xs.length);
}

const thousands = (n: number) => `${(n / 1000).toFixed(1)}k`;

/** The leaderboard's number columns, shown only when someone in the lobby has that number. */
type LobbyCol = { key: string; label: string; title: string; get: (l: LobbyPlayer) => string | null };
const LOBBY_COLS: LobbyCol[] = [
  { key: "kda", label: "K/D/A", title: "Kills / deaths / assists", get: (l) => (l.kda ? l.kda.join("/") : null) },
  { key: "kd", label: "K/D", title: "Kills / deaths over the whole match", get: (l) => (l.kd ? l.kd.join("/") : null) },
  { key: "acs", label: "ACS", title: "Average combat score per round", get: (l) => (l.acs != null ? String(l.acs) : null) },
  { key: "hs", label: "HS%", title: "Share of hits that were headshots", get: (l) => (l.hs != null && !l.kd ? `${l.hs}%` : null) },
  { key: "cs", label: "CS", title: "Minions and monsters killed", get: (l) => (l.cs != null ? String(l.cs) : null) },
  { key: "souls", label: "Souls", title: "Souls at the end of the match", get: (l) => (l.souls != null ? thousands(l.souls) : null) },
];
export const lobbyCols = (ls: LobbyPlayer[]) => LOBBY_COLS.filter((c) => ls.some((l) => c.get(l) !== null));
/** How a player did, for the bar under their name: ACS or souls where known, else kills and assists. */
const barOf = (l: LobbyPlayer) => l.acs ?? l.souls ?? (l.kda ? l.kda[0] * 2 + l.kda[2] : l.kd ? l.kd[0] : 0);

/** A player's stats page: Valorant's on tracker.gg by Riot ID (Name#TAG), Siege's on R6
 *  Tracker by Ubisoft name, League's on op.gg by region and Riot ID. */
export function trackerUrl(l: { name: string; tag: string }, siege: boolean, leagueRegion = "") {
  const name = encodeURIComponent(l.name.trim());
  if (leagueRegion) return `https://op.gg/lol/summoners/${leagueRegion}/${name}-${encodeURIComponent(l.tag.trim())}`;
  return siege
    ? `https://r6.tracker.network/r6siege/profile/ubi/${name}/overview`
    : `https://tracker.gg/valorant/profile/riot/${name}%23${encodeURIComponent(l.tag.trim())}/overview`;
}

/** Your four main numbers for the game, only those that are known. */
export function matchStats(me: LobbyPlayer, lobby: LobbyPlayer[]): [string, string, string][] {
  const [k, d] = me.kda ?? me.kd ?? [];
  const a = me.kda?.[2] ?? 0;
  const kd = k != null && d != null ? (k / Math.max(1, d)).toFixed(1) : null;
  const team = lobby.filter((l) => l.ally).reduce((n, l) => n + (l.kda?.[0] ?? 0), 0);
  const league = me.level != null || me.cs != null;
  const part: [string, string | null, string] = ["Kill part.", team > 0 && k != null ? `${Math.round((100 * (k + a)) / team)}%` : null, "Share of your team's kills you had a part in"];
  const all: [string, string | number | null | undefined, string][] = me.souls != null
    ? [
        ["Souls", thousands(me.souls), "Souls at the end of the match"],
        part,
        ["Denies", me.denies, "Enemy souls you denied"],
        ["Level", me.level, "Hero level"],
      ]
    : league
    ? [
        ["CS", me.cs, "Minions and monsters killed"],
        part,
        ["Vision", me.vision, "Vision score"],
        ["Level", me.level, "Champion level"],
      ]
    : [
        ["ACS", me.acs, "Average combat score per round"],
        ["K/D", kd, "Kills for each death"],
        ["HS", me.hs != null ? `${me.hs}%` : null, me.ops ? "Share of your kills that were headshots" : "Share of your hits that were headshots"],
        ["First kills", me.firsts, "Rounds where you got the first kill"],
        ["Survived", me.ops && me.died?.length ? `${me.died.filter((x) => !x).length}/${me.died.length}` : null, "Rounds you stayed alive"],
      ];
  return all.filter((s) => s[1] != null).map(([l, v, t]) => [l, String(v), t]);
}

/** A lead in words: to the nearest 10 (it's an estimate), or in thousands once it's big. */
const leadBy = (g: number) => Math.abs(g) < 5 ? "even" : `${g >= 0 ? "ahead" : "behind"} by ${Math.abs(g) < 9995 ? (Math.round(Math.abs(g) / 10) * 10).toLocaleString("en-US") : thousands(Math.abs(g))}`;

/** Your team's item gold lead over the whole game, with the clip's part bright and a dot where the
 *  video is (League), or its soul lead (Deadlock: where the clip was in the match isn't known). */
function GoldGraph({ gold, began, duration, souls, video }: { gold: [number, number][]; began: number; duration: number; souls: boolean; video: React.RefObject<HTMLVideoElement | null> }) {
  const [t0, t1] = [gold[0][0], gold[gold.length - 1][0]];
  const top = Math.max(500, ...gold.map(([, g]) => Math.abs(g)));
  const pct = (t: number) => Math.min(100, Math.max(0, ((t - t0) / (t1 - t0)) * 100));
  const y = (g: number) => 38 - (g / top) * 33;
  const curve = useMemo(() => goldCurve(gold), [gold]);
  const line = curve.path((t) => pct(t) * 10, y);
  const [now, setNow] = useState(() => leadBy(curve.at(souls ? t1 : 0)));
  const [hover, setHover] = useState<number | null>(null);
  const dot = useRef<HTMLElement>(null);
  // The dot follows the video: every frame while it plays, else when you move in it.
  useEffect(() => {
    if (souls) return setNow(leadBy(curve.at(t1)));
    let frame = 0;
    const place = () => {
      const t = video.current?.currentTime ?? 0;
      const g = curve.at(t);
      if (dot.current) {
        dot.current.style.left = `${pct(t)}%`;
        dot.current.style.top = `${y(g)}px`;
      }
      setNow(leadBy(g));
    };
    const follow = () => {
      place();
      const v = video.current;
      frame = v && !v.paused && !v.ended ? requestAnimationFrame(follow) : 0;
    };
    const on = (e: Event) => {
      if (e.target !== video.current) return;
      cancelAnimationFrame(frame);
      follow();
    };
    const events = ["play", "playing", "pause", "seeking", "seeked", "loadedmetadata"];
    // Caught on their way down: the player can be replaced by a new one while this stays.
    events.forEach((n) => document.addEventListener(n, on, true));
    follow();
    return () => {
      cancelAnimationFrame(frame);
      events.forEach((n) => document.removeEventListener(n, on, true));
    };
  }, [curve, souls, video]); // eslint-disable-line react-hooks/exhaustive-deps
  const says = `${souls ? `Finished ${now}` : `${now[0].toUpperCase()}${now.slice(1)}`}`;
  const mark = (pct(0) + pct(duration)) / 2;
  const every = [60, 120, 300, 600].find((s) => (t1 - t0) / s <= 8) ?? 900;
  const minutes: number[] = [];
  for (let m = Math.ceil((t0 - began) / every - 0.01) * every; m + began <= t1; m += every) {
    // Not under "This clip", nor cut off at the end.
    const at = pct(m + began);
    if (at < 96 && (souls || Math.abs(at - mark) > 7)) minutes.push(m);
  }
  const shape = (
    <>
      <path className="up" clipPath="url(#gold-up)" d={`${line}L1000,38L0,38Z`} fill="url(#gold-blue)" />
      <path className="down" clipPath="url(#gold-down)" d={`${line}L1000,38L0,38Z`} fill="url(#gold-red)" />
      <path className="line up" clipPath="url(#gold-up)" d={line} />
      <path className="line down" clipPath="url(#gold-down)" d={line} />
    </>
  );
  const over = hover === null ? 0 : curve.at(hover);
  return (
    <div className="match-gold">
      <div className="match-strip-head">
        {souls ? <span>Soul lead</span> : <span title="Added up from what everyone's items cost, so gold not spent yet isn't in it">Item gold lead <span className="muted">· estimate</span></span>}
        <span className={now === "even" ? undefined : now.startsWith("ahead") ? "ally" : "enemy"}>{says}</span>
      </div>
      <div
        className="gold-plot"
        onPointerMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setHover(t0 + Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * (t1 - t0));
        }}
        onPointerLeave={() => setHover(null)}
      >
        <svg viewBox="0 0 1000 76" preserveAspectRatio="none" role="img" aria-label={`Your team's ${souls ? "soul lead over the match" : "item gold lead over the game, an estimate"}. ${says}.`}>
          <clipPath id="gold-up"><rect width="1000" height="38" /></clipPath>
          <clipPath id="gold-down"><rect y="38" width="1000" height="38" /></clipPath>
          <clipPath id="gold-clip"><rect x={pct(0) * 10} width={Math.max(4, (pct(duration) - pct(0)) * 10)} height="76" /></clipPath>
          <linearGradient id="gold-blue" gradientUnits="userSpaceOnUse" x1="0" x2="0" y1="0" y2="38"><stop className="up" stopOpacity=".5" /><stop className="up" offset="1" stopOpacity=".04" /></linearGradient>
          <linearGradient id="gold-red" gradientUnits="userSpaceOnUse" x1="0" x2="0" y1="38" y2="76"><stop className="down" stopOpacity=".04" /><stop className="down" offset="1" stopOpacity=".5" /></linearGradient>
          <line x1="0" x2="1000" y1="38" y2="38" />
          {souls ? shape : (
            <>
              {[0, duration].map((t) => <line key={t} className="edge" x1={pct(t) * 10} x2={pct(t) * 10} y1="2" y2="74" />)}
              <g opacity=".6">{shape}</g>
              <g clipPath="url(#gold-clip)">{shape}</g>
            </>
          )}
        </svg>
        {!souls && <i ref={dot} className="gold-dot" />}
        {hover !== null && (
          <>
            <i className="gold-rule" style={{ left: `${pct(hover)}%` }} />
            <i className={`gold-dot ${over >= 0 ? "up" : "down"}`} style={{ left: `${pct(hover)}%`, top: y(over) }} />
            <span className={`gold-says${pct(hover) > 75 ? " before" : ""}`} style={{ left: `${pct(hover)}%`, top: over >= 0 ? 44 : 4 }}>
              {fmt(Math.max(0, hover - began))} · {leadBy(over)}
            </span>
          </>
        )}
      </div>
      <div className="gold-times">
        {minutes.map((m) => <span key={m} style={{ left: `${pct(m + began)}%` }}>{fmt(m)}</span>)}
        {!souls && <span className="here" style={{ left: `${Math.min(96, Math.max(4, mark))}%` }}>This clip</span>}
      </div>
    </div>
  );
}

/** Copies a player's name, to add them as a friend: Name#TAG, or just the name in Siege. */
function CopyName({ id }: { id: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(t);
  }, [copied]);
  return (
    <button
      className={`lobby-copy${copied ? " done" : ""}`}
      aria-label={copied ? `Copied ${id}` : `Copy ${id}`}
      title={copied ? "Copied" : `Copy ${id}`}
      onClick={() => api.copyText(id).then(() => setCopied(true)).catch(() => {})}
    >
      <Icon name={copied ? "check" : "copy"} size={12} />
    </button>
  );
}

/** How sure a match is, in words. */
const howLabel = (p: StreamerHit) =>
  p.how === "linked" ? "Linked by you" : p.how === "same" ? "Same name" : p.how === "stripped" ? (/ttv|twitch/i.test(p.name) ? "Name without TTV" : "Same name, Twitch spelling") : p.how === "possible" ? "Possible" : p.how === "unlikely" ? "Low likelihood" : "Likely";
/** Not sure it's them: a hollow mark, and "Not them" to turn it down. */
const isGuess = (p: StreamerHit) => p.how === "likely" || p.how === "possible" || p.how === "unlikely";
const howTitle: Record<StreamerHit["how"], string> = {
  linked: "You linked this player to this channel.",
  same: "Their game name is this channel, and it streams this game.",
  stripped: "Their game name is this channel's, once \"TTV\" or characters the site doesn't allow are taken out, and it streams this game.",
  likely: "A channel with a similar name that was streaming this game at this moment. A good guess, not certain.",
  possible: "A channel whose name starts or ends with theirs, streaming this game at this moment. Could be them, could be someone else: check before trusting it.",
  unlikely: "Their game name is this channel, but nothing says it was streaming this game. It's them only if they forgot to change the category; most likely it's someone else.",
};

const fmt = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export function StreamerSettings({ s, set, Toggle, hidden, onError }: { s: Settings; set: (p: Partial<Settings>) => void; Toggle: Toggle; hidden: { stats: boolean; streamers: boolean }; onError: (m: string) => void }) {
  const [have, setHave] = useState({ henrikKey: false, twitch: false });
  const [key, setKey] = useState("");
  const [code, setCode] = useState<{ code: string; url: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const polling = useRef(0);
  // Siege needs no ID or key: just its replays on this PC.
  const [siege, setSiege] = useState<{ folder: string | null; matches: number } | null>(null);
  const lookForSiege = useCallback(() => {
    setSiege(null);
    api
      .siegeReplays()
      .then(setSiege)
      .catch(() => setSiege({ folder: null, matches: 0 }));
  }, []);
  useEffect(() => {
    if (!hidden.stats) lookForSiege();
  }, [hidden.stats, lookForSiege]);
  // Players you linked to a channel from a clip's "In this match".
  const [links, setLinks] = useState<Record<string, string>>({});
  const loadLinks = useCallback(() => {
    api
      .streamerLinks()
      .then(setLinks)
      .catch(() => {});
  }, []);
  useEffect(() => {
    if (!hidden.streamers) loadLinks();
  }, [hidden.streamers, loadLinks]);
  const unlink = (player: string) => {
    api
      .streamerLink(player, "")
      .then(loadLinks)
      .catch(() => {});
  };
  const refresh = useCallback(() => {
    api.secretsSet().then((h) => setHave({ henrikKey: !!h.henrikKey, twitch: !!h.twitch })).catch(() => {});
  }, []);
  useEffect(refresh, [refresh]);
  useEffect(() => () => void polling.current++, []);
  const saveKey = async (value: string) => {
    try {
      await api.setSecret("henrik_key", value);
      setKey("");
      refresh();
    } catch (e) {
      onError(errText(e));
    }
  };
  const signIn = async () => {
    setBusy(true);
    const run = ++polling.current;
    try {
      const c = await api.twitchSignIn();
      setCode(c);
      openUrl(c.url).catch(() => {});
      // Ask until the code is entered (or turned down, or runs out).
      for (;;) {
        await new Promise((r) => setTimeout(r, Math.max(2, c.interval) * 1000));
        if (run !== polling.current) return;
        if ((await api.twitchSignInPoll()) === "done") break;
      }
      setCode(null);
      refresh();
    } catch (e) {
      if (run === polling.current) {
        setCode(null);
        onError(errText(e));
      }
    } finally {
      if (run === polling.current) setBusy(false);
    }
  };
  return (
    <>
    <section className="group" hidden={hidden.stats}>
      <h2>Match stats</h2>
      <label className="setting">
        <span>
          <SettingLabel help={<>Valorant, Rainbow Six Siege and League of Legends. It looks after you close the game (or in Valorant's menus), never while
            you play. Names hidden with Valorant's streamer mode stay hidden. The players' names are also looked up on Twitch and Kick if you use those, under Streamers in my matches.</>}>Show match stats with my clips</SettingLabel>
          <small>The score and both teams next to a clip, and the Stats page with every match.</small>
        </span>
        <Toggle label="Show match stats with my clips" checked={!!s.streamers} onChange={(v) => set({ streamers: v })} />
      </label>
      <div className="setting stack-setting" data-off={!s.streamers || undefined}>
        <span className="setup-row">
          <SetupMark done={have.henrikKey} />
          <span>
            <SettingLabel help="Your Valorant matches come from HenrikDev's free Valorant API (unofficial, not made by Riot). The key is stored encrypted on this PC.">
              Valorant
            </SettingLabel>
            <small>
              {have.henrikKey ? (
                "HenrikDev key saved. Your account and region are found automatically, alts too"
              ) : (
                <>
                  Needs a free HenrikDev key. Join HenrikDev's Discord, open the dashboard, choose <b>API Keys</b> and <b>Generate New Key</b>.
                </>
              )}
            </small>
          </span>
        </span>
        {have.henrikKey ? (
          <div className="row" style={{ gap: 8, justifyContent: "flex-end" }}>
            <button className="btn small" onClick={() => saveKey("")}>
              Remove
            </button>
          </div>
        ) : (
          <div className="row" style={{ gap: 8, flexWrap: "nowrap" }}>
            <input className="text-input" type="password" style={{ flex: 1 }} placeholder="HDEV-…" value={key} onChange={(e) => setKey(e.target.value)} aria-label="HenrikDev API key" />
            <button className="btn small" disabled={!key.trim()} onClick={() => saveKey(key)}>
              Save
            </button>
            <button className="btn small" onClick={() => openUrl("https://api.henrikdev.xyz/dashboard/").catch(() => {})}>
              Get a key
            </button>
          </div>
        )}
      </div>
      <div className="setting" data-off={!s.streamers || undefined}>
        <span className="setup-row">
          <SetupMark done={!!siege && siege.matches > 0} />
          <span>
            <SettingLabel help={<>Only the player list at the start of each replay is read, on this PC: nothing is sent anywhere. Siege keeps your recent replays, so older clips show no streamers.</>}>
              Rainbow Six Siege
            </SettingLabel>
            <small>
              {siege === null
                ? "Looking for Siege's replays…"
                : siege.matches > 0
                  ? "Automatic, from Siege's match replays"
                  : "Turn on Match Replay in Siege (Options → Gameplay), then play a match"}
            </small>
          </span>
        </span>
        {siege && siege.matches === 0 && (
          <button className="btn small" onClick={lookForSiege}>
            Check again
          </button>
        )}
      </div>
      <div className="setting" data-off={!s.streamers || undefined}>
        <span className="setup-row">
          <SetupMark done />
          <span>
            League of Legends
            <small>Automatic, while you play with Hindsight open</small>
          </span>
        </span>
      </div>
      <div className="setting" data-off={!s.streamers || undefined}>
        <span>
          <SettingLabel help={<>So a player's name in a League clip opens their op.gg page.</>}>League region</SettingLabel>
        </span>
        <Select className="select" value={s.leagueRegion ?? ""} onChange={(e) => set({ leagueRegion: e.target.value })} aria-label="League region">
          <option value="">Not set</option>
          {LEAGUE_REGIONS.map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </Select>
      </div>
      <label className="setting">
        <span>
          <SettingLabel help={<>Finding your matches sends your Steam ID to deadlock-api.com. It's run by fans, not by Valve, and may not have every match.
            Hindsight only asks when you open a Deadlock clip, never while you play.</>}>Look up my Deadlock matches</SettingLabel>
          <small>Shows the result, heroes and souls next to a Deadlock clip. Sends your Steam ID to deadlock-api.com.</small>
        </span>
        <Toggle label="Look up my Deadlock matches" checked={!!s.deadlockMatches} onChange={(v) => set({ deadlockMatches: v })} />
      </label>
    </section>
    <section className="group" hidden={hidden.streamers}>
      <h2>Streamers in my matches</h2>
      <div className="setting">
        <span>
          <SettingLabel help={<>In a clip's match, players who were streaming get a link to their broadcast at that moment.</>}>Find streamers in your matches</SettingLabel>
          <small>{s.streamers ? "See which players were streaming, and jump to their stream at that moment." : "Works with Match stats, which is off."}</small>
        </span>
        {!s.streamers && (
          <button className="btn small" onClick={() => set({ streamers: true })}>
            Turn on Match stats
          </button>
        )}
      </div>
      <div className="setting" data-off={!s.streamers || undefined}>
        <span className="setup-row">
          <SetupMark done={have.twitch} />
          <span>
            Twitch
            <small>
              {have.twitch
                ? "Signed in"
                : code
                  ? `Enter ${code.code} on the Twitch page that just opened (or go to ${code.url}).`
                  : "Sign in once. You enter a code on twitch.tv; no password goes through Hindsight."}
            </small>
          </span>
        </span>
        {have.twitch ? (
          <button
            className="btn small"
            onClick={async () => {
              await api.setSecret("twitch_tokens", "").catch(() => {});
              refresh();
            }}
          >
            Sign out
          </button>
        ) : code ? (
          <span className="row" style={{ gap: 8, flexWrap: "nowrap", flex: "none" }}>
            <span className="mono" style={{ fontSize: 15, whiteSpace: "nowrap" }}>{code.code}</span>
            <button className="btn small" onClick={() => api.copyText(code.code).catch(() => {})}>
              Copy
            </button>
            <button
              className="btn small"
              onClick={() => {
                polling.current++;
                setCode(null);
                setBusy(false);
              }}
            >
              Cancel
            </button>
          </span>
        ) : (
          <button className="btn small" disabled={busy} onClick={signIn}>
            Sign in with Twitch
          </button>
        )}
      </div>
      <label className="setting" data-off={!s.streamers || undefined}>
        <span className="setup-row">
          <SetupMark done={s.kickStreamers !== false} />
          <span>
            <SettingLabel help={<>Kick needs no sign-in. Kick doesn't officially offer this, so if it stops answering, Hindsight skips Kick and Twitch works as before.</>}>
              Kick
            </SettingLabel>
            <small>Nothing to set up</small>
          </span>
        </span>
        <Toggle label="Check Kick too" checked={s.kickStreamers !== false} onChange={(v) => set({ kickStreamers: v })} />
      </label>
      <h3 className="streamer-game">Linked players{Object.keys(links).length ? ` (${Object.keys(links).length})` : ""}</h3>
      {Object.keys(links).length === 0 ? (
        <p className="muted" style={{ margin: 0, fontSize: 12 }}>
          Know who a player streams as? In a clip's "In this match", choose Link a player… and it's remembered for every clip.
        </p>
      ) : (
        <div className="linked-players">
          {Object.entries(links).map(([player, login]) => {
            const [game, rest] = [player.slice(0, player.indexOf(":")), player.slice(player.indexOf(":") + 1)];
            const name = rest.endsWith("#") ? rest.slice(0, -1) : rest;
            return (
              <div key={player} className="linked-player">
                <span>
                  {name} <span className="muted">· {game === "siege" ? "Siege" : game === "league" ? "League" : "Valorant"} → twitch.tv/{login}</span>
                </span>
                <button className="btn small" onClick={() => unlink(player)}>
                  Remove
                </button>
              </div>
            );
          })}
        </div>
      )}
    </section>
    </>
  );
}

/** The editor's "In this match" panel for a Valorant, Siege, League or Deadlock clip. */
export function StreamersPanel({
  clip,
  duration,
  settings,
  video,
  strip,
  onMoments,
  onSeek,
}: {
  clip: ClipFile | undefined;
  /** The player: the gold graph's dot follows it */
  video: React.RefObject<HTMLVideoElement | null>;
  duration: number;
  settings: Settings | null;
  /** Under the timeline: where the rounds or the gold graph go */
  strip: HTMLElement | null;
  /** The match was found: your kills and deaths in the clip, for the timeline's pins */
  onMoments: (m: { path: string; list: MatchMoment[] } | null) => void;
  onSeek: (t: number) => void;
}) {
  const siege = isSiege(clip);
  const league = isLeague(clip);
  const deadlock = isDeadlock(clip);
  const match = deadlock ? !!settings?.deadlockMatches : !!settings?.streamers && (isValorant(clip) || siege || league);
  const on = match && duration > 0;
  const [state, setState] = useState<{ found?: StreamersFound | null; err?: string; busy?: boolean }>({});
  /** The clip whose saved match has been checked: until then its room in the editor is kept. */
  const [checked, setChecked] = useState("");
  const [again, setAgain] = useState(0);
  // The lobby's agent / operator icons (letters until they're here, or if they can't be had).
  const [icons, setIcons] = useState<Record<string, string>>({});
  // Every operator picked in any round (Siege), not only this round's.
  const agents = (state.found?.lobby ?? []).flatMap((l) => [l.agent, ...(l.ops ?? [])]).filter(Boolean);
  const agentsKey = [...new Set(agents)].sort().join("|");
  useEffect(() => {
    if (!agentsKey) return;
    let alive = true;
    api
      .agentIcons(siege ? "siege" : league ? "league" : deadlock ? "deadlock" : "valorant", agentsKey.split("|"))
      .then((m) => alive && setIcons((was) => ({ ...was, ...m })))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [agentsKey, siege, league, deadlock]);
  const itemsKey = [...new Set((state.found?.lobby ?? []).flatMap((l) => l.items ?? []))].sort().join("|");
  useEffect(() => {
    if (!itemsKey) return;
    let alive = true;
    api
      .agentIcons("items", itemsKey.split("|"))
      .then((m) => alive && setIcons((was) => ({ ...was, ...m })))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [itemsKey]);
  // A name opens the player's stats page (Valorant and League need the tag to find them;
  // League also needs your region, set in Settings, as its live data doesn't say).
  const leagueRegion = league ? (settings?.leagueRegion ?? "") : "";
  const site = siege ? "R6 Tracker" : league ? "op.gg" : "tracker.gg";
  const canTrack = (l: LobbyPlayer) => !!l.name.trim() && (siege || !!l.tag.trim()) && (!league || !!leagueRegion);
  const openTracker = (l: LobbyPlayer) => {
    if (canTrack(l)) openUrl(trackerUrl(l, siege, leagueRegion)).catch(() => {});
  };
  const [linking, setLinking] = useState<Record<string, string> | null>(null);
  // The player whose other possible channels are open ("+N more").
  const [picking, setPicking] = useState<string | null>(null);
  // The streamer menu from the mark by a name, placed under it (fixed, so the scrolling panel can't clip it).
  const [menu, setMenu] = useState<{ player: string; x: number; y: number } | null>(null);
  useEffect(() => {
    if (!menu) return;
    const close = (e: MouseEvent) => {
      if (!(e.target as Element).closest?.(".streamer-menu, .streamer-mark")) setMenu(null);
    };
    // Escape closes only the menu, not the clip (Studio also listens for it).
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopImmediatePropagation();
      setMenu(null);
    };
    const gone = () => setMenu(null);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", key, true);
    window.addEventListener("scroll", gone, true);
    window.addEventListener("resize", gone);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("scroll", gone, true);
      window.removeEventListener("resize", gone);
    };
  }, [menu]);
  // The Siege round picked in the round strip (null: the clip's own), back to that for each clip.
  const [pickRound, setPickRound] = useState<number | null>(null);
  useEffect(() => setPickRound(null), [clip?.path]);
  const pick = (player: string, login: string) => {
    api
      .streamerLink(player, login)
      .then(() => {
        setPicking(null);
        setAgain((n) => n + 1);
      })
      .catch((e) => setState((s) => ({ ...s, err: errText(e) })));
  };
  const [linkErr, setLinkErr] = useState("");
  useEffect(() => setLinking(null), [clip?.path]);
  const notThem = (p: StreamerHit) => {
    api
      .streamerDismiss(p.player, p.login)
      .then(() => setAgain((n) => n + 1))
      .catch((e) => setState((s) => ({ ...s, err: errText(e) })));
  };
  const saveLinks = async () => {
    setLinkErr("");
    try {
      for (const [player, login] of Object.entries(linking ?? {})) if (login.trim()) await api.streamerLink(player, login);
      setLinking(null);
      setAgain((n) => n + 1);
    } catch (e) {
      setLinkErr(errText(e));
    }
  };
  useEffect(() => {
    if (!on || !clip) return;
    let alive = true;
    // What's known first (no waiting), then a look-up for what isn't.
    if (state.found) setChecked("");
    setState({ busy: true });
    (async () => {
      // A trim keeps the clip's date, so what it cut off the end is taken away here.
      const [cut, ended, parts] = await api.clipEnd(clip.path).catch(() => [0, null, []] as [number, null, []]);
      const [a, b] = clipSpan(clip, duration, ended).map((t) => t - Math.round((cut ?? 0) * 1000));
      const placed = (f: StreamersFound | null) => (f && cut === null && !parts.length ? { ...f, moments: [], gold: deadlock ? f.gold : [] } : f);
      const at = (a: number, b: number, network: boolean) => (deadlock ? api.deadlockForClip(a, b, network) : api.streamersForClip(a, b, network, siege, league));
      const look = async (network: boolean) => {
        if (!parts.length) return at(a, b, network);
        // Cut inside, or combined: each part by its own time.
        const found: (StreamersFound | null)[] = [];
        for (const [from, len] of parts) found.push(await at(from, from + Math.round(len * 1000), network));
        return joinFound(parts, found, deadlock);
      };
      const known = await look(false).catch(() => null);
      if (!alive) return;
      setChecked(clip.path);
      setState(known ? { found: placed(known), busy: true } : { busy: true });
      const f = await look(true);
      if (alive) setState({ found: placed(f) });
    })().catch((e) => alive && setState((s) => ({ found: s.found, err: errText(e) })));
    return () => {
      alive = false;
    };
  }, [on, clip?.path, clip?.modified, duration, again]); // eslint-disable-line react-hooks/exhaustive-deps
  // A match that just ended takes a few minutes to be listed.
  const tooSoon = !siege && !league && state.found === null && !!clip && Date.now() - clip.modified < 15 * 60_000;
  // Not looked up yet, as you're playing (a quick local check, no internet), or not listed
  // yet: ask again every 30 s until the match appears.
  const waiting = tooSoon || !!state.err?.startsWith("Hindsight looks this match up ");
  useEffect(() => {
    if (!waiting) return;
    const t = setTimeout(() => setAgain((n) => n + 1), 30_000);
    return () => clearTimeout(t);
  }, [waiting, state.err]);
  const looking = match && (!on || checked !== clip?.path);
  const moments = on ? state.found?.moments : undefined;
  const clipPath = clip?.path;
  useEffect(() => {
    onMoments(clipPath && (moments || looking) ? { path: clipPath, list: moments ?? [] } : null);
  }, [clipPath, moments, looking, onMoments]);
  const room = looking && <div className={`match-room${league || deadlock ? " gold" : ""}`} />;
  if (!on) return room && strip ? createPortal(room, strip) : null;
  const f = state.found;
  const unlikely = f?.streamers.filter((s) => s.how === "unlikely").length ?? 0;
  const streaming = (f?.streamers.length ?? 0) - unlikely;
  const me = f?.lobby.find((l) => l.me);
  const mine = me ? me.kda ?? me.kd : null;
  const result = f?.won != null ? (f.won ? "Won" : "Lost") : f?.score ? (f.score[0] > f.score[1] ? "Won" : f.score[0] < f.score[1] ? "Lost" : "Draw") : null;
  const cols = f ? lobbyCols(f.lobby) : [];
  const best = f ? Math.max(1, ...f.lobby.map(barOf)) : 1;
  // The name gets what's left: numbers take only the room they need.
  const grid = `26px minmax(0, 1fr)${cols.map((c) => (c.key === "kda" ? " 54px" : c.key === "kd" ? " 40px" : c.key === "hs" ? " 32px" : c.key === "souls" ? " 38px" : " 28px")).join("")}`;
  // The round shown (Siege): the one picked in the strip, else the clip's own.
  const nRounds = f?.rounds?.length ?? 0;
  const sel = nRounds ? Math.min(pickRound ?? f?.round ?? nRounds - 1, nRounds - 1) : -1;
  const rounds = f && nRounds > 0 && (
        <div className="siege-rounds" role="group" aria-label="Rounds">
          {f.rounds!.map((r, i) => {
            const says = `Round ${i + 1}${r.overtime ? " (overtime)" : ""}: ${r.won === true ? "your team won" : r.won === false ? "your team lost" : "result not saved"}${i === f.round ? ". This clip is from it" : ""}`;
            const look = `siege-round${r.won === true ? " won" : r.won === false ? " lost" : ""}${i === sel ? " on" : ""}`;
            const inside = <>{i + 1}{r.overtime ? <i>OT</i> : i === f.round ? <i>clip</i> : null}</>;
            // Siege's rounds pick whose operators the lobby shows; Valorant's agents don't change.
            return siege ? (
              <button key={i} className={look} aria-pressed={i === sel} onClick={() => setPickRound(i)} title={says}>
                {inside}
              </button>
            ) : (
              <span key={i} className={look} role="img" aria-label={says} title={says}>
                {inside}
              </span>
            );
          })}
        </div>
  );
  const under = (
    <>
      {strip && room}
      {rounds}
      {f?.gold && f.gold.length > 1 && <GoldGraph gold={f.gold} began={f.began ?? f.gold[0][0]} duration={duration} souls={deadlock} video={video} />}
    </>
  );
  return (
    <div className="streamers-panel">
      {strip ? createPortal(under, strip) : under}
      {f && me && (
        <div className="match-you">
          <span className={`match-face${icons[me.agent] ? (siege ? " siege" : "") : ""}`} aria-hidden="true">
            {icons[me.agent] ? <img src={icons[me.agent]} alt="" draggable={false} /> : (me.agent || me.name).slice(0, 2).toUpperCase()}
          </span>
          <span className="match-who">
            <b>{me.agent || "You"}</b>
            {mine && <span className="muted">{mine.join(" / ")}</span>}
          </span>
          <span className="match-end">
            {result && f.score && (
              <span className={`match-result ${result.toLowerCase()}`} title="Rounds: your team – the enemy team">
                {result} {f.score[0]}–{f.score[1]}
              </span>
            )}
            {f.won != null && <span className={`match-result ${f.won ? "won" : "lost"}`}>{result}</span>}
            {f.map && <span className="muted">{f.map}</span>}
            {f.lengthS != null && <span className="muted" title="How long the match was">{fmt(f.lengthS)}</span>}
          </span>
          <dl className="match-stats">
            {matchStats(me, f.lobby).slice(0, 4).map(([label, value, title]) => (
              <div key={label} title={title}>
                <dt>{label}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        </div>
      )}
      {!!f?.moments?.length && (
        <div className="match-moments">
          <div className="label">In this clip</div>
          {f.moments.map((m, i) => (
            <button key={i} className={m.kill ? "kill" : "death"} onClick={() => onSeek(m.at)} title="Watch it (from three seconds before)">
              <i aria-hidden="true" />
              <span>{m.kill ? `Killed ${m.name || "someone"}` : m.name ? `Killed by ${m.name}` : "Died"}{m.agent ? <span className="muted"> · {m.agent}</span> : null}</span>
              <span className="mono">{fmt(m.at)}</span>
            </button>
          ))}
        </div>
      )}
      {!(f && me) && <div className="lobby-top">
        <span className="lobby-map">{f?.map || "Lobby"}</span>
        {f?.score && (
          <span className="lobby-score" title="Rounds: your team – the enemy team">
            <span className="ally">{f.score[0]}</span> – <span className="enemy">{f.score[1]}</span>
          </span>
        )}
      </div>}
      {state.busy && !f && <small className="muted">Looking up the match…</small>}
      {!state.busy && f === null && !state.err && (
        <small className="muted">
          {siege
            ? "No saved Siege replay covers this clip. Siege keeps only your recent matches' replays, so older clips can't be checked."
            : league
              ? "Hindsight didn't see this game: League only says who's in a game while it runs, so games played before this was on (or while Hindsight was closed) can't be checked."
              : tooSoon
                ? "This match isn't listed yet. That can take a few minutes after it ends, so Hindsight keeps looking."
                : deadlock
                  ? "The Deadlock stats site doesn't have a match for this clip."
                  : "No match found for this clip."}
        </small>
      )}
      {state.err && !f?.streamers.length && <small className="muted">{state.err}</small>}
      {f && (
        <div className="stack">
          {cols.length > 0 && (
            <div className="lobby-row lobby-cols" style={{ gridTemplateColumns: grid }} aria-hidden="true">
              <span />
              <span>Player</span>
              {cols.map((c) => (
                <span key={c.key} className="lobby-num" title={c.title}>
                  {c.label}
                </span>
              ))}
            </div>
          )}
          {lobbyGroups(f).map(([label, players, side]) => (
            <div key={label} className="lobby-team">
              <div className={`lobby-head ${side}`}>
                <span>{label}</span>
                {side === "ally" && f.score && <span>{f.score[0] > f.score[1] ? "Won" : f.score[0] < f.score[1] ? "Lost" : "Draw"}</span>}
                {side === "enemy" && f.score && <span>{f.score[1] > f.score[0] ? "Won" : f.score[1] < f.score[0] ? "Lost" : "Draw"}</span>}
                {side !== "all" && f.won != null && <span>{f.won === (side === "ally") ? "Won" : "Lost"}</span>}
                {(league || deadlock) && players.some((l) => l.kda) && <span>{players.reduce((n, l) => n + (l.kda?.[0] ?? 0), 0)} kills</span>}
              </div>
              {players.map((l) => {
                const p = f.streamers.find((x) => x.player === l.player);
                // Siege: the selected round's operator, faded if they died that round.
                const ag = (sel >= 0 && l.ops?.[sel]) || l.agent;
                const dead = sel >= 0 && !!l.died?.[sel];
                return (
                  <div key={l.player} className={`lobby-row${l.me ? " me" : ""}`} style={{ gridTemplateColumns: grid }}>
                    <span className={`lobby-ag${icons[ag] ? (siege ? " icon siege" : " icon") : ""}${dead ? " dead" : ""}`} title={ag ? `${ag}${dead ? ", died this round" : ""}` : undefined} aria-hidden="true">
                      {icons[ag] ? <img src={icons[ag]} alt="" draggable={false} /> : (ag || l.name).slice(0, 2).toUpperCase()}
                      {l.level != null && <b className="lobby-level">{l.level}</b>}
                    </span>
                    <span className="lobby-who">
                      <span>
                        {canTrack(l) ? (
                          <button
                            className="lobby-name"
                            title={`${l.me ? "Your" : `${l.name}${l.tag ? `#${l.tag}` : ""}'s`} stats on ${site}${l.agent ? ` · ${l.agent}` : ""}`}
                            onClick={() => openTracker(l)}
                          >
                            {l.me ? "You" : l.name}
                          </button>
                        ) : (
                          <span title={l.agent || undefined}>{l.me ? "You" : l.name}</span>
                        )}
                        {!l.me && !!l.name.trim() && (siege || !!l.tag.trim()) && <CopyName id={siege ? l.name.trim() : `${l.name.trim()}#${l.tag.trim()}`} />}
                        {p && (
                          <button
                            className={`streamer-mark ${p.platform === "kick" ? "kick" : "twitch"}${isGuess(p) ? " guess" : ""}${p.how === "unlikely" ? " weak" : ""}`}
                            aria-label={`${p.display} on ${p.platform === "kick" ? "Kick" : "Twitch"}${isGuess(p) ? ` (${howLabel(p).toLowerCase()})` : ""}`}
                            aria-expanded={menu?.player === p.player}
                            title={`${p.platform === "kick" ? "kick.com" : "twitch.tv"}/${p.login} · ${howLabel(p)}`}
                            onClick={(e) => {
                              const r = e.currentTarget.getBoundingClientRect();
                              setMenu(menu?.player === p.player ? null : { player: p.player, x: Math.min(r.left, window.innerWidth - 236), y: r.bottom + 4 });
                            }}
                          >
                            <svg viewBox="0 0 10 10" aria-hidden="true"><path d={p.platform === "kick" ? "M2 1h2v3l2-3h2.5L6 5l2.5 4H6L4 6v3H2z" : "M2 1h7v5L7 8H5.5L4 9.3V8H2z"} /></svg>
                          </button>
                        )}
                        {p && menu?.player === p.player && createPortal(
                          <div className="streamer-menu" role="menu" style={{ left: menu.x, top: Math.min(menu.y, window.innerHeight - 190) }}>
                            <b>{p.how === "unlikely" ? "Might be" : ""} {p.display} {p.how === "unlikely" ? "" : "is "}on {p.platform === "kick" ? "Kick" : "Twitch"}</b>
                            <small className="muted">
                              {p.platform === "kick" ? "kick.com" : "twitch.tv"}/{p.login}{" "}
                              <span className={`how-tag ${p.how}`} title={howTitle[p.how]}>{howLabel(p)}</span>
                            </small>
                            {p.vod && (
                              <button role="menuitem" className="primary" onClick={() => { setMenu(null); openUrl(p.vod!).catch(() => {}); }}>
                                <Icon name="live" size={12} /> {p.killAt != null ? `Watch at ${fmt(p.killAt)}, ${p.youKilled ? "when you killed them" : "when they killed you"}` : "Watch this moment"}
                              </button>
                            )}
                            <button role="menuitem" onClick={() => { setMenu(null); openUrl(`https://${p.platform === "kick" ? "kick.com" : "twitch.tv"}/${p.login}`).catch(() => {}); }}>
                              Open channel
                            </button>
                            {!!p.others?.length && (
                              <button role="menuitem" onClick={() => { setMenu(null); setPicking(p.player); }}>
                                {p.others.length} other channel{p.others.length === 1 ? "" : "s"} could be them…
                              </button>
                            )}
                            {isGuess(p) && (
                              <button role="menuitem" onClick={() => { setMenu(null); notThem(p); }}>
                                Not them
                              </button>
                            )}
                          </div>,
                          document.body,
                        )}
                      </span>
                      {!!l.items?.length && (
                        <span className="lobby-items" aria-hidden="true">
                          {l.items.map((id, i) => (icons[id] ? <img key={i} src={icons[id]} alt="" draggable={false} /> : <i key={i} />))}
                        </span>
                      )}
                      {!!l.ops?.some(Boolean) && (
                        <span className="lobby-ops" aria-label={`Operators by round: ${l.ops.map((o, i) => `${i + 1} ${o || "not in it"}`).join(", ")}`}>
                          {l.ops.map((o, i) => (
                            <span key={i} className={`lobby-op${i === sel ? " on" : ""}${l.died?.[i] ? " dead" : ""}`} title={`Round ${i + 1}: ${o || "not in it"}${l.died?.[i] ? ", died" : ""}`}>
                              {o && icons[o] ? <img src={icons[o]} alt="" draggable={false} /> : o ? o.slice(0, 2).toUpperCase() : "–"}
                            </span>
                          ))}
                        </span>
                      )}
                      {cols.length > 0 && (
                        <span className={`lobby-bar ${side}`} aria-hidden="true">
                          <i style={{ width: `${Math.round((barOf(l) / best) * 100)}%` }} />
                        </span>
                      )}
                    </span>
                    {cols.map((c) => (
                      <span key={c.key} className="lobby-num" title={c.title}>
                        {c.get(l) ?? "–"}
                      </span>
                    ))}
                      {p && picking === p.player && !!p.others?.length && (
                        <span className="lobby-pick" style={{ gridColumn: "1 / -1" }} role="group" aria-label={`Channels that could be ${p.name}`}>
                          {[{ login: p.login, display: p.display, how: p.how, vod: p.vod ?? "" }, ...p.others].map((o) => (
                            <span key={o.login} className="lobby-pick-row">
                              <button className="lobby-pick-name" onClick={() => o.vod && openUrl(o.vod).catch(() => {})} title={`Watch twitch.tv/${o.login} at this moment`}>
                                {o.display || o.login}
                              </button>
                              <span className={`how-tag ${o.how}`}>{o.how === "unlikely" ? "Low likelihood" : o.how === "possible" ? "Possible" : o.how === "stripped" ? "Spelling" : "Likely"}</span>
                              <button className="lobby-vod" onClick={() => pick(p.player, o.login)} title={`Link ${p.name} to twitch.tv/${o.login}, for every clip`}>
                                It's them
                              </button>
                            </span>
                          ))}
                        </span>
                      )}
                    </div>
                );
              })}
            </div>
          ))}
          {deadlock ? (
            <small className="muted">From deadlock-api.com, which isn't made by Valve.</small>
          ) : f.twitchNeeded ? (
            <small className="muted">Sign in to Twitch in Settings → Connections → Streamers in my matches to see who was streaming.</small>
          ) : (
            <div className="row" style={{ gap: 8, flexWrap: "nowrap" }}>
              <small className="muted" style={{ flex: 1 }}>
                {streaming ? `${streaming} streaming.` : unlikely ? "" : "Nobody was found streaming."}
                {unlikely > 0 && ` ${unlikely}${streaming ? " more" : ""} with a low likelihood.`}
                {league && !leagueRegion ? " Set your League region in Settings → Connections → Match stats to open players' op.gg pages." : ` Click a name for their stats on ${site}.`}
                {state.busy ? " Checking…" : ""}
              </small>
              {f.unfound.length > 0 && !linking && (
                <button className="btn small" style={{ flex: "none" }} onClick={() => setLinking({})} title="Know who someone streams as? Link them once, for every clip">
                  Link a player…
                </button>
              )}
            </div>
          )}
          {linking && (
            <div className="link-players">
              <strong>Link a player to their Twitch</strong>
              <small className="muted">Remembered for every clip from now on. Leave the others empty.</small>
              {f.unfound.map((u) => (
                <label key={u.player} className="link-player">
                  <span>
                    {u.name} <span className="muted">{f.lobby.some((l) => l.ally) ? ` · ${u.ally ? "your team" : "enemy"}` : ""}{u.agent ? ` · ${u.agent}` : ""}</span>
                  </span>
                  <span className="link-input">
                    <span className="muted">twitch.tv/</span>
                    <input
                      className="text-input"
                      placeholder="channel"
                      value={linking[u.player] ?? ""}
                      onChange={(e) => setLinking((l) => ({ ...(l ?? {}), [u.player]: e.target.value }))}
                      aria-label={`${u.name}'s Twitch channel`}
                    />
                  </span>
                </label>
              ))}
              {linkErr && <small className="err-text">{linkErr}</small>}
              <div className="row" style={{ gap: 8, justifyContent: "flex-end" }}>
                <button className="btn small" onClick={() => setLinking(null)}>
                  Cancel
                </button>
                <button className="btn small primary" disabled={!Object.values(linking).some((v) => v.trim())} onClick={saveLinks}>
                  Save links
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** Always the same object: a new one each redraw made the clip list sort the whole library again. */
const NO_BADGES: Record<string, string[]> = {};

/** For the clip lists: streamer names per Valorant, Siege and League clip, from what's already known, after
 *  looking up the last three days' clips (once per list, never while a game is running). */
export function useStreamerBadges(clips: ClipFile[] | null, on: boolean) {
  const [badges, setBadges] = useState<Record<string, string[]>>({});
  const looked = useRef(false);
  useEffect(() => {
    if (!on || !clips) return;
    let alive = true;
    const vals = clips.filter(isValorant).slice(0, 3000);
    const sieges = clips.filter(isSiege).slice(0, 3000);
    const leagues = clips.filter(isLeague).slice(0, 3000);
    const load = () =>
      api
        .streamerBadges(
          vals.map((c) => [c.path, ...clipSpan(c)] as [string, number, number]),
          sieges.map((c) => [c.path, ...clipSpan(c)] as [string, number, number]),
          leagues.map((c) => [c.path, ...clipSpan(c)] as [string, number, number]),
        )
        .then((b) => alive && setBadges(b))
        .catch(() => {});
    load();
    if (!looked.current) {
      looked.current = true;
      const since = Date.now() - 3 * 86_400_000;
      const recent = vals.filter((c) => c.modified >= since).slice(0, 60);
      const recentSiege = sieges.filter((c) => c.modified >= since).slice(0, 60);
      const recentLeague = leagues.filter((c) => c.modified >= since).slice(0, 60);
      if (recent.length || recentSiege.length || recentLeague.length)
        api
          .streamersRefresh(
            recent.map((c) => clipSpan(c)),
            recentSiege.map((c) => clipSpan(c)),
            recentLeague.map((c) => clipSpan(c)),
          )
          .catch(() => {})
          .then(load);
    }
    return () => {
      alive = false;
    };
  }, [clips, on]);
  return on ? badges : NO_BADGES;
}
