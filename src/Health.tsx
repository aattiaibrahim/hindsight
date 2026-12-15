import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { api, ClipFile, errText, fmtTime, Health, HealthProgress } from "./api";
import { asked, startChecks, stopChecks, useChecks } from "./checks";
import { Icon } from "./icons";
import { SettingLabel } from "./SettingLabel";

/** Health results for the clips on screen (only ones already checked). */
export function useHealth(clips: ClipFile[] | null) {
  const [health, setHealth] = useState<Record<string, Health>>({});
  // Asked again only when the clips really changed, not every time the list is re-read
  // (that happens whenever the window gets focus).
  const key = clips?.map((c) => `${c.path}|${c.modified}`).join("\n") ?? "";
  useEffect(() => {
    if (!key) return;
    const paths = key.split("\n").map((l) => l.slice(0, l.lastIndexOf("|")));
    const load = () => api.clipHealth(paths).then(setHealth).catch(() => {});
    load();
    // New results arrive as the background check goes (it re-emits clips-changed on damage).
    const t = setInterval(load, 60_000);
    const un = listen("clips-changed", load);
    return () => {
      clearInterval(t);
      un.then((f) => f());
    };
  }, [key]);
  return health;
}

export function damagedText(h: Health) {
  if (h.state === "unreadable") return "This file can't be read at all.";
  const parts = h.damaged.map(([a, b]) => `${fmtTime(a).replace(/\.\d+$/, "")}–${fmtTime(Math.min(b, h.duration)).replace(/\.\d+$/, "")}`);
  return `Damaged: ${parts.join(", ")} won't play properly.`;
}

/** Studio: what's wrong, and a one-click rescue of the good part. */
export function HealthNotice({
  path,
  health,
  busy: editing = false,
  onHeal,
  onRescued,
}: {
  path: string;
  health: Health | undefined;
  busy?: boolean;
  /** Replace the clip with its good part */
  onHeal?: () => void;
  onRescued: (p: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  if (!health || health.state === "ok") return null;
  const best = health.best;
  const rescue = async () => {
    setBusy(true);
    setErr(null);
    try {
      onRescued(await api.rescueClip(path));
    } catch (e) {
      setErr(errText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="health-notice">
      <strong className="with-icon"><Icon name="warn" size={16} />{damagedText(health)}</strong>
      <small>
        The file was already like this when it was saved (it's common with NVIDIA and OBS MP4s after a driver hiccup or a
        crash). Hindsight's own clips are saved as MKV, which survives crashes, so they're far less likely to be hit.
      </small>
      {best && onHeal && (
        <button
          className="btn small primary"
          disabled={busy || editing}
          onClick={onHeal}
          title="Shows the part that would be kept. After you've watched it you can cut the clip down to it (nothing is re-encoded; the original goes to the Recycle Bin)."
        >
          Review and cut…
        </button>
      )}
      {best && (
        <button className="btn small" disabled={busy || editing} onClick={rescue} title="Copies the good part into a new file. Nothing is re-encoded and the original stays.">
          {busy ? "Saving…" : "Save the good part as a copy"}
        </button>
      )}
      {err && <small className="err-text">{err}</small>}
    </div>
  );
}

/** How far the background check has got, as one plain line. */
function statusText(p: HealthProgress | null, on = true) {
  if (!on && !p?.started) return "Off.";
  if (!p || !p.started) return "Starts a couple of minutes after Hindsight opens.";
  const nas = p.onNas ? ` Clips only on the NAS (${p.onNas}) aren't checked.` : "";
  if (!p.total) return p.onNas ? `Your clips are all on the NAS, and only clips on this PC are checked.` : "No clips to check yet.";
  if (p.checked >= p.total)
    return `All ${p.total} clip${p.total === 1 ? "" : "s"} on this PC checked${p.damaged ? `, ${p.damaged} damaged (marked in your library)` : ", none damaged"}.${nas}`;
  return `${p.checked} of ${p.total} checked${p.damaged ? `, ${p.damaged} damaged so far` : ""}${p.paused ? ". Waiting until you're not gaming or recording" : p.waiting ? ". Goes on after 5 minutes without you using the PC" : ""}.${nas}`;
}

function useHealthProgress() {
  const [p, setP] = useState<HealthProgress | null>(null);
  useEffect(() => {
    const load = () => api.healthProgress().then(setP).catch(() => {});
    load();
    const t = setInterval(load, 5000);
    return () => clearInterval(t);
  }, []);
  return p;
}

/** Top of the Damaged section: what it is, and where the check is up to. */
export function DamagedStatus({ count }: { count: number }) {
  const p = useHealthProgress();
  return (
    <div className="damaged-status">
      {count > 0 && (
        <p className="check-note bad">
          <strong>How damage is found, and what Hindsight can do.</strong> While you're away from the PC, Hindsight plays each clip
          through in the background, 10 seconds at a time, and counts the errors the video decoder hits. A stretch with lots of
          errors marks the clip as damaged. The broken part can't be truly fixed: Cut out the damage keeps the part that plays
          cleanly and cuts the rest, without re-encoding (the original goes to the Recycle Bin). Try repair keeps the whole clip
          as a new copy, with the broken frames guessed from the ones around them, so that moment looks smeared. The check can
          miss damage, or flag a clip that plays fine, so watch each clip before you cut it.
        </p>
      )}
      <p className="muted" style={{ margin: 0 }}>
        {count > 0 ? "" : "Hindsight checks your clips in the background, one at a time, only while you're not using the PC. "}
        <span className="damaged-progress">{statusText(p)}</span>
      </p>
    </div>
  );
}

/** Settings → Storage, more options: the background check's switch and progress. */
export function HealthSetting({
  on,
  set,
  Toggle,
}: {
  on: boolean;
  set: (v: boolean) => void;
  Toggle: (p: { label: string; checked: boolean; onChange: (v: boolean) => void }) => React.ReactElement;
}) {
  const p = useHealthProgress();
  const checks = useChecks();
  const checking = asked(checks);
  const status = statusText(p, on);
  return (
    <div className="setting">
      <span>
        <SettingLabel
          help={
            <>
              Finds clips that won't play properly and offers to cut the damaged part out.{" "}
          Cutting keeps only the good part. By itself it runs only after 5 minutes without you using the PC, one clip at a time, and
          stops when you're back or a game starts. Check now starts it right away, along with Cleanup's other checks (even with this off). Clips only on the NAS aren't checked, since that would read them over the network.
            </>
          }
        >
          Check clips for damage
        </SettingLabel>
        <small className="setting-status">{status}</small>
      </span>
      <button
        type="button"
        className="btn small"
        onClick={() => void (checking ? stopChecks() : startChecks()).catch(() => {})}
        title={checking ? "What's checked so far is kept" : "Check every clip now for damage, trims and duplicates"}
      >
        {checking ? "Stop" : "Check now"}
      </button>
      <Toggle label="Check clips for damage" checked={on} onChange={set} />
    </div>
  );
}
