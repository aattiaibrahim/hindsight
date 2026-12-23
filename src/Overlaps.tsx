import { useState } from "react";
import { api, ClipFile, errText, fmtDuration, fmtSize } from "./api";
import { ClipPair } from "./ClipPair";
import { ConfirmDialog } from "./ConfirmUpdate";
import { OverlapPair } from "./overlapPairs";
import { ProgressBar, useEditProgress } from "./Progress";

/** Which part of each clip is in both: the two on one timeline. */
function Bars({ p }: { p: OverlapPair }) {
  const whole = Math.max(p.lens[0], p.lead + p.lens[1]);
  const at = (from: number, len: number) => ({ left: `${(from / whole) * 100}%`, width: `${(len / whole) * 100}%` });
  return (
    <div className="pair-cut">
      {[at(0, p.lens[0]), at(p.lead, p.lens[1])].map((s, i) => (
        <div key={i} className="pair-cut-bar overlap-bar" aria-hidden="true">
          <i style={s} />
          <i className="shared" style={at(p.lead, p.shared)} />
        </div>
      ))}
      <small className="muted">{fmtDuration(p.shared)} is in both clips</small>
    </div>
  );
}

/** Clips that share some footage. One inside another: the longer one is kept. Otherwise
 *  they can be joined, or the second one cut to start where the first ends. */
export function Overlaps({
  pairs,
  onOpen,
  onDelete,
  onRemove,
  onKeepBoth,
  onJoined,
  onToast,
  onChanged,
}: {
  pairs: OverlapPair[];
  onOpen: (path: string) => void;
  /** Asks first; true if any went */
  onDelete: (paths: string[]) => Promise<boolean>;
  /** Doesn't ask (Undo shows) */
  onRemove: (paths: string[]) => void;
  onKeepBoth: (paths: string[]) => void;
  /** Joined into `made`: it takes over their tags and title */
  onJoined: (made: string, from: string[]) => void;
  onToast: (t: string, err?: boolean, sub?: string) => void;
  onChanged: () => void;
}) {
  const [ask, setAsk] = useState<{ p: OverlapPair; how: "join" | "cut" } | null>(null);
  const [busy, setBusy] = useState<{ p: OverlapPair; how: "join" | "cut" } | null>(null);
  const pct = useEditProgress(busy?.p.second.path, !!busy);
  if (!pairs.length) return null;
  const inside = [...new Map(pairs.flatMap((p) => (p.inside ? [[p.inside.path, p.inside] as const] : []))).values()];
  const remove = async (list: ClipFile[]) => {
    if (await onDelete(list.map((c) => c.path))) onChanged();
  };
  const run = async (p: OverlapPair, how: "join" | "cut") => {
    setAsk(null);
    setBusy({ p, how });
    try {
      if (how === "join") {
        const from = [p.first.path, p.second.path];
        const made = await api.joinOverlap(from[0], from[1], p.lead);
        onJoined(made, from);
        onToast("Joined into one clip", false, made.split("\\").pop());
        onRemove(from);
      } else {
        await api.trim(p.second.path, p.lens[0] - p.lead, p.lens[1], true, true);
        onToast("Cut the repeat", false, `${p.second.name} now starts where the other one ends.`);
      }
      onChanged();
    } catch (e) {
      onToast(how === "join" ? "Couldn't join them" : "Couldn't cut the repeat", true, errText(e));
    } finally {
      setBusy(null);
    }
  };
  const left = ask ? ask.p.lens[1] - (ask.p.lens[0] - ask.p.lead) : 0;
  return (
    <section className="dupes">
      <div className="dupe-summary">
        <div>
          <h2>Overlapping clips</h2>
          <div className="dupe-total">
            {pairs.length} pair{pairs.length === 1 ? "" : "s"} show{pairs.length === 1 ? "s" : ""} the same moment twice
          </div>
          <p className="muted">
            Checked by their sound and pictures. When one clip is inside another, the longer one is kept. When each has something of its own, join them, cut the
            repeat or keep both.
          </p>
        </div>
        {inside.length > 0 && (
          <div className="row dupe-actions">
            <button className="btn primary" disabled={!!busy} onClick={() => remove(inside)}>
              Remove {inside.length} shorter clip{inside.length === 1 ? "" : "s"}
            </button>
          </div>
        )}
      </div>
      <div className="dupe-groups">
        {pairs.map((p) => {
          const longer = p.inside === p.first ? p.second : p.first;
          return (
            <ClipPair
              key={p.id}
              clips={p.inside ? [longer, p.inside] : [p.first, p.second]}
              keep={p.inside ? longer.path : undefined}
              label={(c) => (p.inside ? (c === longer ? "Longer" : "Inside it") : c === p.first ? "Starts first" : "Starts second")}
              onOpen={onOpen}
              foot={
                busy?.p.id === p.id ? (
                  <div className="job-progress">
                    <small className="muted">{busy.how === "join" ? "Joining…" : "Cutting the repeat…"}</small>
                    <ProgressBar pct={pct} />
                  </div>
                ) : (
                  <Bars p={p} />
                )
              }
            >
              {p.inside ? (
                <button className="btn small" disabled={!!busy} onClick={() => remove([p.inside!])} title={`Frees ${fmtSize(p.inside.size)}`}>
                  Remove shorter
                </button>
              ) : (
                <>
                  <button
                    className="btn small"
                    disabled={!!busy || !p.joins}
                    onClick={() => setAsk({ p, how: "join" })}
                    title={p.joins ? "One clip, with the repeat only once" : "They were recorded with different settings, so they can't be joined"}
                  >
                    Join
                  </button>
                  <button className="btn small" disabled={!!busy} onClick={() => setAsk({ p, how: "cut" })} title="The second clip starts where the first one ends">
                    Cut the repeat
                  </button>
                </>
              )}
              <button className="btn small" disabled={!!busy} onClick={() => onKeepBoth([p.first.path, p.second.path])} title="Not offered again (they're under Kept clips at the bottom)">
                Keep both
              </button>
            </ClipPair>
          );
        })}
      </div>
      {ask && (
        <ConfirmDialog
          title={ask.how === "join" ? "Join these two clips?" : "Cut the repeat?"}
          confirmLabel={ask.how === "join" ? "Join them" : "Cut the repeat"}
          onCancel={() => setAsk(null)}
          onConfirm={() => run(ask.p, ask.how)}
        >
          <ul className="modal-list wrap">
            {ask.how === "join" ? (
              <>
                <li>
                  You get one clip of {fmtDuration(ask.p.lead + ask.p.lens[1])}, with the {fmtDuration(ask.p.shared)} they share only once. It keeps their tags and title.
                </li>
                <li>Both originals then go to the Recycle Bin, or the NAS app's Trash for 30 days if they're on the NAS. You can undo that.</li>
              </>
            ) : (
              <>
                <li>
                  {ask.p.second.name} loses its first {fmtDuration(ask.p.shared)}, which is in the other clip, and is {fmtDuration(left)} long after. The other clip stays as it is.
                </li>
                <li>Its full version goes to the Recycle Bin, or stays on the NAS for 30 days if it's there.</li>
              </>
            )}
          </ul>
        </ConfirmDialog>
      )}
    </section>
  );
}
