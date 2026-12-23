import { listen } from "@tauri-apps/api/event";
import { useSmoothPct } from "./smoothPct";
import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState } from "react";
import { api, ClipFolder, errText, FoundFolder, fmtSize, LastMove, MovePlan, NasState, OldFolder, Settings } from "./api";
import { ConfirmDialog } from "./ConfirmUpdate";
import { NasProgress, useNasState } from "./NasProgress";
import { NotGameFolders, useDetectStatus } from "./GameSort";
import { HealthSetting } from "./Health";
import { SettingLabel } from "./SettingLabel";
import { Icon } from "./icons";
import { NasSetup } from "./NasSetup";
import { NasConnect, takeNasSignInRequest } from "./NasConnect";
import { OldFolderDialog } from "./OldFolder";
import { MedalSetting } from "./MedalImport";

type MoveJob = {
  folders: string[];
  plan: MovePlan | null;
  running: boolean;
  done: number;
  total: number;
  /** A folder found on a drive, copied or moved in (not one of the linked folders) */
  importOf?: { path: string; copy: boolean };
};

function outcomeText(verb: string, o: { moved: number; failed: [string, string][]; stopped?: number }) {
  const base = `${verb} ${o.moved} clip${o.moved === 1 ? "" : "s"}.${o.stopped ? ` Stopped: ${o.stopped} left where they were.` : ""}`;
  if (!o.failed.length) return base;
  const [file, why] = o.failed[0];
  return `${base} ${o.failed.length} couldn't be: ${file.split("\\").pop()} (${why})${o.failed.length > 1 ? " and others" : ""}.`;
}

function ago(ms: number) {
  const s = Math.round((Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  return new Date(ms).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

function nasLine(s: Settings, n: NasState | null) {
  if (!s.nasDir) return "Off. Clips stay on this PC only.";
  if (!n || !n.enabled) return "Starting…";
  if (!n.reachable && n.loginRejected)
    return "The NAS turned down the saved password (it was probably changed on the NAS). Sign in again to keep syncing; clips keep saving here meanwhile.";
  if (!n.reachable) return `Can't reach it right now. Clips keep saving here and copy over once it's back. (${n.lastError ?? ""})`;
  if (n.paused)
    return `Paused while you play${n.pausedFor ? ` ${n.pausedFor}` : ""}${n.pending ? ` (${n.pending} clip${n.pending === 1 ? "" : "s"} waiting)` : ""}. Copying starts again once the game is closed.`;
  if (n.copying) return n.checking ? "Checking the copy matches the original…" : "Copying…";
  const parts = [n.pending ? `${n.pending} clip${n.pending === 1 ? "" : "s"} waiting to copy` : "Everything is copied"];
  if (n.lastSync) parts.push(`checked ${ago(n.lastSync)}`);
  if (n.lastError) parts.push(`problem: ${n.lastError}`);
  return parts.join(" · ");
}

/** Settings → Storage: the NAS folder and other recorders' folders. */
export function LibrarySettings({
  s,
  set,
  Toggle,
  hidden,
}: {
  /** Its two pages: the NAS, and clips from other apps */
  hidden: { nas: boolean; import: boolean };
  s: Settings;
  set: (p: Partial<Settings>) => void;
  Toggle: (p: { label: string; checked: boolean; onChange: (v: boolean) => void }) => React.ReactElement;
}) {
  const nas = useNasState();
  const [found, setFound] = useState<ClipFolder[]>([]);
  // Recorder folders with no clips left: offered for deleting right on their row.
  const [empties, setEmpties] = useState<OldFolder[]>([]);
  const [emptyAsk, setEmptyAsk] = useState<OldFolder | null>(null);
  const refreshEmpties = () => api.oldFolders().then((l) => setEmpties(Array.isArray(l) ? l : [])).catch(() => {});
  useEffect(() => {
    refreshEmpties();
    const un = listen("clips-changed", () => refreshEmpties());
    return () => {
      un.then((f) => f());
    };
  }, [s.linkedFolders.join("|")]); // eslint-disable-line react-hooks/exhaustive-deps
  const emptyOf = (p: string) => empties.find((f) => f.path.toLowerCase() === p.toLowerCase());
  // A folder picked for the NAS, being checked before anything syncs.
  const [checking, setChecking] = useState<string | null>(null);
  // Signing in to the NAS and picking a share, before that check.
  const [connecting, setConnecting] = useState(false);
  // "Sign in again" from the notice when the NAS turns the saved password down.
  useEffect(() => {
    const open = () => takeNasSignInRequest() && setConnecting(true);
    open(); // asked for before Settings was open
    window.addEventListener("hindsight:nas-sign-in", open);
    return () => window.removeEventListener("hindsight:nas-sign-in", open);
  }, []);
  useEffect(() => {
    api.recorderClipFolders().then(setFound).catch(() => {});
  }, []);

  const pickNas = async () => {
    const dir = await open({ directory: true, title: "Pick the NAS folder for clips (e.g. \\\\nas\\clips)", defaultPath: s.nasDir || undefined });
    if (typeof dir === "string") setChecking(dir);
  };
  const linked = (p: string) => s.linkedFolders.some((f) => f.toLowerCase() === p.toLowerCase());
  const toggleLinked = (p: string, on: boolean) =>
    set({ linkedFolders: on ? [...s.linkedFolders, p] : s.linkedFolders.filter((f) => f.toLowerCase() !== p.toLowerCase()) });
  const addFolder = async () => {
    const dir = await open({ directory: true, title: "Show the clips in this folder in Hindsight" });
    if (typeof dir === "string" && !linked(dir)) set({ linkedFolders: [...s.linkedFolders, dir] });
  };
  const custom = s.linkedFolders.filter((f) => !found.some((k) => k.path.toLowerCase() === f.toLowerCase()));
  // Folders switched off while you're here stay listed (off), so they don't vanish.
  const [kept, setKept] = useState<string[]>([]);
  const switchFolder = (p: string, on: boolean) => {
    if (!on) setKept((k) => (k.some((x) => x.toLowerCase() === p.toLowerCase()) ? k : [...k, p]));
    toggleLinked(p, on);
  };

  // "Move into Hindsight": plan first (nothing touched), confirm, then move with progress.
  const [job, setJob] = useState<MoveJob | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [last, setLast] = useState<LastMove | null>(null);
  const refreshLast = useCallback(() => {
    api.lastMove().then(setLast).catch(() => {});
  }, []);
  useEffect(() => {
    refreshLast();
    const un = listen<[number, number]>("move-progress", (e) =>
      setJob((j) => (j ? { ...j, done: e.payload[0], total: e.payload[1] } : j)),
    );
    return () => {
      un.then((f) => f());
    };
  }, [refreshLast]);
  const askMove = async (folders: string[]) => {
    setNote(null);
    setJob({ folders, plan: null, running: false, done: 0, total: 0 });
    try {
      const plan = await api.planMoveIntoRewind(folders);
      if (!plan.count) {
        setJob(null);
        setNote("Nothing to move: no finished clips in that folder.");
      } else setJob({ folders, plan, running: false, done: 0, total: plan.count });
    } catch (e) {
      setJob(null);
      setNote(errText(e));
    }
  };
  // Clips on other drives (an external HDD, an old Medal folder): look, then show, copy or move.
  const [drives, setDrives] = useState<FoundFolder[] | null>(null);
  const [looking, setLooking] = useState(false);
  const lookOnDrives = async () => {
    setLooking(true);
    setNote(null);
    try {
      setDrives(await api.findClipFolders());
    } catch (e) {
      setNote(errText(e));
    } finally {
      setLooking(false);
    }
  };
  const askImport = async (path: string, copy: boolean) => {
    setNote(null);
    setJob({ folders: [], plan: null, running: false, done: 0, total: 0, importOf: { path, copy } });
    try {
      const plan = await api.planImport(path, copy);
      if (!plan.count) {
        setJob(null);
        setNote("Nothing to bring in: no finished clips in that folder.");
      } else setJob({ folders: [], plan, running: false, done: 0, total: plan.count, importOf: { path, copy } });
    } catch (e) {
      setJob(null);
      setNote(errText(e));
    }
  };

  // The move runs in the background: the dialog closes at once and the status bar
  // shows how it's going (with Stop); the app stays usable, and clips still save.
  const doMove = () => {
    if (!job?.plan) return;
    const j = job;
    setJob(null);
    setNote(`${j.plan!.copy ? "Copying" : "Moving"} in the background: see the bottom of the window.`);
    const done = j.importOf ? api.importFolder(j.importOf.path, j.importOf.copy) : api.moveIntoRewind(j.folders);
    done
      .then((o) => {
        setNote(outcomeText(j.importOf?.copy ? "Copied" : "Moved", o));
        if (j.importOf) api.findClipFolders().then(setDrives).catch(() => {});
      })
      .catch((e) => setNote(errText(e)))
      .finally(refreshLast);
  };
  const undo = async () => {
    try {
      setNote(outcomeText("Put back", await api.undoLastMove()));
    } catch (e) {
      setNote(errText(e));
    } finally {
      refreshLast();
    }
  };
  /** Every other-app folder once: recorders found on this PC, folders you added (or
   *  just switched off), and folders found on your drives, with what's known of each. */
  const folderRows = () => {
    const rows: { path: string; label: string; detail: string; exists: boolean; alreadyShown: boolean }[] = [];
    const seen = new Set<string>();
    const onDrive = (p: string) => drives?.find((d) => d.path.toLowerCase() === p.toLowerCase());
    const add = (path: string, label: string, exists: boolean) => {
      const k = path.toLowerCase();
      if (seen.has(k)) return;
      seen.add(k);
      const d = onDrive(path);
      const facts = d ? ` · ${d.clips} clip${d.clips === 1 ? "" : "s"} · ${fmtSize(d.bytes)}` : "";
      const where = d?.shown && !linked(path) ? " · already in your library" : "";
      rows.push({ path, label, detail: exists ? path + facts + where : `${path} (not found)`, exists, alreadyShown: !!d?.shown });
    };
    // A recorder's folder that's gone isn't worth a row (unless it's still switched on, so it can be switched off).
    for (const f of found) if (f.exists || linked(f.path)) add(f.path, f.label, f.exists);
    for (const p of [...s.linkedFolders, ...kept]) add(p, p.split("\\").filter(Boolean).pop() ?? p, true);
    for (const d of drives ?? []) add(d.path, d.label, true);
    return rows;
  };
  // How the last move went: shown on both pages, as either can start one.
  const noteRow = note && (
    <div className="setting sub">
      <span>
        <small>{note}</small>
      </span>
    </div>
  );
  const closeMove = useCallback(() => setJob((j) => (j?.running ? j : null)), []);

  return (
    <>
    <section className="group" hidden={hidden.nas}>
      <h2>NAS</h2>
      <div className="setting">
        <span>
          <SettingLabel
            help={
              <>
                Clips save on this PC first, then copy to the NAS.{" "}
            Saving here first is instant and works offline. The copy goes into the same game folders, in the background. Every copy
            is read back from the NAS and checked byte for byte before it counts. Several PCs can share one NAS: file names include
            each PC's name.
              </>
            }
          >
            NAS folder
          </SettingLabel>
          <small style={{ wordBreak: "break-all" }}>{s.nasDir || "Not set"}</small>
          <small className={`setting-status${nas && s.nasDir && !nas.reachable && nas.enabled ? " err-text" : ""}`}>{nasLine(s, nas)}</small>
          <NasProgress n={nas} />
        </span>
        <div className="row" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
          {s.nasDir && (
            <button className="btn small" onClick={() => api.syncNasNow()} title="Copy anything waiting right now">
              Sync now
            </button>
          )}
          {s.nasDir && (
            <button className="btn small" onClick={() => set({ nasDir: "" })}>
              Turn off
            </button>
          )}
          <button className={`btn small${nas?.loginRejected ? " primary" : ""}`} onClick={() => setConnecting(true)}>
            {nas?.loginRejected ? "Sign in again…" : s.nasDir ? "Change…" : "Connect…"}
          </button>
        </div>
      </div>
      {emptyAsk && (
        <OldFolderDialog
          folder={emptyAsk}
          onClose={() => setEmptyAsk(null)}
          onDone={() => {
            setEmptyAsk(null);
            refreshEmpties();
          }}
        />
      )}
      {connecting && (
        <NasConnect
          current={s.nasDir}
          rejected={!!nas?.loginRejected}
          onPicked={(dir) => {
            setConnecting(false);
            setChecking(dir);
          }}
          onBrowse={() => {
            setConnecting(false);
            pickNas();
          }}
          onClose={() => setConnecting(false)}
        />
      )}
      {checking && (
        <NasSetup
          dir={checking}
          server={s.nasServer}
          onStart={async (p) => {
            await api.setSettings({ ...(await api.getSettings()), ...p });
          }}
          onClose={() => setChecking(null)}
        />
      )}
      {s.nasDir && (
        <label className="setting">
          <span>
            <SettingLabel help={<>Once the NAS copy checks out, the copy here goes to the Recycle Bin. Off keeps both.</>}>Free up space on this PC</SettingLabel>
          </span>
          <Toggle label="Remove local copy" checked={s.nasRemoveLocal} onChange={(v) => set({ nasRemoveLocal: v })} />
        </label>
      )}
      {s.nasDir && (
        <label className="setting">
          <span>
            <SettingLabel
              help={
                <>
                  Off waits until your game is closed, so copying never costs frames.{" "}
              Off also keeps the network free while you play. On, copying carries on during your game, but it still waits while a clip
              is being saved.
                </>
              }
            >
              Sync while you play
            </SettingLabel>
          </span>
          <Toggle label="Sync while you play" checked={s.nasSyncWhileGaming} onChange={(v) => set({ nasSyncWhileGaming: v })} />
        </label>
      )}

      {s.nasDir && s.linkedFolders.length > 0 && (
        <div className="setting sub">
          <span>
            Other recorders' clips don't go to the NAS
            <small>
              Clips you only show from another app's folder (Medal, NVIDIA, OBS…) stay in that folder, so the NAS doesn't get
              them. Move them into Hindsight and they copy to the NAS like your own clips{s.nasRemoveLocal ? ", then leave this PC" : ""}.
            </small>
          </span>
          <button className="btn small" disabled={!!job} onClick={() => askMove(s.linkedFolders)}>
            Move into Hindsight…
          </button>
        </div>
      )}
      {noteRow}
    </section>
    <section className="group" hidden={hidden.import}>
      <h2>Clips from other apps</h2>
      <MedalSetting />
      {/* Other apps' clip folders, each listed once (found recorders, folders you added,
          and folders found on your drives). The switch shows a folder's clips in your
          library where they are; Move into Hindsight moves them into its game folders (it
          asks first, and Undo puts them back). A folder with no clips left offers Delete. */}
      <div className="setting">
        <span>
          <SettingLabel
            help={
              <>
                Show another app's clips in your library, or move them into Hindsight.{" "}
            Switched on, a folder's clips show in your library and stay where they are. Move into Hindsight moves them into
            Hindsight's own game folders instead, so everything is in one place (Undo puts them back).
              </>
            }
          >
            Clips from other recorders
          </SettingLabel>
        </span>
        <span className="row" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
          {s.linkedFolders.length > 1 && (
            <button
              className="btn small"
              disabled={!!job}
              onClick={() => askMove(s.linkedFolders)}
              title="Move every switched-on folder's clips into Hindsight's game folders in one go"
            >
              Move all in…
            </button>
          )}
          <button
            className="btn small"
            disabled={looking || !!job}
            onClick={lookOnDrives}
            title="Looks through every drive, an external one too, for folders with clips, like an old Medal folder. Nothing is moved."
          >
            {looking ? "Looking…" : drives ? "Look again" : "Find on my drives"}
          </button>
          <button className="btn small" onClick={addFolder}>
            Add folder…
          </button>
        </span>
      </div>
      {drives && !drives.length && (
        <div className="setting sub">
          <span>
            <small>No other clip folders on your drives. Add folder… picks one yourself.</small>
          </span>
        </div>
      )}
      {folderRows().map((r) => {
        const empty = emptyOf(r.path);
        const on = linked(r.path);
        return (
          <div className="setting sub folder-row" key={r.path}>
            <span>
              <span className="folder-name">
                {r.label}
                {empty && <span className="folder-empty">empty</span>}
              </span>
              <small style={{ wordBreak: "break-all" }}>{empty ? `${r.path} · no clips left in it` : r.detail}</small>
            </span>
            <span className="row" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
              {empty ? (
                <>
                  <button className="btn small" onClick={() => api.reveal(empty.path).catch(() => {})} title="See what's left in it before deleting">
                    Open
                  </button>
                  <button className="btn small danger-text" onClick={() => setEmptyAsk(empty)} title="No clips are left in it. Sends it to the Recycle Bin.">
                    Delete folder…
                  </button>
                </>
              ) : (
                r.exists && (
                  <button
                    className="btn small"
                    disabled={!!job}
                    onClick={() => (on ? askMove([r.path]) : askImport(r.path, false))}
                    title="Move these clips into Hindsight's game folders (it asks first, and Undo puts them back)"
                  >
                    Move into Hindsight…
                  </button>
                )
              )}
              {/* Always a slot for the switch, so the switches line up down the list. */}
              <span className="folder-switch">
                {(on || (!empty && !r.alreadyShown)) && (
                  <Toggle label={`Show ${r.label} clips in your library`} checked={on} onChange={(v) => switchFolder(r.path, v)} />
                )}
              </span>
            </span>
          </div>
        );
      })}
      {s.similarDismissed.length > 0 && (
        <div className="setting sub">
          <span>
            {s.similarDismissed.length} game{s.similarDismissed.length === 1 ? "" : "s"} kept under separate folder names
            <small>You chose Keep separate. Ask again to see the merge option for {s.similarDismissed.length === 1 ? "it" : "them"}.</small>
          </span>
          <button className="btn small" onClick={() => api.keepFoldersSeparate(null).catch((e) => setNote(errText(e)))}>
            Ask again
          </button>
        </div>
      )}
      {last && (
        <div className="setting sub">
          <span>
            Last move: {last.count} clip{last.count === 1 ? "" : "s"} from {last.label}
            <small>{new Date(last.when).toLocaleString()} · Undo puts them back where they were, with their old names.</small>
          </span>
          <button className="btn small" disabled={!!job} onClick={undo}>
            Undo
          </button>
        </div>
      )}
      {noteRow}
      {job?.plan && (
        <ConfirmDialog
          title={`${job.plan.copy ? "Copy" : "Move"} ${job.plan.count} ${job.plan.label} clip${job.plan.count === 1 ? "" : "s"} (${fmtSize(job.plan.bytes)}) into Hindsight?`}
          confirmLabel={
            job.running
              ? `${job.plan.copy ? "Copying" : "Moving"} ${Math.min(job.done + 1, job.total)} of ${job.total}…`
              : `${job.plan.copy ? "Copy" : "Move"} ${fmtSize(job.plan.bytes)}`
          }
          busy={job.running}
          onConfirm={doMove}
          onCancel={closeMove}
        >
          <ul className="modal-list wrap">
            <li>
              Into {job.plan.folders.slice(0, 4).map(([f, n]) => `${f} (${n})`).join(", ")}
              {job.plan.folders.length > 4 ? ` and ${job.plan.folders.length - 4} more folders` : ""}, renamed like Hindsight's
              clips, e.g. “{job.plan.examples[0]?.[0]}” → “{job.plan.examples[0]?.[1]}”.
            </li>
            {job.plan.copy ? (
              <>
                <li>The originals stay where they are; Hindsight gets its own copy, checked by size. This needs {fmtSize(job.plan.bytes)} free on this PC.</li>
                <li>You can undo it afterwards: the copies are removed, the originals were never touched.</li>
              </>
            ) : (
              <>
                <li>
                  {job.plan.otherDrive
                    ? "It's on another drive, so each clip is copied, checked, and only then removed from the old folder. This can take a while."
                    : "Same drive, so it's instant: nothing is copied."}
                </li>
                <li>{job.plan.label} won't find these clips in its own app anymore.</li>
                <li>You can undo it afterwards: everything goes back where it was.</li>
              </>
            )}
          </ul>
        </ConfirmDialog>
      )}
      {!found.length && !custom.length && (
        <div className="setting sub">
          <span>
            <small>No Medal, OBS or NVIDIA folders found. Use Add folder… for any other recorder.</small>
          </span>
        </div>
      )}
    </section>
    </>
  );
}

/** What Hindsight does with your clips by itself, while you're not playing. */
export function BehindTheScenes({ s, set, Toggle }: { s: Settings; set: (p: Partial<Settings>) => void; Toggle: (p: { label: string; checked: boolean; onChange: (v: boolean) => void }) => React.ReactElement }) {
  return (
    <>
      <HealthSetting on={s.healthCheck} set={(v) => set({ healthCheck: v })} Toggle={Toggle} />
      <DetectSetting s={s} set={set} Toggle={Toggle} />
      {s.gameDetect && <NotGameSetting folders={s.notGameFolders ?? []} onChange={(notGameFolders) => set({ notGameFolders })} />}
      {s.gameDetect && !!s.detectFolders?.length && (
        <div className="setting sub">
          <span>
            Folders it also looks through
            <small>You picked these with Find the game or Always look through it.</small>
            <FolderChips folders={s.detectFolders} onChange={(detectFolders) => set({ detectFolders })} />
          </span>
        </div>
      )}

      <label className="setting">
        <span>
          <SettingLabel
            help={
              <>
                Makes thumbnails in the background, so the library opens instantly.{" "}
            It also notes each clip's length, which helps most with clips on a slow hard drive. They're kept in this PC's app folder,
            and it runs only while no game is running.
              </>
            }
          >
            Prepare thumbnails ahead of time
          </SettingLabel>
        </span>
        <Toggle label="Prepare thumbnails ahead of time" checked={s.prepareThumbnails} onChange={(v) => set({ prepareThumbnails: v })} />
      </label>

      <label className="setting">
        <span>
          <SettingLabel
            help={
              <>
                Shows each game's official icon, from Steam or the game's website.{" "}
            Only the game's folder name is sent: to Steam's store search, and for games that aren't on Steam, to Wikidata to find the
            game's website. Once per game, never while you're playing. With the Discord status on, Discord's public list of game
            icons is also downloaded once a month. With this off, games use the icon of their own program on this PC.
              </>
            }
          >
            Online game logos
          </SettingLabel>
        </span>
        <Toggle label="Online game logos" checked={s.onlineGameLogos} onChange={(v) => set({ onlineGameLogos: v })} />
      </label>
    </>
  );
}

/** Folders you added to a list, each with an × that takes it off again. */
function FolderChips({ folders, onChange }: { folders: string[]; onChange: (f: string[]) => void }) {
  return (
    <span className="folder-chips">
      {folders.map((f) => (
        <span key={f} className="file-chip">
          <span className="file-chip-name">{f}</span>
          <button className="file-chip-x" aria-label={`Take ${f} off this list`} title="Take it off this list (its clips stay)" onClick={() => onChange(folders.filter((x) => x !== f))}>
            <Icon name="close" size={11} />
          </button>
        </span>
      ))}
    </span>
  );
}

/** Your own folders the game finder should never take for a game: a sub-row of
 *  "Find the game in unsorted clips", shown while that's on. */
function NotGameSetting({ folders, onChange }: { folders: string[]; onChange: (f: string[]) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="setting sub">
      <span>
        Folders that aren't games
        <small>Your own folders, like aim practice or a video you're making. It won't learn from them or offer them as a game.</small>
        {!!folders.length && <FolderChips folders={folders} onChange={onChange} />}
      </span>
      <button className="btn small" onClick={() => setOpen(true)}>
        Choose…
      </button>
      {open && <NotGameFolders onClose={() => setOpen(false)} />}
    </div>
  );
}

function DetectSetting({
  s,
  set,
  Toggle,
}: {
  s: Settings;
  set: (p: Partial<Settings>) => void;
  Toggle: (p: { label: string; checked: boolean; onChange: (v: boolean) => void }) => React.ReactElement;
}) {
  const st = useDetectStatus();
  const [dl, setDl] = useState<DetectStep | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    const un = listen<DetectStep>("detect-progress", (e) => setDl(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);
  const install = async () => {
    setErr(null);
    setDl({ stage: "downloading", done: 0, total: 0 });
    try {
      await api.detectInstall();
      setDl({ stage: "ready", done: 1, total: 1 });
      setTimeout(() => setDl((d) => (d?.stage === "ready" ? null : d)), 4000);
    } catch (e) {
      setErr(errText(e));
      setDl(null);
    }
  };
  const busy = !!dl && dl.stage !== "ready";
  const dlPct = useSmoothPct(dl?.stage === "downloading" && dl.total ? (dl.done / dl.total) * 100 : null);
  const mb = (b: number) => (b / 1_048_576).toFixed(0);
  const stepText = !dl
    ? null
    : dl.stage === "downloading"
      ? dl.total
        ? `Downloading… ${mb(dl.done)} of ${mb(dl.total)} MB (${dlPct ?? 0}%)`
        : "Starting the download…"
      : dl.stage === "checking"
        ? "Checking the files…"
        : dl.stage === "installing"
          ? "Installing: starting the model once to check it works…"
          : "Installed. Looking through your unsorted clips now.";
  const status = !s.gameDetect
    ? "Off."
    : !st?.installed
      ? "Needs a one-time download first."
      : st.toLookAt
        ? `Looked at ${st.lookedAt} of ${st.toLookAt} clips${st.lookedAt < st.toLookAt ? " (only while you're not gaming)" : ""}.`
        : !st.started
          ? "Starts a minute after Hindsight opens."
          : st.waiting
            ? "Waiting until you're not gaming or recording."
            : "No unsorted clips to look at.";
  return (
    <div className="setting">
      <span>
        <SettingLabel
          help={
            <>
              Suggests the game for clips in folders like OBS or Desktop. Nothing moves until you approve it.{" "}
          Hindsight looks at a few frames of each unsorted clip and compares them with your sorted clips, on this PC and the NAS.
          Matches appear in Cleanup (and Notifications) for you to check. The matching runs on this PC while you're not gaming.
          It needs a one-time download of an image model (about 106 MB).
            </>
          }
        >
          Find the game in unsorted clips
        </SettingLabel>
        {dl ? (
          <span className="dl-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={dlPct ?? 0} aria-label="Download">
            <span className={`dl-bar ${dl.stage !== "downloading" ? "full" : ""} ${dl.stage === "checking" || dl.stage === "installing" ? "working" : ""}`}>
              <span style={{ width: `${dl.stage === "downloading" ? (dlPct ?? 0) : 100}%` }} />
            </span>
            <small>{stepText}</small>
          </span>
        ) : (
          <small className="setting-status">{status}</small>
        )}
        {err && <small className="err-text">{err}</small>}
      </span>
      <span className="row" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
        {s.gameDetect && st && !st.installed && (
          <button className="btn small primary" disabled={busy} onClick={install}>
            {busy ? (dl?.stage === "downloading" ? "Downloading…" : "Installing…") : "Download (106 MB)"}
          </button>
        )}
        <Toggle label="Find the game in unsorted clips" checked={s.gameDetect} onChange={(v) => set({ gameDetect: v })} />
      </span>
    </div>
  );
}

type DetectStep = { stage: "downloading" | "checking" | "installing" | "ready"; done: number; total: number };
