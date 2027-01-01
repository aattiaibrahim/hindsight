import { CSSProperties, ReactNode, useEffect, useState } from "react";
import { Map as MapIcon, MousePointer2, Music } from "lucide-react";
import { fmtReplayLength, Monitor, monitorLabel, Settings } from "./api";
import afterEffects from "../docs/discord-aftereffects.png";
import { GameIcon } from "./GameIcon";
import { Icon } from "./icons";
import { NavIcon, NavIconName } from "./navIcons";

/**
 * Small pictures of what a setting changes, drawn under it. They follow the setting as it
 * is now. Decoration: each setting's own words say the same, so they're hidden from
 * screen readers and from Settings search.
 */

/** Is Hindsight's window in front? Behind a game nothing here moves, so it costs nothing. */
function useInFront() {
  const [front, setFront] = useState(() => document.hasFocus());
  useEffect(() => {
    const on = () => setFront(true);
    const off = () => setFront(false);
    window.addEventListener("focus", on);
    window.addEventListener("blur", off);
    return () => {
      window.removeEventListener("focus", on);
      window.removeEventListener("blur", off);
    };
  }, []);
  return front;
}

function Preview({ note, children }: { note?: ReactNode; children: ReactNode }) {
  const front = useInFront();
  return (
    <div className={`set-preview${front ? "" : " still"}`} aria-hidden="true">
      {children}
      {note && <span className="pv-note">{note}</span>}
    </div>
  );
}

const pct = (n: number) => `${n * 100}%`;

/** Two saves, one soon after the other: does the second repeat what the first has? */
export function RepeatPreview({ noRepeat, seconds }: { noRepeat: boolean; seconds: number }) {
  // The second save comes 40% of a replay later.
  const all = 1.4;
  const bar = (from: number, to: number): CSSProperties => ({ left: pct(from / all), width: pct((to - from) / all) });
  return (
    <Preview note={noRepeat ? "The second clip starts where the first one ended." : `Both clips are ${fmtReplayLength(seconds)} long, so they share a part.`}>
      <div className="pv-time">
        <div className="pv-lane"><span className="pv-bar" style={bar(0, 1)}>First clip</span></div>
        <div className="pv-lane"><span className="pv-bar two" style={bar(noRepeat ? 1 : 0.4, all)}>Second</span></div>
      </div>
    </Preview>
  );
}

/** A dot crossing the screen in as many steps as the frame rate gives it. Moves while pointed
 *  at: that works with animations off too, where the movement is still the whole point. */
export function FpsPreview({ fps }: { fps: number }) {
  const lanes = fps === 30 ? [30, 60] : [30, fps];
  return (
    <Preview note="Point here to see how smoothly things move. Your screen can't show more than its own refresh rate.">
      <div className="pv-fps">
        {lanes.map((f) => (
          <div key={f} className={`pv-fps-lane${f === fps ? " on" : ""}`}>
            <span>{f} fps</span>
            <i><b style={{ "--steps": Math.round(f * 1.6) } as CSSProperties} /></i>
          </div>
        ))}
      </div>
    </Preview>
  );
}

/** Your screens as Windows has them placed, with the recorded one lit. */
export function MonitorsPreview({ monitors, mode, fixed }: { monitors: Monitor[]; mode: Settings["monitorMode"]; fixed?: Monitor }) {
  if (monitors.length < 2) return null;
  const left = Math.min(...monitors.map((m) => m.x)), top = Math.min(...monitors.map((m) => m.y));
  const w = Math.max(...monitors.map((m) => m.x + m.width)) - left, h = Math.max(...monitors.map((m) => m.y + m.height)) - top;
  const main = monitors.find((m) => m.primary) ?? monitors[0];
  const lit = mode === "fixed" ? (fixed ?? main) : main;
  return (
    <Preview note={mode === "cursor" ? "Records whichever screen your cursor is on." : `Records ${monitorLabel(lit)}.`}>
      <div className="pv-screens" style={{ aspectRatio: `${w} / ${h}`, width: Math.min(300, (110 * w) / h) }}>
        {monitors.map((m) => (
          <span
            key={m.name}
            className={mode === "cursor" ? "maybe" : m === lit ? "on" : ""}
            style={{ left: pct((m.x - left) / w), top: pct((m.y - top) / h), width: pct(m.width / w), height: pct(m.height / h) }}
          >
            {mode === "cursor" ? m === main && <MousePointer2 size={16} /> : m === lit && <Icon name="record" size={16} />}
          </span>
        ))}
      </div>
    </Preview>
  );
}

/** What ends up in a clip on top of the game. */
export function ScreenPreview({ cursor, gameOnly, hideAway }: { cursor: boolean; gameOnly: boolean; hideAway: boolean }) {
  return (
    <Preview>
      <div className="pv-pair wide">
        <figure>
          <span className="pv-screen">
            {!gameOnly && <span className="pv-toast"><i />New message</span>}
            {cursor && <MousePointer2 className="pv-cursor" size={16} />}
          </span>
          <figcaption>{`In your clip: the game${cursor ? ", your cursor" : ""}${gameOnly ? "" : ", and anything on top of it"}`}</figcaption>
        </figure>
        <figure>
          {gameOnly || hideAway ? <span className="pv-screen" /> : (
            <span className="pv-screen paused">
              <span className="pv-window"><i /><i /><i /></span>
            </span>
          )}
          <figcaption>{`If you alt-tab to something else: ${gameOnly ? "clips still show only the game" : hideAway ? "clips freeze on the game's last picture" : "clips show whatever is on your screen"}`}</figcaption>
        </figure>
      </div>
    </Preview>
  );
}

/** Your mic before and after its background noise is removed. */
export function NoisePreview({ level }: { level: "off" | "some" | "most" }) {
  if (level === "off") return null;
  const bars = (quiet: number, noisy: boolean) =>
    Array.from({ length: 32 }, (_, i) => {
      const voice = (i > 4 && i < 12) || (i > 18 && i < 27);
      return <u key={i} className={noisy && !voice ? "noise" : undefined} style={{ height: voice ? pct(0.4 + ((i * 37) % 11) / 18) : pct(quiet) }} />;
    });
  return (
    <Preview>
      <div className="pv-tracks pv-noise">
        <div><span><b>Before</b> noise between your words</span><i>{bars(0.3, true)}</i></div>
        <div><span><b>After</b> {level === "most" ? "just your voice" : "much quieter between them"}</span><i>{bars(level === "most" ? 0.06 : 0.14, false)}</i></div>
      </div>
    </Preview>
  );
}

/** The tracks a clip saved in a game gets, and what's on each. */
export function TracksPreview({ s }: { s: Settings }) {
  const tracks: [string, string][] = [];
  if (s.desktopAudio) {
    const apart = s.splitApps;
    tracks.push(["Desktop audio", ["the game", !s.discordTrack && !apart && "Discord", !apart && "music, browser"].filter(Boolean).join(", ")]);
  }
  if (s.micEnabled) tracks.push(["Microphone", s.micMono ? "your voice, in both ears" : "your voice"]);
  if (s.desktopAudio && s.discordTrack) tracks.push(["Discord audio", "your friends"]);
  if (s.desktopAudio && s.splitApps) {
    if (!s.discordTrack) tracks.push(["Discord", "your friends"]);
    tracks.push(["Spotify", "your music"]);
  }
  return (
    <Preview note={tracks.length > 1 ? "Each one is saved separately, so in Studio you can turn one down or mute it and keep the rest." : null}>
      <span className="pv-head">{tracks.length ? "Sounds in your clips" : "Your clips have no sound"}</span>
      {tracks.length > 0 && (
        <div className="pv-tracks">
          {tracks.map(([name, what], i) => (
            <div key={name}>
              <span><b>{name}</b> {what}</span>
              <i>{Array.from({ length: 44 }, (_, k) => <u key={k} style={{ height: pct(0.25 + 0.7 * Math.abs(Math.sin(k * (0.7 + i * 0.37) + i * 2) * Math.cos(k * 0.23 + i))) }} />)}</i>
            </div>
          ))}
        </div>
      )}
    </Preview>
  );
}

/** Studio as a clip opens in it. */
export function StudioPreview({ tools, audio }: { tools: boolean; audio: boolean }) {
  return (
    <Preview note="Studio, when a clip opens.">
      <div className={`pv-studio${tools ? " tools" : ""}`}>
        <span className="pv-video"><Icon name="clips" size={18} /></span>
        {tools && <span className="pv-side"><i /><i /><i /></span>}
        <span className="pv-line" />
        {audio && <span className="pv-audio"><i /><i /></span>}
      </div>
    </Preview>
  );
}

/** A clip under the mouse, and the Live page while a game is open. */
export function PlayingPreview({ hover, pause }: { hover: boolean; pause: boolean }) {
  return (
    <Preview>
      <div className="pv-pair">
        <figure>
          <span className="pv-screen small">
            {hover && <span className="pv-progress"><i /></span>}
            <MousePointer2 className="pv-cursor" size={16} />
          </span>
          <figcaption>{hover ? "Pointing at a clip plays it" : "Pointing at a clip does nothing"}</figcaption>
        </figure>
        <figure>
          <span className={`pv-screen small${pause ? " paused" : ""}`}>{pause && <Icon name="game" size={18} />}</span>
          <figcaption>{pause ? "Live preview stops in a game" : "Live preview keeps running in a game"}</figcaption>
        </figure>
      </div>
    </Preview>
  );
}

const NAV: [NavIconName, string, string][] = [["clips", "Clips", "#2f86e6"], ["collections", "Collections", "#5b6ee1"], ["montage", "Montage", "#a356cc"], ["look", "Review", "#e08e1a"]];

export function SidebarPreview({ iconsOnly, icons }: { iconsOnly: boolean; icons: NonNullable<Settings["iconStyle"]> }) {
  const look = (tile: string): CSSProperties =>
    icons === "tiles" ? { background: tile, color: "#fff" } : { color: icons === "color" ? tile : icons === "accent" ? "var(--accent-ink)" : "inherit" };
  return (
    <Preview>
      <div className="pv-app">
        <div className="pv-nav">
          {NAV.map(([icon, label, tile], i) => (
            <span key={icon} className={i === 0 ? "on" : ""}>
              <i style={look(tile)}><NavIcon name={icon} size={14} /></i>
              {!iconsOnly && label}
            </span>
          ))}
        </div>
        <div className="pv-page">{Array.from({ length: 6 }, (_, i) => <i key={i} />)}</div>
      </div>
    </Preview>
  );
}

/** Moves the way everything in Hindsight does now: the app's own rules stop its slide too. */
export function MotionPreview() {
  const front = useInFront();
  const [there, setThere] = useState(false);
  useEffect(() => {
    if (!front) return;
    const t = setInterval(() => setThere((v) => !v), 1400);
    return () => clearInterval(t);
  }, [front]);
  return (
    <Preview>
      <div className="pv-motion"><i className={there ? "there" : ""} /></div>
    </Preview>
  );
}

/** Where an auto clip starts and ends around its kills. */
export function LeadPreview({ lead }: { lead: number }) {
  // Two kills 8 seconds apart; the clip ends 10 seconds after the last one.
  const first = 24, all = 46;
  return (
    <Preview note={`Two kills close together: a ${lead + 18} second clip.`}>
      <div className="pv-time kills">
        <div className="pv-lane"><span className="pv-bar" style={{ left: pct((first - lead) / all), width: pct((lead + 18) / all) }} /></div>
        {[first, first + 8].map((t) => <i key={t} className="pv-kill" style={{ left: pct(t / all) }} />)}
      </div>
    </Preview>
  );
}

/** Example matches, worded as discord_rpc.rs's `Playing`, `score` and `kd` have them. */
const MATCH: Record<string, { mode?: string; result: string; map?: string }> = {
  valorant: { mode: "Swiftplay", result: "Winning 3–2", map: "Ascent" },
  rainbowsixsiege: { result: "Winning 3–2 · K/D 1.5", map: "Clubhouse" },
  counterstrike2: { mode: "Competitive", result: "Winning 3–2 · K/D 1.5", map: "Mirage" },
};
const plain = (game: string) => game.toLowerCase().replace(/[^a-z0-9]/g, "");

/** Your Discord status as others see it. Follows `activity` in discord_rpc.rs. */
export function DiscordCard({ s, lastGame }: { s: Settings; lastGame?: string }) {
  const [when, setWhen] = useState<"game" | "adobe" | "no">("game");
  const playing = when === "game";
  const game = lastGame && MATCH[plain(lastGame)] ? lastGame : "VALORANT";
  const status = !!s.discordPresence, songs = !!s.discordListening;
  const cover = songs && !!s.discordListeningCovers;
  const match = s.discordMatchOn !== false ? MATCH[plain(game)] : undefined;
  let card: { head: string; title: string; lines: string[]; time: string; picture: ReactNode; corner?: ReactNode; buttons: string[] } | null = null;
  const badge = <Icon name="replay" size={13} />;
  const art = <span className="pv-cover"><Music size={15} /></span>;
  if (playing && status) {
    card = {
      head: "Playing",
      title: match ? [game, match.mode].filter(Boolean).join(" · ") : `${game} with Hindsight`,
      lines: [
        match ? match.result : `Clipping ${game}${songs ? " · 3 clips" : ""}`,
        songs ? "♪ Song title · Artist" : (match?.map ?? "3 clips saved this session"),
      ],
      time: songs ? "1:24" : "42:10",
      picture: <GameIcon name={game} size={64} />,
      corner: cover ? art : match?.map ? <MapIcon size={11} /> : badge,
      buttons: [s.discordClip === "favorite" ? "Watch my favorite clip" : s.discordClip === "newest" ? "Watch my last clip" : "", "Get Hindsight"].filter(Boolean),
    };
  } else if (when === "adobe" && status) {
    card = {
      head: "Playing",
      title: "After Effects",
      lines: [s.discordProject ? "Editing Summer montage" : "Editing a project", songs ? "♪ Song title · Artist" : "With Hindsight"],
      time: songs ? "1:24" : "42:10",
      picture: <img src={afterEffects} alt="" width={64} height={64} />,
      corner: cover ? art : badge,
      buttons: ["Get Hindsight"],
    };
  } else if (!playing && songs) {
    card = {
      head: "Listening to Spotify",
      title: "Song title",
      lines: ["Artist"],
      time: "1:24 / 3:02",
      picture: cover ? art : <Music size={30} />,
      corner: badge,
      buttons: ["Get Hindsight"],
    };
  } else if (!playing && status) {
    card = { head: "Playing", title: "Hindsight", lines: ["Browsing clips", "In the library"], time: "3:05", picture: <Icon name="replay" size={34} />, buttons: ["Get Hindsight"] };
  }
  return (
    <div className="set-preview">
      <div className="seg pv-when" role="radiogroup" aria-label="Preview your status">
        {([["game", "In a game"], ["adobe", "In After Effects"], ["no", "Neither"]] as const).map(([v, label]) => (
          <button key={label} type="button" role="radio" aria-checked={when === v} className={when === v ? "on" : ""} onClick={() => setWhen(v)}>
            {label}
          </button>
        ))}
      </div>
      <div aria-hidden="true">
        {card ? (
          <div className="pv-discord">
            <small>{card.head}</small>
            <div className="pv-discord-main">
              <span className="pv-art">
                {card.picture}
                {card.corner && <span className="pv-corner">{card.corner}</span>}
              </span>
              <span className="pv-lines">
                <b>{card.title}</b>
                {card.lines.map((l) => <span key={l}>{l}</span>)}
                <span className="pv-clock">{card.time}</span>
              </span>
            </div>
            {card.buttons.map((b) => <span key={b} className="pv-button">{b}</span>)}
          </div>
        ) : (
          <div className="pv-discord none">Nothing shows on your profile.</div>
        )}
        <span className="pv-note">An example of what others see on your profile.</span>
      </div>
    </div>
  );
}

/** The message your channel gets for a shared clip. */
export function DiscordPostPreview({ name, link }: { name: string; link: string }) {
  return (
    <Preview note="What your channel gets when you share a clip.">
      <div className="pv-post">
        <span className="pv-face"><Icon name="replay" size={15} /></span>
        <span className="pv-lines">
          <b>{name || "Hindsight"}</b>
          <span>VALORANT clip</span>
          {link && <span className="pv-link">{link}</span>}
          <span className="pv-screen small" />
        </span>
      </div>
    </Preview>
  );
}
