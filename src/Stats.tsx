import { GameIcon } from "./GameIcon";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, ClipFile, errText, MatchStat, StreamersFound } from "./api";
import { HoverPreview } from "./ClipPreview";
import { Icon } from "./icons";
import { Seg } from "./SettingsView";
import { isCs2, isLeague, isSiege, isTft, isValorant, lobbyCols, lobbyGroups } from "./Streamers";
import { best, byDay, clipsByMatch, lastDays, result, totals } from "./valStats";
import "./Stats.css";

const PAGE = 20;
/** Kept while you're on other pages, so coming back from a clip finds the page as you left it. */
const memory = { all: null as Record<Game, MatchStat[]> | null, game: null as Game | null, shown: PAGE, open: "", top: 0 };

type Game = "valorant" | "siege" | "league" | "cs2" | "tft";
const GAMES: Record<Game, { name: string; mine: typeof isSiege; empty: string; from: string }> = {
  valorant: {
    name: "Valorant",
    mine: isValorant,
    empty: "Hindsight adds your Valorant matches here when it looks up the match of a clip.",
    from: "From the matches Hindsight looked up for your clips, on all your accounts. Deathmatch isn't counted.",
  },
  siege: {
    name: "Siege",
    mine: isSiege,
    empty: "Hindsight adds your Siege matches here from the replays Siege saves. Turn on Match Replay in Siege's options.",
    from: "From the replays Siege saves on this PC. They don't say whether a match was ranked. An operator's win rate counts every match you played them in.",
  },
  league: {
    name: "League",
    mine: isLeague,
    empty: "Hindsight adds your League games here while you play.",
    from: "From games played while Hindsight was running. League often closes before saying who won, so some games have no result.",
  },
  cs2: {
    name: "CS2",
    mine: isCs2,
    empty: "Hindsight adds your CS2 matches here as they end. Keep auto clips or your match on Discord on: CS2 only talks to Hindsight then.",
    from: "From matches that ended while Hindsight was running, with auto clips or your match on Discord on. Matches you left early aren't counted.",
  },
  tft: {
    name: "TFT",
    mine: isTft,
    empty: "Hindsight adds your Teamfight Tactics matches here as they end. Double Up isn't counted.",
    from: "From matches played while Hindsight was running, in the Teamfight Tactics app. Units are the ones on your board at the end. Double Up isn't counted.",
  },
};

const dayName = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: "long", day: "numeric", year: new Date(ms).getFullYear() === new Date().getFullYear() ? undefined : "numeric" });

type Total = ReturnType<typeof totals>;

/** `bar`: how full each one's bar is, in %. */
function Best({ title, list, icons, bar, cols }: { title: string; list: ReturnType<typeof best>; icons?: Record<string, string>; bar: (t: Total) => number; cols: [string, (t: Total) => string][] }) {
  if (!list.length) return null;
  return (
    <section>
      <table className="stats-best">
        <thead>
          <tr>
            <th scope="col">{title}</th>
            <td />
            {cols.map(([name]) => (
              <th key={name} scope="col">{name}</th>
            ))}
            <th scope="col">Played</th>
          </tr>
        </thead>
        <tbody>
          {list.map((x) => (
            <tr key={x.name}>
              <th scope="row">
                {icons?.[x.name] && <img src={icons[x.name]} alt="" />}
                {x.name}
              </th>
              <td>
                <span className="stats-bar">
                  <i style={{ width: `${bar(x)}%` }} />
                </span>
              </td>
              {cols.map(([name, value]) => (
                <td key={name}>{value(x)}</td>
              ))}
              <td className="muted">{x.games}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

const ordinal = (n: number) => `${n}${["st", "nd", "rd"][n - 1] ?? "th"}`;
const pct = (n: number | null) => (n == null ? "–" : `${n}%`);

const WIN: [string, (t: Total) => string] = ["Win", (t) => pct(t.win)];
const KD: [string, (t: Total) => string] = ["K/D", (t) => t.kd];

/** A match, opened: its rounds, both teams, and your clips from it. */
function Board({ game, id, clips, onOpen }: { game: Game; id: string; clips: ClipFile[]; onOpen: (path: string) => void }) {
  // undefined: still being read
  const [board, setBoard] = useState<StreamersFound | null>();
  const [icons, setIcons] = useState<Record<string, string>>({});
  useEffect(() => {
    let alive = true;
    api
      .matchBoard(game, id)
      .then((b) => {
        if (!alive) return;
        setBoard(b);
        const who = [...new Set((b?.lobby ?? []).map((l) => l.agent))].filter(Boolean);
        if (who.length && game !== "cs2" && game !== "tft") api.agentIcons(game, who).then((m) => alive && setIcons(m)).catch(() => {});
      })
      .catch(() => alive && setBoard(null));
    return () => {
      alive = false;
    };
  }, [game, id]);
  if (board === undefined) return <div className="stats-board" />;
  const groups = board ? lobbyGroups(board) : [];
  const cols = board ? lobbyCols(board.lobby) : [];
  return (
    <div className="stats-board">
      {!groups.length && <p className="muted">Only your own numbers are saved for this match.</p>}
      {!!board?.rounds?.length && (
        <div className="stats-rounds">
          {board.rounds.map((r, i) => {
            const says = `Round ${i + 1}: ${r.won == null ? "result not saved" : r.won ? "won" : "lost"}`;
            return <i key={i} className={r.won == null ? "" : r.won ? "won" : "lost"} role="img" aria-label={says} title={says} />;
          })}
        </div>
      )}
      {groups.length > 0 && (
        <div className="stats-teams">
          {groups.map(([name, players]) => (
            <table key={name}>
              <thead>
                <tr>
                  <th scope="col">{name}</th>
                  {cols.map((c) => (
                    <th key={c.key} scope="col" title={c.title}>{c.label}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {players.map((l) => (
                  <tr key={l.player} className={l.me ? "me" : ""}>
                    <th scope="row" title={`${l.name}${l.agent ? ` · ${l.agent}` : ""}`}>
                      {icons[l.agent] && <img src={icons[l.agent]} alt="" />}
                      {l.name || l.agent || "Hidden name"} {l.name && <span className="muted">{l.agent}</span>}
                    </th>
                    {cols.map((c) => (
                      <td key={c.key}>{c.get(l) ?? "–"}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          ))}
        </div>
      )}
      {clips.length > 0 && (
        <div className="stats-clips">
          {clips.map((c) => (
            <div key={c.path} data-path={c.path}>
              <HoverPreview path={c.path} modified={c.modified} className="coll-thumb" onOpen={() => onOpen(c.path)} />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/** One game's matches added up, then the matches themselves: click one to open it. */
export function StatsPage({ clips, onOpen }: { clips: ClipFile[] | null; onOpen: (path: string) => void }) {
  const [data, setData] = useState(memory.all);
  const [picked, setPicked] = useState(memory.game);
  const [err, setErr] = useState("");
  const [shown, setShown] = useState(memory.shown);
  const [open, setOpen] = useState(memory.open);
  const [icons, setIcons] = useState<Record<string, string>>({});
  const page = useRef<HTMLDivElement>(null);
  // Until you pick one: the game you played last.
  const newest = (g: Game) => Math.max(0, ...(data?.[g] ?? []).map((r) => r.startedMs));
  const game = picked ?? (Object.keys(GAMES) as Game[]).reduce((a, b) => (newest(b) > newest(a) ? b : a));
  const league = game === "league";
  const tft = game === "tft";
  const rows = data?.[game] ?? null;
  const pick = (g: Game) => {
    setPicked((memory.game = g));
    setShown(PAGE);
    setOpen("");
  };
  useEffect(() => {
    let alive = true;
    Promise.all([api.valorantStats(), api.matchStats("siege"), api.matchStats("league"), api.matchStats("cs2"), api.matchStats("tft")])
      .then(([valorant, siege, league, cs2, tft]) => alive && setData((memory.all = { valorant, siege, league, cs2, tft })))
      .catch((e) => alive && setErr(errText(e)));
    return () => {
      alive = false;
    };
  }, []);
  useLayoutEffect(() => {
    if (page.current) page.current.scrollTop = memory.top;
  }, []);
  useEffect(() => {
    Object.assign(memory, { shown, open });
  }, [shown, open]);
  const agents = useMemo(() => [...new Set((rows ?? []).flatMap((r) => r.agents ?? [r.agent]))].filter(Boolean).sort().join("|"), [rows]);
  useEffect(() => {
    if (!agents || game === "cs2" || game === "tft") return;
    let alive = true;
    api
      .agentIcons(game, agents.split("|"))
      .then((m) => alive && setIcons(m))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [game, agents]);
  const all = useMemo(() => totals(rows ?? []), [rows]);
  const days = useMemo(() => lastDays(rows ?? []), [rows]);
  const matchClips = useMemo(() => clipsByMatch(rows ?? [], (clips ?? []).filter(GAMES[game].mine)), [rows, clips, game]);
  const dayTotals = useMemo(() => new Map(byDay(rows ?? []).map(([d, l]) => [d, totals(l)])), [rows]);
  const mostPlayed = best(rows ?? [], "agent", "games")[0]?.games || 1;
  const [up, down] = tft ? ["Top 4", "Bottom 4"] : ["Won", "Lost"];
  const top = Math.max(1, ...days.flatMap((d) => [d.won, d.lost]));

  return (
    <div className="page stats-page" ref={page} onScroll={(e) => (memory.top = e.currentTarget.scrollTop)}>
      <div className="toolbar">
        <h1>Stats</h1>
        <Seg label="Game" value={game} options={(Object.keys(GAMES) as Game[]).map((g) => [g, <span key={g} className="game-chip"><GameIcon name={clips?.find(GAMES[g].mine)?.folder ?? GAMES[g].name} size={16} />{GAMES[g].name}</span>] as const)} onPick={pick} />
      </div>
      {err && <p className="err-text">{err}</p>}
      {rows && !rows.length && <p className="muted">No matches yet. {GAMES[game].empty}</p>}
      {rows && rows.length > 0 && (
        <>
          <div className="stats-tiles">
            {(league
              ? [
                  ["KDA", all.kda, "kills and assists per death"],
                  ["Games", String(all.games), "remakes not counted"],
                  ["CS", all.cs == null ? "–" : String(all.cs), "average per game"],
                  ...(all.win == null ? [] : [["Win rate", pct(all.win), `${all.won} won, ${all.lost} lost, where known`]]),
                ]
              : tft
              ? [
                  ["Average place", all.place ?? "–", `${all.games} match${all.games === 1 ? "" : "es"}`],
                  ["Top 4", pct(all.win), `${all.won} of ${all.games}`],
                  ["1st places", String(all.firsts), `of ${all.games} match${all.games === 1 ? "" : "es"}`],
                ]
              : [
                  ["Win rate", pct(all.win), `${all.won} won, ${all.lost} lost`],
                  ["K/D", all.kd, `${all.games} match${all.games === 1 ? "" : "es"}`],
                  ...(game === "cs2" ? [] : [["Headshots", pct(all.hs), game === "siege" ? "of your kills, average per match" : "average per match"]]),
                  ...(game === "valorant" ? [["Combat score", String(all.acs), "average per round"]] : []),
                ]
            ).map(([name, value, sub]) => (
              <div key={name}>
                <span className="muted">{name}</span>
                <b>{value}</b>
                <span className="muted">{sub}</span>
              </div>
            ))}
          </div>
          {!league && <section>
            <div className="stats-head">
              <span>{tft ? "Top 4 and bottom 4 by day" : "Wins and losses by day"}</span>
              <span className="muted stats-key">
                <i className="won" /> {up} <i className="lost" /> {down}
              </span>
            </div>
            <div className="stats-days">
              {days.map((d, i) => (
                <div key={d.day} title={`${dayName(d.day)}: ${d.won} ${up.toLowerCase()}, ${d.lost} ${down.toLowerCase()}`} role="img" aria-label={`${dayName(d.day)}: ${d.won} ${up.toLowerCase()}, ${d.lost} ${down.toLowerCase()}`}>
                  <span className="up">
                    <i className="won" style={{ height: `${(100 * d.won) / top}%` }} />
                  </span>
                  <span className="down">
                    <i className="lost" style={{ height: `${(100 * d.lost) / top}%` }} />
                  </span>
                  <small className="muted">{new Date(d.day).toLocaleDateString(undefined, { weekday: "short" })}</small>
                  <small className="muted">
                    {/* The month where it starts: there's no room for it under all 21. */}
                    {new Date(d.day).toLocaleDateString(undefined, { month: i === 0 || new Date(d.day).getDate() === 1 ? "short" : undefined, day: "numeric" })}
                  </small>
                </div>
              ))}
            </div>
          </section>}
          <div className="stats-two">
            {league ? (
              <Best title="Most played champions" list={best(rows, "agent", "games")} icons={icons} bar={(t) => (100 * t.games) / mostPlayed} cols={[["KDA", (t) => t.kda], ["CS", (t) => String(t.cs ?? "–")]]} />
            ) : tft ? (
              <Best title="Most played units" list={best(rows, "agent", "games")} bar={(t) => (100 * t.games) / mostPlayed} cols={[["Place", (t) => t.place ?? "–"], ["Top 4", (t) => pct(t.win)]]} />
            ) : (
              <>
                <Best title={game === "siege" ? "Best operators" : "Best agents"} list={best(rows, "agent")} icons={icons} bar={(t) => t.win ?? 0} cols={game === "siege" ? [WIN] : [WIN, KD]} />
                <Best title="Best maps" list={best(rows, "map")} bar={(t) => t.win ?? 0} cols={[WIN, KD]} />
              </>
            )}
          </div>
          <h2>Matches</h2>
          {byDay(rows.slice(0, shown)).map(([day, list]) => {
            const t = dayTotals.get(day)!;
            return (
              <section key={day}>
                <h3 className="stats-day">
                  {dayName(day)}{" "}
                  <span className="muted">
                    · {league ? `${t.games} game${t.games === 1 ? "" : "s"} · KDA ${t.kda}` : tft ? `${t.games} match${t.games === 1 ? "" : "es"} · average place ${t.place}` : `${t.won} won, ${t.lost} lost · K/D ${t.kd}`}
                  </span>
                </h3>
                {list.map((m) => {
                  const mine = matchClips[m.id] ?? [];
                  const how = result(m);
                  const played = m.agents?.join(", ") || m.agent;
                  const first = tft ? m.mode : m.map;
                  const isOpen = open === m.id;
                  return (
                    <div key={m.id} className={`stats-match ${how.toLowerCase()}`}>
                      <div className="stats-row" onClick={() => setOpen(isOpen ? "" : m.id)}>
                        <b>
                          {m.place ? ordinal(m.place) : how || "–"} {how && how !== "Unfinished" && !league && !tft && `${m.won}–${m.lost}`}
                        </b>
                        <span className="who" title={played}>
                          {icons[m.agent] && <img src={icons[m.agent]} alt="" />}
                          {(tft || game === "siege" || game === "cs2") && first ? (
                            <>
                              {first} <span className="muted">{played || m.mode}</span>
                            </>
                          ) : (
                            <>
                              {played} <span className="muted">{m.map && `on ${m.map}`}{m.mode && ` · ${m.mode}`}</span>
                            </>
                          )}
                        </span>
                        {league ? (
                          <span className="muted" title="Minions and monsters killed">{m.cs == null ? "" : `${m.cs} CS`}</span>
                        ) : (
                          <span className="muted" title={`Share of your ${game === "siege" ? "kills" : "hits"} that were headshots`}>{m.hs == null ? "" : `${m.hs}% HS`}</span>
                        )}
                        <span title={`Kills / deaths${m.kda.length > 2 ? " / assists" : ""}`}>{m.kda.join("/")}</span>
                        <span className="muted">{new Date(m.startedMs).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}</span>
                        <span className="muted">{mine.length > 0 && `${mine.length} clip${mine.length === 1 ? "" : "s"}`}</span>
                        {/* The whole row opens it; this is the way in by keyboard (its click reaches the row). */}
                        <button className="stats-open" aria-expanded={isOpen} aria-label={`${played || m.map || "Match"}, ${how || "result not known"}: the match`}>
                          <Icon name="chevron" size={16} />
                        </button>
                      </div>
                      {isOpen && <Board game={game} id={m.id} clips={mine} onOpen={onOpen} />}
                    </div>
                  );
                })}
              </section>
            );
          })}
          {rows.length > shown && (
            <button className="btn" style={{ alignSelf: "center" }} onClick={() => setShown(shown + PAGE)}>
              Show more matches
            </button>
          )}
          <p className="muted">{GAMES[game].from}</p>
        </>
      )}
    </div>
  );
}
