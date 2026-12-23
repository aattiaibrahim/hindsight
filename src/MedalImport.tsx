import { listen } from "@tauri-apps/api/event";
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, errText, fmtDuration, MedalAccount, MedalClip, MedalProgress } from "./api";
import { GameIcon } from "./GameIcon";
import { Icon } from "./icons";
import { Select } from "./Select";

const PRIVACY = ["Public", "Unlisted", "Private"];
const privacyOf = (p: number) => PRIVACY[Math.min(p, 2)];

function when(ms: number) {
  if (!ms) return "";
  const d = new Date(ms);
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
}

/**
 * Settings → Storage: bring your own clips in from medal.tv. Sign in on Medal's own
 * page (in a Hindsight window), then pick clips. Only that account's clips are listed.
 */
export function MedalSetting() {
  const [account, setAccount] = useState<MedalAccount | null | undefined>(undefined);
  const [waiting, setWaiting] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const [progress, setProgress] = useState<MedalProgress | null>(null);
  // An import cut short (Hindsight closed or crashed): the clips it still had to do.
  const [pending, setPending] = useState<string[]>([]);
  const finished = !!progress?.finished;

  useEffect(() => {
    api
      .medalPending()
      .then(setPending)
      .catch(() => setPending([]));
  }, [finished]);

  useEffect(() => {
    api
      .medalAccount()
      .then(setAccount)
      .catch(() => setAccount(null));
    const un = listen<MedalProgress>("medal-import", (e) => setProgress(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);

  // While Medal's sign-in window is open, look every 2 s for the sign-in (up to 10 min).
  useEffect(() => {
    if (!waiting) return;
    let n = 0;
    const t = setInterval(() => {
      if (++n > 300) {
        setWaiting(false);
        return;
      }
      api
        .medalAccount()
        .then((a) => {
          if (a) {
            setAccount(a);
            setWaiting(false);
            setOpen(true);
          }
        })
        .catch(() => {});
    }, 2000);
    return () => clearInterval(t);
  }, [waiting]);

  const signIn = async () => {
    setErr(null);
    try {
      await api.medalSignIn();
      setWaiting(true);
    } catch (e) {
      setErr(errText(e));
    }
  };
  const signOut = async () => {
    setErr(null);
    try {
      await api.medalSignOut();
      setAccount(null);
    } catch (e) {
      setErr(errText(e));
    }
  };

  const resume = async () => {
    setErr(null);
    try {
      await api.medalImport(pending);
      setPending([]);
    } catch (e) {
      setErr(errText(e));
    }
  };
  const forget = async () => {
    await api.medalClearPending().catch(() => {});
    setPending([]);
  };

  const busy = !!progress && !progress.finished;
  const left = pending.length;
  return (
    <div className="setting">
      <span>
        Clips you uploaded to Medal
        <small>
          {account
            ? `Signed in to Medal as ${account.name}. Bring in your clips from medal.tv, unlisted and private ones too, at the quality Medal kept and without its watermark.`
            : "Sign in to Medal to bring your clips in from medal.tv, unlisted and private ones too. You sign in on Medal's own page: your password goes to Medal, not Hindsight. Only your own clips are listed."}
        </small>
        {busy && (
          <small>
            Importing {progress.done + 1 > progress.total ? progress.total : progress.done + 1} of {progress.total}: {progress.current}
          </small>
        )}
        {progress?.finished && !open && (
          <small>
            {progress.imported ? `Imported ${progress.imported} clip${progress.imported === 1 ? "" : "s"} from Medal.` : "No clips were imported."}
            {progress.failed.length ? ` ${progress.failed.length} couldn't be: ${progress.failed[0][1]}` : ""}
          </small>
        )}
        {left > 0 && !busy && (
          <small>
            An import from Medal was cut short with {left} clip{left === 1 ? "" : "s"} to go.{" "}
            {account ? (
              <>
                <button className="link" onClick={resume}>
                  Resume it
                </button>{" "}
                ·{" "}
              </>
            ) : (
              "Sign in to Medal to resume it, or "
            )}
            <button className="link" onClick={forget}>
              {account ? "Forget it" : "forget it"}
            </button>
          </small>
        )}
        {waiting && <small>Waiting for you to sign in to Medal in the window that opened…</small>}
        {err && <small className="err-text">{err}</small>}
      </span>
      <span className="row" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
        {account ? (
          <>
            <button className="btn small" onClick={signOut} disabled={busy}>
              Sign out
            </button>
            <button className="btn small primary" onClick={() => setOpen(true)}>
              {busy ? "Show progress" : "Choose clips…"}
            </button>
          </>
        ) : (
          <button className="btn small" onClick={signIn} disabled={account === undefined}>
            {waiting ? "Open sign-in again" : "Sign in to Medal…"}
          </button>
        )}
      </span>
      {open && account && <MedalPicker account={account} progress={progress} onClose={() => setOpen(false)} />}
    </div>
  );
}

function MedalPicker({ account, progress, onClose }: { account: MedalAccount; progress: MedalProgress | null; onClose: () => void }) {
  const [clips, setClips] = useState<MedalClip[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [game, setGame] = useState("");
  const [which, setWhich] = useState<"all" | "hidden" | "new">("all");
  const started = useRef(false);

  const load = () => {
    setErr(null);
    api
      .medalClips()
      .then((c) => {
        setClips(c);
        // Nothing is ticked to start with, except while re-opening during an import.
        setPicked(new Set());
      })
      .catch((e) => setErr(errText(e)));
  };
  useEffect(load, []);
  // When an import finishes, list again (also when the picker was closed and opened again
  // meanwhile), so every clip shows as it is now.
  useEffect(() => {
    if (progress?.finished && (started.current || clips)) {
      started.current = false;
      load();
    }
  }, [progress?.finished]); // eslint-disable-line react-hooks/exhaustive-deps

  // While an import runs, clips are marked as in your library the moment each one lands.
  const doneIds = useMemo(() => new Set(progress?.doneIds ?? []), [progress?.doneIds]);
  const clipsNow = useMemo(() => (clips ? clips.map((c) => (!c.have && doneIds.has(c.id) ? { ...c, have: true } : c)) : null), [clips, doneIds]);

  const games = useMemo(() => [...new Set((clipsNow ?? []).map((c) => c.game))].sort((a, b) => a.localeCompare(b)), [clipsNow]);
  const shown = useMemo(
    () => (clipsNow ?? []).filter((c) => (!game || c.game === game) && (which === "all" || (which === "hidden" ? c.privacy > 0 : !c.have))),
    [clipsNow, game, which],
  );
  const pickable = shown.filter((c) => !c.have);
  const allPicked = pickable.length > 0 && pickable.every((c) => picked.has(c.id));
  const toggle = (id: string) =>
    setPicked((p) => {
      const n = new Set(p);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const pickAll = () =>
    setPicked((p) => {
      const n = new Set(p);
      for (const c of pickable) {
        if (allPicked) n.delete(c.id);
        else n.add(c.id);
      }
      return n;
    });
  const chosen = (clipsNow ?? []).filter((c) => picked.has(c.id) && !c.have);
  const seconds = chosen.reduce((t, c) => t + c.seconds, 0);
  const busy = !!progress && !progress.finished;
  const have = (clipsNow ?? []).filter((c) => c.have).length;

  const start = async () => {
    setErr(null);
    try {
      started.current = true;
      await api.medalImport(chosen.map((c) => c.id));
      setPicked(new Set());
    } catch (e) {
      started.current = false;
      setErr(errText(e));
    }
  };

  return createPortal(
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal medal-modal" role="dialog" aria-modal="true" aria-label="Clips you uploaded to Medal" onClick={(e) => e.stopPropagation()}>
        <div className="medal-head">
          <h2>Clips you uploaded to Medal</h2>
          <span className="muted">
            {clipsNow
              ? `${clipsNow.length} clip${clipsNow.length === 1 ? "" : "s"} · ${have} in your library`
              : `Reading ${account.name}'s clips…`}
          </span>
        </div>
        {busy ? (
          <div className="medal-progress">
            <div className="row" style={{ justifyContent: "space-between", flexWrap: "nowrap", gap: 12 }}>
              <span className="medal-now">
                Importing {Math.min(progress.done + 1, progress.total)} of {progress.total}
                {progress.current ? ` · ${progress.current}` : ""}
              </span>
              <span className="muted">{progress.total ? Math.round((progress.done / progress.total) * 100) : 0}%</span>
            </div>
            <div className="medal-bar">
              <div style={{ width: `${progress.total ? (progress.done / progress.total) * 100 : 0}%` }} />
            </div>
          </div>
        ) : progress?.finished ? (
          <small className={progress.failed.length ? "err-text" : "muted"}>
            {progress.stopped ? "Stopped. " : ""}
            {`Imported ${progress.imported} clip${progress.imported === 1 ? "" : "s"}.`}
            {clipsNow && have === clipsNow.length ? " All your Medal clips are in your library." : ""}
            {progress.failed.length ? ` ${progress.failed.length} couldn't be imported: ${progress.failed.map(([t, e]) => (t ? `${t}: ${e}` : e)).join("; ")}` : ""}
          </small>
        ) : (
          <small className="muted">Picked clips go into your clips folder, filed by game, one at a time.</small>
        )}
        {clips && clips.length > 0 && (
          <div className="medal-filters">
            <Select value={game} onChange={(e) => setGame(e.target.value)} aria-label="Game" icon={(v) => (v ? <GameIcon name={v} size={14} /> : null)}>
              <option value="">All games</option>
              {games.map((g) => (
                <option key={g} value={g}>
                  {g}
                </option>
              ))}
            </Select>
            {(
              [
                ["all", "Everything"],
                ["hidden", "Unlisted and private"],
                ["new", "Not imported yet"],
              ] as const
            ).map(([v, label]) => (
              <button key={v} className={`chip${which === v ? " on" : ""}`} aria-pressed={which === v} onClick={() => setWhich(v)}>
                {label}
              </button>
            ))}
            <span style={{ flex: 1 }} />
            <button className="chip" onClick={pickAll} disabled={!pickable.length || busy}>
              {allPicked ? "Untick all" : "Tick all"}
            </button>
          </div>
        )}
        {err && <small className="err-text">{err}</small>}
        <div className="medal-list">
          {clips && !shown.length && <p className="muted">No clips here.</p>}
          {shown.map((c) => (
            <label key={c.id} className={`medal-row${c.have ? " have" : picked.has(c.id) ? " on" : ""}`}>
              <input className="medal-box" type="checkbox" checked={c.have || picked.has(c.id)} disabled={c.have || busy} onChange={() => toggle(c.id)} />
              <span className="medal-check" aria-hidden="true">
                {(c.have || picked.has(c.id)) && <Icon name="check" size={13} />}
              </span>
              <span className="medal-thumb">{c.thumb ? <img src={c.thumb} alt="" loading="lazy" referrerPolicy="no-referrer" /> : null}</span>
              <span className="medal-text">
                <span className="medal-title">{c.title || c.game}</span>
                <small className="muted">
                  <GameIcon name={c.game} size={12} /> {c.game} · {when(c.created)}
                  {c.height ? ` · ${c.height}p` : ""}
                  {c.have ? " · in your library" : ""}
                </small>
              </span>
              <span className={`medal-privacy p${Math.min(c.privacy, 2)}`}>{privacyOf(c.privacy)}</span>
              <small className="muted medal-len">{fmtDuration(c.seconds)}</small>
            </label>
          ))}
        </div>
        <div className="row" style={{ justifyContent: "flex-end", gap: 8 }}>
          {busy ? (
            <button className="btn" onClick={() => api.medalStop()}>
              Stop
            </button>
          ) : (
            <span className="muted" style={{ marginRight: "auto", fontSize: 12 }}>
              {chosen.length ? `${chosen.length} clip${chosen.length === 1 ? "" : "s"} picked · ${fmtDuration(seconds)} in all` : "Tick the clips to bring in."}
            </span>
          )}
          <button className="btn" onClick={onClose}>
            {busy ? "Hide" : "Close"}
          </button>
          {!busy && (
            <button className="btn primary" onClick={start} disabled={!chosen.length}>
              Import{chosen.length ? ` ${chosen.length}` : ""}
            </button>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
