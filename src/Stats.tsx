import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, ClipFile, errText, ValorantStat } from "./api";
import { HoverPreview } from "./ClipPreview";
import { isValorant } from "./Streamers";
import { best, byDay, clipsByMatch, lastDays, totals } from "./valStats";
import "./Stats.css";

const PAGE = 20;
/** Kept while you're on other pages, so coming back from a clip finds the page as you left it. */
const memory = { rows: null as ValorantStat[] | null, shown: PAGE, open: "", top: 0 };

const dayName = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: "long", day: "numeric", year: new Date(ms).getFullYear() === new Date().getFullYear() ? undefined : "numeric" });

function Best({ title, list, icons }: { title: string; list: ReturnType<typeof best>; icons?: Record<string, string> }) {
  return (
    <section className="stats-card">
      <table className="stats-best">
        <thead>
          <tr>
            <th scope="col">{title}</th>
            <td />
            <th scope="col">Win</th>
            <th scope="col">K/D</th>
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
                  <i style={{ width: `${x.win ?? 0}%` }} />
                </span>
              </td>
              <td>{x.win == null ? "–" : `${x.win}%`}</td>
              <td>{x.kd}</td>
              <td className="muted">{x.games}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

/** Your Valorant matches added up, then the matches themselves with their clips. */
export function StatsPage({ clips, onOpen }: { clips: ClipFile[] | null; onOpen: (path: string) => void }) {
  const [rows, setRows] = useState(memory.rows);
  const [err, setErr] = useState("");
  const [shown, setShown] = useState(memory.shown);
  const [open, setOpen] = useState(memory.open);
  const [icons, setIcons] = useState<Record<string, string>>({});
  const page = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let alive = true;
    api
      .valorantStats()
      .then((r) => alive && setRows((memory.rows = r)))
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
  const agents = useMemo(() => [...new Set((rows ?? []).map((r) => r.agent))].sort().join("|"), [rows]);
  useEffect(() => {
    if (!agents) return;
    let alive = true;
    api
      .agentIcons("valorant", agents.split("|"))
      .then((m) => alive && setIcons(m))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [agents]);
  const all = useMemo(() => totals(rows ?? []), [rows]);
  const days = useMemo(() => lastDays(rows ?? []), [rows]);
  const matchClips = useMemo(() => clipsByMatch(rows ?? [], (clips ?? []).filter(isValorant)), [rows, clips]);
  const dayTotals = useMemo(() => new Map(byDay(rows ?? []).map(([d, l]) => [d, totals(l)])), [rows]);
  const top = Math.max(1, ...days.flatMap((d) => [d.won, d.lost]));

  return (
    <div className="page stats-page" ref={page} onScroll={(e) => (memory.top = e.currentTarget.scrollTop)}>
      <div className="toolbar">
        <h1>Stats</h1>
        <span className="muted">Valorant</span>
      </div>
      {err && <p className="err-text">{err}</p>}
      {rows && !rows.length && <p className="muted">No matches yet. Hindsight adds your Valorant matches here when it looks up the match of a clip.</p>}
      {rows && rows.length > 0 && (
        <>
          <div className="stats-tiles">
            {[
              ["Win rate", all.win == null ? "–" : `${all.win}%`, `${all.won} won, ${all.lost} lost`],
              ["K/D", all.kd, `${all.games} match${all.games === 1 ? "" : "es"}`],
              ["Headshots", all.hs == null ? "–" : `${all.hs}%`, "average per match"],
              ["Combat score", String(all.acs), "average per round"],
            ].map(([name, value, sub]) => (
              <div key={name} className="stats-card">
                <span className="muted">{name}</span>
                <b>{value}</b>
                <span className="muted">{sub}</span>
              </div>
            ))}
          </div>
          <section className="stats-card">
            <div className="stats-head">
              <span>Wins and losses by day</span>
              <span className="muted stats-key">
                <i className="won" /> Won <i className="lost" /> Lost
              </span>
            </div>
            <div className="stats-days">
              {days.map((d) => (
                <div key={d.day} title={`${dayName(d.day)}: ${d.won} won, ${d.lost} lost`} role="img" aria-label={`${dayName(d.day)}: ${d.won} won, ${d.lost} lost`}>
                  <span className="up">
                    <i className="won" style={{ height: `${(100 * d.won) / top}%` }} />
                  </span>
                  <span className="down">
                    <i className="lost" style={{ height: `${(100 * d.lost) / top}%` }} />
                  </span>
                  <small className="muted">{new Date(d.day).getDate()}</small>
                </div>
              ))}
            </div>
          </section>
          <div className="stats-two">
            <Best title="Best agents" list={best(rows, "agent")} icons={icons} />
            <Best title="Best maps" list={best(rows, "map")} />
          </div>
          <h2>Matches</h2>
          {byDay(rows.slice(0, shown)).map(([day, list]) => {
            const t = dayTotals.get(day)!;
            return (
              <section key={day}>
                <h3 className="stats-day">
                  {dayName(day)}{" "}
                  <span className="muted">
                    · {t.won} won, {t.lost} lost · K/D {t.kd}
                  </span>
                </h3>
                {list.map((m) => {
                  const mine = matchClips[m.id] ?? [];
                  const how = m.won > m.lost ? "Won" : m.won < m.lost ? "Lost" : "Draw";
                  return (
                    <div key={m.id} className={`stats-match ${how.toLowerCase()}`}>
                      <div className="stats-row">
                        <b>
                          {how} {m.won}–{m.lost}
                        </b>
                        <span className="who">
                          {icons[m.agent] && <img src={icons[m.agent]} alt="" />}
                          {m.agent} <span className="muted">on {m.map}{m.mode && ` · ${m.mode}`}</span>
                        </span>
                        <span className="muted" title="Share of your hits that were headshots">{m.hs == null ? "" : `${m.hs}% HS`}</span>
                        <span title="Kills / deaths / assists">{m.kda.join("/")}</span>
                        <span className="muted">{new Date(m.startedMs).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}</span>
                        <span>
                          {mine.length === 1 && (
                            <button className="btn small" data-path={mine[0].path} onClick={() => onOpen(mine[0].path)}>
                              1 clip
                            </button>
                          )}
                          {mine.length > 1 && (
                            <button className="btn small" aria-expanded={open === m.id} onClick={() => setOpen(open === m.id ? "" : m.id)}>
                              {mine.length} clips
                            </button>
                          )}
                        </span>
                      </div>
                      {mine.length > 1 && open === m.id && (
                        <div className="stats-clips">
                          {mine.map((c) => (
                            <div key={c.path} data-path={c.path}>
                              <HoverPreview path={c.path} modified={c.modified} className="coll-thumb" onOpen={() => onOpen(c.path)} />
                            </div>
                          ))}
                        </div>
                      )}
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
          <p className="muted">From the matches Hindsight looked up for your clips, on all your accounts. Deathmatch isn't counted.</p>
        </>
      )}
    </div>
  );
}
