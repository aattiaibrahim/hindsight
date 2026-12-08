/** Streamers in your Valorant matches (streamers.rs): the setup in Settings → Streamers,
 *  the "In this match" panel in the editor, and the badge on clip cards. */
import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, ClipFile, errText, RiotRegion, Settings, StreamersFound } from "./api";
import { Icon } from "./icons";
import { Select } from "./Select";

type Toggle = (p: { label: string; checked: boolean; onChange: (v: boolean) => void }) => React.ReactElement;

const REGIONS: [RiotRegion, string][] = [
  ["na", "North America"],
  ["eu", "Europe"],
  ["ap", "Asia Pacific"],
  ["kr", "Korea"],
  ["br", "Brazil"],
  ["latam", "Latin America"],
];

/** A Valorant clip (its game folder): its match comes from HenrikDev. */
export const isValorant = (c: ClipFile | undefined | null) => !!c && c.folder.toLowerCase().replace(/[^a-z]/g, "") === "valorant";
/** A Rainbow Six Siege clip ("Tom Clancy's Rainbow Six Siege", "Rainbow Six Siege", "R6"…):
 *  its match comes from Siege's replays on this PC. */
export const isSiege = (c: ClipFile | undefined | null) => {
  const k = c ? c.folder.toLowerCase().replace(/[^a-z0-9]/g, "") : "";
  return k.includes("rainbowsix") || k === "r6" || k === "r6s" || k === "r6siege";
};

/** A clip's time on the wall clock: it ends when it was saved. Without its length, the
 *  replay buffer's longest (2 minutes) is near enough to find its match. */
export const clipSpan = (c: ClipFile, duration?: number): [number, number] => [c.modified - Math.round((duration && duration > 0 ? duration : 120) * 1000), c.modified];

const fmt = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export function StreamerSettings({ s, set, Toggle, hidden, onError }: { s: Settings; set: (p: Partial<Settings>) => void; Toggle: Toggle; hidden?: boolean; onError: (m: string) => void }) {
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
    if (!hidden) lookForSiege();
  }, [hidden, lookForSiege]);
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
  // Typed into a draft and saved when you pause (or leave the box), not every key.
  const [riot, setRiot] = useState(s.riotId ?? "");
  const riotTimer = useRef(0);
  const riotNow = useRef(riot);
  useEffect(() => {
    if (!riotTimer.current) setRiot((riotNow.current = s.riotId ?? ""));
  }, [s.riotId]);
  const saveRiot = () => {
    if (!riotTimer.current) return;
    clearTimeout(riotTimer.current);
    riotTimer.current = 0;
    set({ riotId: riotNow.current });
  };
  const typeRiot = (v: string) => {
    setRiot((riotNow.current = v));
    clearTimeout(riotTimer.current);
    riotTimer.current = window.setTimeout(saveRiot, 400);
  };
  const saveRiotRef = useRef(saveRiot);
  saveRiotRef.current = saveRiot;
  useEffect(() => () => saveRiotRef.current(), []);
  const riotOk = /^.+#.+$/.test(riot.trim());
  return (
    <section className="group" hidden={hidden}>
      <h2>Streamers</h2>
      <label className="setting">
        <span>
          Find streamers in your matches
          <small>
            Valorant and Rainbow Six Siege.
            When a Twitch streamer was in the match, your clip shows it, with a link to their broadcast at that moment. It looks after
            you close the game, never while you play.
          </small>
        </span>
        <Toggle label="Find streamers in your matches" checked={!!s.streamers} onChange={(v) => set({ streamers: v })} />
      </label>
      <div className="setting">
        <span>
          Twitch
          <small>
            {have.twitch
              ? "Signed in. Hindsight only looks up channels and their past broadcasts."
              : code
                ? `Enter ${code.code} on the Twitch page that just opened (or go to ${code.url}).`
                : "Sign in once so Hindsight can look up channels and their past broadcasts. You enter a code on twitch.tv; no password goes through Hindsight."}
          </small>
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
      <h3 className="streamer-game">Valorant</h3>
      <div className="setting" data-off={!s.streamers || undefined}>
        <span>
          Your Riot ID
          <small>As it shows in Valorant, with the tag: Name#TAG.</small>
        </span>
        <div className="row" style={{ gap: 8, flexWrap: "nowrap" }}>
          <input className="text-input" style={{ width: 180 }} placeholder="Name#TAG" value={riot} onChange={(e) => typeRiot(e.target.value)} onBlur={saveRiot} aria-label="Riot ID" />
          <Select className="select" value={s.riotRegion ?? "na"} onChange={(e) => set({ riotRegion: e.target.value as RiotRegion })} aria-label="Region">
            {REGIONS.map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </Select>
        </div>
      </div>
      <div className="setting stack-setting">
        <span>
          HenrikDev API key
          <small>
            Your matches come from HenrikDev's free Valorant API (unofficial, not made by Riot). Get a key: join HenrikDev's Discord,
            then open the dashboard, choose <b>API Keys</b> and <b>Generate New Key</b>. It's stored encrypted on this PC.
          </small>
        </span>
        {have.henrikKey ? (
          <div className="row" style={{ gap: 8 }}>
            <span className="src-tag ok with-icon">
              <Icon name="check" size={12} />
              Key saved
            </span>
            <span style={{ flex: 1 }} />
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
      {s.streamers && (!riotOk || !have.henrikKey || !have.twitch) && (
        <p className="muted" style={{ margin: 0, fontSize: 12 }}>
          For Valorant, still needed: {[!riotOk && "your Riot ID", !have.henrikKey && "a HenrikDev key", !have.twitch && "Twitch sign-in"].filter(Boolean).join(", ")}.
        </p>
      )}
      <h3 className="streamer-game">Rainbow Six Siege</h3>
      <div className="setting" data-off={!s.streamers || undefined}>
        <span>
          Siege's match replays
          <small>
            {siege === null
              ? "Looking for them…"
              : siege.matches > 0
                ? `Found ${siege.matches} saved match${siege.matches === 1 ? "" : "es"} in ${siege.folder}. Only the player list at the start of each replay is read, on this PC: nothing is sent anywhere.`
                  + " A clip can only be checked while its match's replay is still here (Siege keeps your recent ones), so older clips show no streamers."
                  + " Kill times (\"you killed them at 0:31\") are Valorant only."
                : "No replays found. Turn on Match Replay in Siege (Options → Gameplay), play a match, then check again. Only the player list at the start of each replay is read, on this PC."}
          </small>
        </span>
        {siege && siege.matches > 0 ? (
          <span className="src-tag ok with-icon" style={{ flex: "none", whiteSpace: "nowrap" }}>
            <Icon name="check" size={12} />
            Ready
          </span>
        ) : (
          <button className="btn small" disabled={siege === null} onClick={lookForSiege}>
            Check again
          </button>
        )}
      </div>
      <p className="muted" style={{ margin: 0, fontSize: 12 }}>
        Finds streamers whose game name is their Twitch name, with the broadcast still saved (Twitch keeps them 7 to 60 days). A streamer
        who plays under another name isn't found, and names hidden with Valorant's streamer mode stay hidden.
      </p>
    </section>
  );
}

/** The editor's "In this match" panel for a Valorant or Siege clip. */
export function StreamersPanel({ clip, duration, settings }: { clip: ClipFile | undefined; duration: number; settings: Settings | null }) {
  const siege = isSiege(clip);
  const on = !!settings?.streamers && (isValorant(clip) || siege) && duration > 0;
  const [state, setState] = useState<{ found?: StreamersFound | null; err?: string; busy?: boolean }>({});
  useEffect(() => {
    if (!on || !clip) return;
    let alive = true;
    const [a, b] = clipSpan(clip, duration);
    // What's known first (no waiting), then a look-up for what isn't.
    setState({ busy: true });
    api
      .streamersForClip(a, b, false, siege)
      .then((f) => alive && f && setState({ found: f, busy: true }))
      .catch(() => {})
      .then(() => api.streamersForClip(a, b, true, siege))
      .then((f) => alive && setState({ found: f }))
      .catch((e) => alive && setState((s) => ({ found: s.found, err: errText(e) })));
    return () => {
      alive = false;
    };
  }, [on, clip?.path, clip?.modified, duration]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!on) return null;
  const f = state.found;
  return (
    <div className="streamers-panel">
      <div className="label">In this match{f?.map ? ` · ${f.map}` : ""}</div>
      {state.busy && !f && <small className="muted">Looking up the match…</small>}
      {!state.busy && f === null && !state.err && (
        <small className="muted">
          {siege ? "No saved Siege replay covers this clip. Siege keeps only your recent matches' replays, so older clips can't be checked." : "No match found for this clip."}
        </small>
      )}
      {state.err && !f?.streamers.length && <small className="muted">{state.err}</small>}
      {f && f.twitchNeeded && <small className="muted">Sign in to Twitch in Settings → Streamers to check the players.</small>}
      {f && !f.twitchNeeded && (
        <div className="stack">
          {f.streamers.map((p) => (
            <div key={p.login} className="streamer-row">
              <span className="streamer-av" aria-hidden="true">
                {p.display.slice(0, 2).toUpperCase()}
              </span>
              <span className="streamer-who">
                <span>
                  {p.display} <span className="muted">· {p.ally ? "your team" : "enemy"}{p.agent ? ` · ${p.agent}` : ""}</span>
                </span>
                <small className="muted">
                  {p.killAt != null ? (p.youKilled ? `You killed them at ${fmt(p.killAt)} in this clip` : `They killed you at ${fmt(p.killAt)} in this clip`) : "Streaming this match"}
                </small>
              </span>
              {p.vod && (
                <button className="btn small" onClick={() => openUrl(p.vod!).catch(() => {})} title="Opens their past broadcast on Twitch at this moment">
                  <Icon name="live" size={13} /> {p.killAt != null ? `Their view at ${fmt(p.killAt)}` : "Their view"}
                </button>
              )}
            </div>
          ))}
          <small className="muted">
            {f.streamers.length ? `${f.others} other${f.others === 1 ? "" : "s"} weren't streaming, or hid their names.` : `No streamers found among the ${f.others} other players.`}
            {state.busy ? " Checking…" : ""}
          </small>
        </div>
      )}
    </div>
  );
}

/** For the clip lists: streamer names per Valorant and Siege clip, from what's already known, after
 *  looking up the last three days' clips (once per list, never while a game is running). */
export function useStreamerBadges(clips: ClipFile[] | null, on: boolean) {
  const [badges, setBadges] = useState<Record<string, string[]>>({});
  const looked = useRef(false);
  useEffect(() => {
    if (!on || !clips) return;
    let alive = true;
    const vals = clips.filter(isValorant).slice(0, 3000);
    const sieges = clips.filter(isSiege).slice(0, 3000);
    const load = () =>
      api
        .streamerBadges(
          vals.map((c) => [c.path, ...clipSpan(c)] as [string, number, number]),
          sieges.map((c) => [c.path, ...clipSpan(c)] as [string, number, number]),
        )
        .then((b) => alive && setBadges(b))
        .catch(() => {});
    load();
    if (!looked.current) {
      looked.current = true;
      const since = Date.now() - 3 * 86_400_000;
      const recent = vals.filter((c) => c.modified >= since).slice(0, 60);
      const recentSiege = sieges.filter((c) => c.modified >= since).slice(0, 60);
      if (recent.length || recentSiege.length)
        api
          .streamersRefresh(
            recent.map((c) => clipSpan(c)),
            recentSiege.map((c) => clipSpan(c)),
          )
          .catch(() => {})
          .then(load);
    }
    return () => {
      alive = false;
    };
  }, [clips, on]);
  return on ? badges : {};
}
