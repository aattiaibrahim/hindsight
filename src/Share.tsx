import { Select } from "./Select";
import { SettingLabel } from "./SettingLabel";
import { DiscordCard, DiscordPostPreview } from "./SettingPreviews";
import { useSmoothPct } from "./smoothPct";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useState } from "react";
import { api, CATBOX_LIMIT, errText, fmtSize, hostRefuses, Reach, PAUSED, Settings, Upload, UPLOAD_HOSTS, UploadHost, UploadProgress } from "./api";
import { ConfirmDialog } from "./ConfirmUpdate";
import { DiscordClipPicker, DiscordClipStar } from "./DiscordClip";
import { Icon } from "./icons";

/** Live upload progress for every clip, plus each clip's past links. */
export function useUploads() {
  const [progress, setProgress] = useState<Record<string, UploadProgress>>({});
  const [history, setHistory] = useState<Record<string, Upload[]>>({});
  const refresh = useCallback(() => {
    api.uploadHistory().then(setHistory).catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const un = listen<UploadProgress>("upload-progress", (e) => {
      const p = e.payload;
      setProgress((all) => {
        const next = { ...all, [p.path]: p };
        // Finished ones fade out of "in progress" after a moment.
        if (p.stage === "done" || p.stage === "error") {
          setTimeout(() => setProgress((a) => (a[p.path] === p ? (({ [p.path]: _, ...rest }) => rest)(a) : a)), 6000);
        }
        return next;
      });
      if (p.stage === "done") refresh();
    });
    // A clip was renamed: its links moved with it.
    const un2 = listen("uploads-changed", () => refresh());
    // Links run out over time: re-render once a minute so "time left" stays right.
    const tick = setInterval(() => setHistory((h) => ({ ...h })), 60_000);
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
      clearInterval(tick);
    };
  }, [refresh]);
  return { progress, history, refresh };
}

export function hostLabel(h: UploadHost) {
  return UPLOAD_HOSTS.find((x) => x.id === h)?.label ?? h;
}

/** `pct`: the upload's percentage as shown (useSmoothPct), instead of the raw one. */
export function progressText(p: UploadProgress, pct?: number | null) {
  if (p.stage === "preparing") return p.sound ? "Making the MP3…" : "Making a shareable MP4…";
  if (p.stage === "uploading") return p.total ? `Uploading ${pct ?? Math.floor((p.sent / p.total) * 100)}%` : "Uploading…";
  if (p.stage === "done") return "Link copied";
  return p.error ?? "Upload failed";
}

/** "2d 4h", "35 min", or null once it has run out. Permanent links: "". */
/** How long a link still works: "45 min", "23h 59m", "2d 4h"; `short` drops the second part ("23h"). */
export function timeLeft(u: Upload, now = Date.now(), short = false): string | null {
  if (u.expires == null) return "";
  const ms = u.expires - now;
  if (ms <= 0) return null;
  const min = Math.floor(ms / 60_000);
  if (min < 60) return `${Math.max(1, min)} min`;
  const h = Math.floor(min / 60);
  if (h < 24) return `${h}h ${min % 60 && !short ? `${min % 60}m` : ""}`.trim();
  return `${Math.floor(h / 24)}d ${h % 24 && !short ? `${h % 24}h` : ""}`.trim();
}

/** The newest link of a clip that still works, if any. */
export function liveLink(links: Upload[] | undefined): Upload | null {
  for (let i = (links?.length ?? 0) - 1; i >= 0; i--) if (timeLeft(links![i]) !== null) return links![i];
  return null;
}

/** `sound`: only its sound, as an MP3. */
export type ShareRequest = { path: string; host?: UploadHost; size?: number; sound?: boolean };

/** Asks before uploading (always: nothing uploads from one click), then uploads. Lives once in App. */
export function ShareConfirm({
  req,
  settings,
  onClose,
  onOpenSettings,
  onError,
}: {
  req: ShareRequest;
  settings: Settings;
  onClose: () => void;
  onOpenSettings: () => void;
  onError: (m: string) => void;
}) {
  const hosts = req.sound ? UPLOAD_HOSTS.filter((h) => h.id !== "streamable") : UPLOAD_HOSTS; // It only takes videos.
  // A clip too big for the chosen host starts on Litterbox instead.
  const [host, setHost] = useState<UploadHost>(() => {
    const h = req.host ?? settings.uploadHost;
    if (req.sound && h === "streamable") return "catbox";
    return hostRefuses(h, req.size, settings.catboxShrink) ? "litterbox" : h;
  });
  const refused = hostRefuses(host, req.size, settings.catboxShrink);
  const [have, setHave] = useState<{ discordWebhook: boolean; streamablePassword: boolean } | null>(null);
  const [reach, setReach] = useState<[UploadHost, Reach[]][] | null>(null);
  useEffect(() => {
    api.secretsSet().then(setHave).catch(() => {});
    api.checkSharing().then(setReach).catch(() => {});
  }, []);
  const name = req.path.split("\\").pop();
  const needsSetup = (host === "discord" && have && !have.discordWebhook) || (host === "streamable" && have && !have.streamablePassword);
  const problems = (reach?.find(([h]) => h === host)?.[1] ?? []).filter((r) => r.state !== "ok");
  const go = async () => {
    if (needsSetup) {
      onClose();
      onOpenSettings();
      return;
    }
    if (refused) return;
    onClose();
    api.uploadClip(req.path, host, req.sound).catch((e) => onError(errText(e)));
    if (req.sound) return; // Its host is only for this once.
    // The next share starts on this service (Settings shows it too), unless it was only
    // picked because the clip was too big for the usual one.
    const usual = req.host ?? settings.uploadHost;
    if (host !== settings.uploadHost && !(host === "litterbox" && hostRefuses(usual, req.size, settings.catboxShrink)))
      api.getSettings().then((s) => api.setSettings({ ...s, uploadHost: host })).catch(() => {});
  };
  return (
    <ConfirmDialog
      title={req.sound ? `Share only the sound of “${name}”?` : `Share “${name}”?`}
      confirmLabel={needsSetup ? "Set it up…" : `Upload to ${hostLabel(host)}`}
      onConfirm={go}
      onCancel={onClose}
    >
      <label className="setting" style={{ borderTop: 0, minHeight: 0 }}>
        <span>Upload to</span>
        <Select className="select" value={host} onChange={(e) => setHost(e.target.value as UploadHost)}>
          {hosts.map((h) => (
            <option key={h.id} value={h.id} disabled={!!hostRefuses(h.id, req.size, settings.catboxShrink)}>
              {h.label}
              {hostRefuses(h.id, req.size, settings.catboxShrink) ? " (too big)" : ""}
            </option>
          ))}
        </Select>
      </label>
      <ul className="modal-list wrap">
        {refused && <li className="err-text">{refused}</li>}
        {shrinks(host, req.size, settings.catboxShrink) && <li>{shrinks(host, req.size, settings.catboxShrink)}</li>}
        {req.sound ? (
          <>
            <li>Hindsight makes an MP3 with all the clip's sound, uploads it, and copies the link. The video isn't sent.</li>
            <li>{{ catbox: "Catbox keeps it.", litterbox: "Litterbox deletes it after a while.", discord: "It's posted in your Discord channel.", streamable: "" }[host]} Hindsight doesn't keep this link, so paste it somewhere.</li>
          </>
        ) : (
          <>
            <li>{UPLOAD_HOSTS.find((h) => h.id === host)?.hint}</li>
            <li>Hindsight prepares an MP4 for sharing, uploads it, and copies the link. Discord previews depend on the hosting service and Discord.</li>
          </>
        )}
        {host === "catbox" && settings.catboxFallback && <li>If Catbox fails, it goes to Litterbox instead (Settings → Connections).</li>}
        {host === "catbox" && !req.sound && <li>If a Catbox preview fails, try the Discord webhook option to upload the clip directly to your channel. It compresses the clip to fit.</li>}
        <li>Anyone who has the link can {req.sound ? "listen to it" : "watch the clip"}.</li>
        {needsSetup && (
          <li className="err-text">
            {host === "discord" ? "Add a Discord webhook first (Settings → Connections → Discord)." : "Add your Streamable account first (Settings → Connections → Share links)."}
          </li>
        )}
        {problems.map((p) => (
          <li key={p.host} className="err-text">
            {p.state === "blocked"
              ? `Your network blocks ${p.host} (an ad-blocker like Pi-hole or AdGuard), so it won't work on this Wi-Fi.`
              : p.state === "webhook"
                ? p.host
                : `This PC can't reach ${p.host} right now.`}
          </li>
        ))}
      </ul>
    </ConfirmDialog>
  );
}

/** Studio's Share box: pick a service, upload, copy or open the link. */
export function SharePanel({
  path,
  size,
  settings,
  progress,
  links,
  onShare,
  hasSound,
}: {
  path: string;
  size?: number;
  settings: Settings | null;
  progress: UploadProgress | undefined;
  links: Upload[] | undefined;
  onShare: (r: ShareRequest) => void;
  hasSound: boolean;
}) {
  const [host, setHost] = useState<UploadHost>(settings?.uploadHost ?? "catbox");
  const [copied, setCopied] = useState(false);
  useEffect(() => setHost(settings?.uploadHost ?? "catbox"), [settings?.uploadHost]);
  const busy = progress && (progress.stage === "preparing" || progress.stage === "uploading");
  const refused = hostRefuses(host, size, settings?.catboxShrink);
  const last = liveLink(links);
  const left = last ? timeLeft(last) : null;
  const copy = (url: string) =>
    api.copyText(url).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    });
  const sentPct = useSmoothPct(progress?.stage === "uploading" && progress.total ? (progress.sent / progress.total) * 100 : null);
  const pct = sentPct ?? (progress?.stage === "preparing" ? 4 : 0);
  return (
    <div className="share-box">
      {/* Wraps: when the panel is narrow the button gets its own line, at full width, instead of being cut short. */}
      <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
        <Select className="select" value={host} onChange={(e) => setHost(e.target.value as UploadHost)} aria-label="Upload to" disabled={!!busy}>
          {UPLOAD_HOSTS.map((h) => (
            <option key={h.id} value={h.id}>
              {h.label}
            </option>
          ))}
        </Select>
        <button className="btn primary" style={{ flex: "1 1 190px" }} disabled={!!busy || !!refused} onClick={() => onShare({ path, host, size })}>
          {busy ? progressText(progress!, sentPct) : "Upload & copy link"}
        </button>
      </div>
      {busy && (
        <div className="upload-bar" aria-hidden="true">
          <i style={{ width: `${pct}%` }} />
        </div>
      )}
      {refused && !busy && <small className="err-text">{refused}</small>}
      {!busy && shrinks(host, size, settings?.catboxShrink) && <small className="muted">{shrinks(host, size, settings?.catboxShrink)}</small>}
      {progress?.stage === "error" && <small className="err-text">{progress.error}</small>}
      {progress?.stage === "done" && progress.warning && <small className="err-text">{progress.warning}</small>}
      {last && !busy && (
        <div className="share-link">
          <small className="muted">
            {hostLabel(last.host)} · {fmtSize(last.bytes)} · {left ? `${left} left` : "doesn't expire"}
          </small>
          <span className="link-text" title={last.url}>
            {last.url.replace(/^https?:\/\//, "").split("?")[0]}
          </span>
          <span className="row" style={{ gap: 6, flexWrap: "wrap" }}>
            <button className="btn small" onClick={() => copy(last.url)}>
              {copied ? "Copied" : "Copy"}
            </button>
            <button className="btn small" onClick={() => openUrl(last.url).catch(() => {})}>
              Open
            </button>
            <DiscordClipStar path={path} links={links ?? []} settings={settings} />
          </span>
        </div>
      )}
      {hasSound && (
        <button className="btn block" style={{ marginTop: 8 }} disabled={!!busy} title="Upload an MP3 without the video, and copy its link" onClick={() => onShare({ path, sound: true })}>
          Share sound only…
        </button>
      )}
      {!last && links?.length ? <small className="muted">The last link has expired. Upload again for a new one.</small> : null}
    </div>
  );
}

type Toggle = (p: { label: string; checked: boolean; onChange: (v: boolean) => void }) => React.ReactElement;

/** Said before sharing a clip too big for Catbox that gets compressed to fit. */
function shrinks(host: UploadHost, bytes: number | undefined, on?: boolean) {
  return host === "catbox" && on && bytes != null && bytes > CATBOX_LIMIT
    ? `It's ${Math.ceil(bytes / 1_000_000)} MB, so it gets compressed to fit Catbox's 200 MB (a bit softer). Litterbox takes it as it is, up to 1 GB.`
    : null;
}

/** The one line on each host's card in Settings → Connections → Share links. */
const HOST_FACTS: Record<UploadHost, string> = {
  catbox: "Keeps it · up to 200 MB",
  litterbox: "Expires · up to 1 GB",
  discord: "Your channel · 20 MB",
  streamable: "Needs an account",
};

/** Settings → Connections: Share links, and Discord. Secrets (webhook, password) are sent once and never shown again. */
export function SharingSettings({
  s,
  set,
  Toggle,
  hidden,
  onDiscord,
  onError,
  lastGame,
}: {
  s: Settings;
  set: (p: Partial<Settings>) => void;
  Toggle: Toggle;
  /** Its two pages */
  hidden: { share: boolean; discord: boolean };
  /** Open the Discord page */
  onDiscord: () => void;
  onError: (m: string) => void;
  /** The game of your newest clip, for the status preview */
  lastGame?: string;
}) {
  const [have, setHave] = useState({ discordWebhook: false, streamablePassword: false });
  const [hook, setHook] = useState("");
  const [pw, setPw] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [hookErr, setHookErr] = useState<string | null>(null);
  const [reach, setReach] = useState<[UploadHost, Reach[]][] | null>(null);
  const [presence, setPresence] = useState(false);
  useEffect(() => {
    api.discordPresenceAvailable().then(setPresence).catch(() => {});
  }, []);
  const refresh = useCallback(() => {
    api.secretsSet().then(setHave).catch(() => {});
  }, []);
  useEffect(refresh, [refresh]);
  const saveHook = async (value: string) => {
    setBusy("hook");
    setHookErr(null);
    try {
      await api.setSecret("discord_webhook", value);
      setHook("");
      refresh();
    } catch (e) {
      setHookErr(errText(e));
    } finally {
      setBusy(null);
    }
  };
  const savePw = async (value: string) => {
    try {
      await api.setSecret("streamable_password", value);
      setPw("");
      refresh();
    } catch (e) {
      onError(errText(e));
    }
  };
  const check = async () => {
    setBusy("check");
    try {
      setReach(await api.checkSharing());
    } catch (e) {
      onError(errText(e));
    } finally {
      setBusy(null);
    }
  };
  const host = UPLOAD_HOSTS.find((h) => h.id === s.uploadHost);
  return (
    <>
    <section className="group" hidden={hidden.share}>
      <h2>Share links</h2>
      {/* Pick a host from cards; the box under them holds only that host's setup, in the
          same place and size for each, so the page doesn't jump around. */}
      <div className="setting stack-setting">
        <span>
          <SettingLabel help={<>Where Share sends your clips. You can still pick another one each time you share.</>}>Upload to</SettingLabel>
        </span>
        <div className="host-cards" role="radiogroup" aria-label="Upload to">
          {UPLOAD_HOSTS.map((h) => (
            <button
              key={h.id}
              role="radio"
              aria-checked={s.uploadHost === h.id}
              className={`host-card ${s.uploadHost === h.id ? "on" : ""}`}
              onClick={() => set({ uploadHost: h.id })}
            >
              <strong>{h.id === "discord" ? "Discord" : h.label}</strong>
              <small>{HOST_FACTS[h.id]}</small>
            </button>
          ))}
        </div>
        <div className="host-panel">
          <small>{host?.hint}</small>
          {s.uploadHost === "catbox" && (
            <label className="host-row">
              <span>
                Shrink clips over 200 MB to fit
                <small>Compresses a bigger clip on your graphics card so it fits, instead of saying no. Long clips come out softer.</small>
              </span>
              <Toggle label="Shrink clips over 200 MB to fit" checked={s.catboxShrink} onChange={(v) => set({ catboxShrink: v })} />
            </label>
          )}
          {s.uploadHost === "catbox" && (
            <label className="host-row">
              <span>
                If Catbox fails, upload to Litterbox instead
                <small>When Catbox sends back no link or an empty file, the clip goes to Litterbox without asking. Its links run out after a while (see Litterbox).</small>
              </span>
              <Toggle label="If Catbox fails, upload to Litterbox instead" checked={!!s.catboxFallback} onChange={(v) => set({ catboxFallback: v })} />
            </label>
          )}
          {s.uploadHost === "litterbox" && (
            <label className="host-row">
              <span>Keep clips on Litterbox for</span>
              <Select className="select" value={s.litterboxTime} onChange={(e) => set({ litterboxTime: e.target.value as Settings["litterboxTime"] })}>
                <option value="1h">1 hour</option>
                <option value="12h">12 hours</option>
                <option value="24h">1 day</option>
                <option value="72h">3 days</option>
              </Select>
            </label>
          )}
          {s.uploadHost === "discord" && (
            <div className="host-row">
              <span>
                {have.discordWebhook ? (
                  <>
                    Posts to your channel{s.discordWebhookName ? ` as “${s.discordWebhookName}”` : ""}
                    <small>Change the channel on the Discord page.</small>
                  </>
                ) : (
                  <>
                    Needs your channel's webhook
                    <small>Add it on the Discord page (it takes a minute).</small>
                  </>
                )}
              </span>
              <button className="btn small" onClick={onDiscord}>
                Open Discord page
              </button>
            </div>
          )}
          {s.uploadHost === "streamable" && (
            <div className="host-row">
              {have.streamablePassword ? (
                <>
                  <span>
                    Signed in as {s.streamableEmail || "?"}
                    <small>The password is stored encrypted on this PC.</small>
                  </span>
                  <button className="btn small" onClick={() => savePw("")}>
                    Sign out
                  </button>
                </>
              ) : (
                <div className="cred-row" style={{ width: "100%" }}>
                  <input className="text-input" placeholder="Streamable email" value={s.streamableEmail} onChange={(e) => set({ streamableEmail: e.target.value })} aria-label="Streamable email" />
                  <input className="text-input" type="password" placeholder="Password" value={pw} onChange={(e) => setPw(e.target.value)} aria-label="Streamable password" />
                  <button className="btn small" disabled={!pw || !s.streamableEmail} onClick={() => savePw(pw)}>
                    Sign in
                  </button>
                </div>
              )}
            </div>
          )}
        </div>
      </div>
      <label className="setting">
        <span>
          <SettingLabel help={<>Off by default. When on, each saved clip uploads in the background and its link is copied, ShareX-style.</>}>Upload every new clip automatically</SettingLabel>
        </span>
        <Toggle label="Auto-upload" checked={s.autoUpload} onChange={(v) => set({ autoUpload: v })} />
      </label>
      <div className="setting">
        <span>
          <SettingLabel help={<>Makes sure this PC can reach each service and open its links. Uploads nothing.</>}>Check connection</SettingLabel>
        </span>
        <button className="btn small" disabled={busy === "check"} onClick={check}>
          {busy === "check" ? "Checking…" : "Check"}
        </button>
      </div>
      {reach && (
        <ul className="reach-list">
          {reach.map(([h, rs]) => {
            const bad = rs.filter((r) => r.state !== "ok");
            return (
              <li key={h} className={bad.length ? "bad" : "ok"}>
                <strong>{hostLabel(h)}</strong>{" "}
                {bad.length === 0
                  ? "works"
                  : bad
                      .map((r) =>
                        r.state === "blocked"
                          ? `${r.host} is blocked by your network's DNS (Pi-hole, AdGuard or similar). Allow it there, or use another service.`
                          : r.state === "webhook"
                            ? r.host
                            : `can't reach ${r.host}`,
                      )
                      .join(" ")}
              </li>
            );
          })}
        </ul>
      )}
    </section>
    <section className="group" hidden={hidden.discord}>
      <h2>Discord</h2>
      {presence && <DiscordCard s={s} lastGame={lastGame} />}
      {presence && (
        <label className="setting">
          <span>
            <SettingLabel help={<>Your Discord profile shows "Clipping Valorant · 3 clips saved this session" while you play, the program in After Effects, Premiere Pro or Photoshop, and "Browsing clips" or
              "Editing clips" while Hindsight is open, with a Get Hindsight button. It goes through the Discord app on this PC;
              nothing is uploaded.</>}>Show what you're clipping on Discord</SettingLabel>
          </span>
          <Toggle label="Show what you're clipping on Discord" checked={!!s.discordPresence} onChange={(v) => set({ discordPresence: v })} />
        </label>
      )}
      {presence && s.discordPresence && (
        <label className="setting sub">
          <span>
            <SettingLabel help="Your status shows the mode, score and map in Valorant, the score, your K/D and the map in Rainbow Six Siege, and the mode, score, your K/D and the map in Counter-Strike 2. The map's picture is in the corner; pointing at it shows the score. A song takes the map's line, and its cover takes the corner; the map is then on the game's picture, when someone points at it. Anyone who can see your status sees them. For Siege, Match Replay has to be on in its settings. For CS2, Hindsight adds a file to CS2's cfg folder so CS2 sends it the match (Valve's Game State Integration); it works from the next time CS2 starts, and turning this off removes the file. Nothing else in any game changes.">Show your match on your status</SettingLabel>
            {s.discordMatchOn !== false && s.performanceMode && <small>{PAUSED}</small>}
          </span>
          <Toggle label="Show your match on your status" checked={s.discordMatchOn !== false} onChange={(v) => set({ discordMatchOn: v })} />
        </label>
      )}
      {presence && s.discordPresence && (
        <label className="setting sub">
          <span>
            <SettingLabel help="In After Effects, Premiere Pro or Photoshop, your status says the name of the project you have open. Anyone who can see your status sees it, so leave this off if a name is private. Only the file's name, never its folder. Off, or for a project you haven't saved, it says Editing a project.">Show your project's name on your status</SettingLabel>
          </span>
          <Toggle label="Show your project's name on your status" checked={!!s.discordProject} onChange={(v) => set({ discordProject: v })} />
        </label>
      )}
      {presence && s.discordPresence && (
        <label className="setting sub">
          <span>
            <SettingLabel help="A button on your status while you play that opens one of your shared clips. Anyone who sees your status can open it. Clips marked as spoilers are never linked.">Clip button on your status</SettingLabel>
          </span>
          <Select className="select" value={s.discordClip ?? "none"} onChange={(e) => set({ discordClip: e.target.value as Settings["discordClip"] })} aria-label="Clip button on your status">
            <option value="none">No clip button</option>
            <option value="favorite">A clip I pick</option>
            <option value="newest">My newest shared clip</option>
          </Select>
        </label>
      )}
      {presence && s.discordPresence && s.discordClip === "favorite" && <DiscordClipPicker s={s} set={set} />}
      {presence && (
        <label className="setting">
          <span>
            <SettingLabel help={<>When you're not in a game, your Discord profile shows the app, song, artist and where in the song you are. In a game, with your Discord status on too, the song is a line on the game's card, with its cover in the corner, and the card's timer counts through the song instead of your game time. Works with Spotify,
              Apple Music, TIDAL, Qobuz, Deezer, Amazon Music and other music apps, never videos in your browser. For an exact progress bar from Feishin, turn on "Enable media session" in its Settings → Hotkeys (it needs Feishin's Web Audio player) and restart it. If your music app has its own Discord status, turn that off there, or a song can show twice: the same goes if you linked
              Spotify to Discord. Clicking the song opens a search for it in services like Spotify. Songs go only to the Discord app on this PC, unless you turn on album covers.</>}>Show what you're listening to on Discord</SettingLabel>
          </span>
          <Toggle label="Show what you're listening to on Discord" checked={!!s.discordListening} onChange={(v) => set({ discordListening: v })} />
        </label>
      )}
      {presence && s.discordListening && (
        <label className="setting sub">
          <span>
            <SettingLabel help="Looks each song up on Apple Music and Deezer, and shows the cover they have. Clicking the song opens it there too, for Apple Music, Deezer and Feishin. Without Feishin's media session setting, their song length gives it a progress bar that can be off. Only its name and artist are sent. Songs they don't have show the artist's picture, or the app's icon.">Find album covers online</SettingLabel>
          </span>
          <Toggle label="Find album covers online" checked={!!s.discordListeningCovers} onChange={(v) => set({ discordListeningCovers: v })} />
        </label>
      )}
      {presence && s.discordListening && s.discordListeningCovers && (
        <label className="setting sub">
          <span>
            <SettingLabel help="For songs Apple Music and Deezer don't have: the cover your music app shows is uploaded to Litterbox, where anyone with its link can open it for 3 days. Only the picture is sent, never the song or its name. The first time, it can take a few seconds to show.">Upload covers that aren't online</SettingLabel>
          </span>
          <Toggle label="Upload covers that aren't online" checked={!!s.discordListeningOwnCovers} onChange={(v) => set({ discordListeningOwnCovers: v })} />
        </label>
      )}
      <div className="setting stack-setting">
        <span>
          Channel webhook
          <small>
            A webhook is a private posting address for one channel in your Discord server: whoever has it can post there, nothing
            else. Hindsight uses it to drop your clips into that channel, no bot or login needed.
          </small>
          <small>
            Make one in Discord: right-click the channel → <b>Edit Channel</b> → <b>Integrations</b> → <b>Webhooks</b> →{" "}
            <b>New Webhook</b> → <b>Copy Webhook URL</b>, then paste it here. You need Manage Webhooks permission in that server.
          </small>
        </span>
        {have.discordWebhook ? (
          <div className="row" style={{ gap: 8 }}>
            <span className="src-tag ok with-icon"><Icon name="check" size={12} />Connected{s.discordWebhookName ? ` as “${s.discordWebhookName}”` : ""}</span>
            <span style={{ flex: 1 }} />
            <button className="btn small" disabled={busy === "hook"} onClick={() => saveHook("")}>
              Remove
            </button>
          </div>
        ) : (
          <div className="row" style={{ gap: 8, flexWrap: "nowrap" }}>
            <input
              className="text-input grow"
              type="password"
              placeholder="https://discord.com/api/webhooks/…"
              value={hook}
              onChange={(e) => setHook(e.target.value)}
              aria-label="Discord webhook address"
            />
            <button className="btn small" disabled={!hook.trim() || busy === "hook"} onClick={() => saveHook(hook)}>
              {busy === "hook" ? "Checking…" : "Check & save"}
            </button>
          </div>
        )}
        {hookErr && <small className="err-text">{hookErr}</small>}
      </div>
      {s.uploadHost !== "discord" && (
        <label className="setting sub">
          <span>
            <SettingLabel help={<>Posts the link to your channel without the direct-upload size limit. Discord previews may not always load.</>}>Also post the link to that channel</SettingLabel>
          </span>
          <Toggle label="Post links to Discord" checked={s.postLinkToDiscord && have.discordWebhook} onChange={(v) => set({ postLinkToDiscord: v })} />
        </label>
      )}
      {have.discordWebhook && (s.uploadHost === "discord" || s.postLinkToDiscord) && (
        <DiscordPostPreview name={s.discordWebhookName} link={{ catbox: "https://files.catbox.moe/abc123.mp4", litterbox: "https://litter.catbox.moe/abc123.mp4", streamable: "https://streamable.com/abc123", discord: "" }[s.uploadHost]} />
      )}
    </section>
    </>
  );
}
