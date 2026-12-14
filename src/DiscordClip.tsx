import { Check, Star } from "lucide-react";
import { useEffect, useState } from "react";
import { api, Settings, Upload } from "./api";
import { hostLabel, timeLeft, useUploads } from "./Share";
import { isMarked } from "./spoiler";
import { statusLink } from "./statusLink";
import { titleOf, useTitles } from "./titles";

/**
 * The clip button on your Discord status in a game: a clip you pick, your newest shared
 * one, or none (the default, so nothing is linked that you didn't choose).
 */
type Save = (p: Partial<Settings>) => void;
let save: Save | null = null;
/** Saving from a clip's Share box, done by App (it owns Settings). */
export const setDiscordClipSaver = (f: Save) => {
  save = f;
};

const nameOf = (path: string) => titleOf(path) || (path.split(/[\\/]/).pop() ?? path).replace(/\.\w+$/, "");
const picked = (s: Settings, links: Upload[]) => s.discordClip === "favorite" && links.some((u) => u.url === s.discordClipUrl);

/** In a clip's Share box, once it has a link anyone can open. */
export function DiscordClipStar({ path, links, settings }: { path: string; links: Upload[]; settings: Settings | null }) {
  const link = statusLink(links);
  if (!link || !settings || isMarked(path)) return null;
  const on = picked(settings, links);
  return (
    <button
      className="btn small"
      aria-pressed={on}
      title={on ? "Take it off your Discord status" : "Your Discord status links this clip while you play"}
      onClick={() => save?.(on ? { discordClip: "none", discordClipUrl: "" } : { discordClip: "favorite", discordClipUrl: link.url })}
    >
      <Star size={13} fill={on ? "currentColor" : "none"} aria-hidden="true" /> {on ? "On Discord" : "Show on Discord"}
    </button>
  );
}

function Thumb({ path }: { path: string }) {
  const [src, setSrc] = useState<string | null>(() => api.thumbNow(path));
  useEffect(() => {
    let live = true;
    api.thumbnail(path).then((u) => live && setSrc(u)).catch(() => {});
    return () => {
      live = false;
    };
  }, [path]);
  return <span className="dclip-thumb">{src && <img src={src} alt="" />}</span>;
}

/** Settings → Discord: your shared clips, to pick the one your status links. */
export function DiscordClipPicker({ s, set }: { s: Settings; set: Save }) {
  const { history } = useUploads();
  useTitles();
  const clips = Object.entries(history)
    .flatMap(([path, links]) => {
      const link = isMarked(path) ? null : statusLink(links);
      return link ? [{ path, link, on: picked(s, links) }] : [];
    })
    .sort((a, b) => b.link.at - a.link.at);
  const lost = !!s.discordClipUrl && !clips.some((c) => c.on);
  return (
    <div className="dclip">
      {clips.length === 0 ? (
        <small className="muted">No shared clips yet. Share one to Catbox, Litterbox or Streamable, then pick it here.</small>
      ) : (
        <>
          {(lost || !s.discordClipUrl) && (
            <small className="muted">{lost ? "The clip you picked can't be linked any more, so the button is hidden. Pick another." : "Pick a clip. Until then, no clip is linked."}</small>
          )}
          <div className="dclip-list" role="radiogroup" aria-label="Favorite clip">
            {clips.map(({ path, link, on }) => {
              const left = timeLeft(link);
              return (
                <button key={path} type="button" role="radio" aria-checked={on} className={`dclip-row${on ? " on" : ""}`} onClick={() => set({ discordClipUrl: link.url })}>
                  <Thumb path={path} />
                  <span>
                    <strong>{nameOf(path)}</strong>
                    <small>
                      {hostLabel(link.host)}
                      {left ? ` · link runs out in ${left}` : ""}
                    </small>
                  </span>
                  {on && <Check size={16} aria-hidden="true" />}
                </button>
              );
            })}
          </div>
        </>
      )}
    </div>
  );
}
