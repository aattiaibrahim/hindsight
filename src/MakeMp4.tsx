import { useState } from "react";
import { ConfirmDialog } from "./ConfirmUpdate";

export type Mp4Kind = "same" | "h264";

/** Asks how to make an MP4 of a clip: the same video or one that plays everywhere, and
 *  whether it takes the clip's place. A clip that's an MP4 already only has the second kind. */
export function MakeMp4({ path, codec, start, noReplace, inNas, edited, onMake, onClose }: {
  path: string;
  /** The clip's video, e.g. "AV1" */
  codec: string;
  start: Mp4Kind;
  /** On a network folder with no Recycle Bin: only a copy can be made */
  noReplace: boolean;
  inNas: boolean;
  /** Sound or crop changes not saved yet: only the H.264 one has them */
  edited: boolean;
  onMake: (kind: Mp4Kind, replace: boolean) => void;
  onClose: () => void;
}) {
  const name = path.split(/[\\/]/).pop()!;
  const ext = name.split(".").pop()!.toUpperCase();
  const isMp4 = ext === "MP4";
  const [kind, setKind] = useState<Mp4Kind>(isMp4 ? "h264" : start);
  const [replace, setReplace] = useState(false);
  const opt = (group: string, on: boolean, pick: () => void, label: string, hint?: string, disabled = false) => (
    <label className="guide-opt">
      <input type="radio" name={group} checked={on} onChange={pick} disabled={disabled} />
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
    </label>
  );
  return (
    <ConfirmDialog title={isMp4 ? "Make an H.264 MP4" : "Make an MP4"} confirmLabel="Make MP4" onConfirm={() => onMake(kind, replace)} onCancel={onClose}>
      <p className="muted" style={{ overflowWrap: "anywhere" }}>{name}</p>
      {!isMp4 && (
        <div className="mp4-opts" role="radiogroup" aria-label="Which kind">
          <strong>Which kind?</strong>
          {opt("mp4-kind", kind === "same", () => setKind("same"), "Same video", `Quick, nothing lost.${codec === "H.264" ? "" : ` Some phones and apps can't play ${codec}.`}${edited ? " Leaves out your unsaved sound and crop changes." : ""}`)}
          {opt("mp4-kind", kind === "h264", () => setKind("h264"), "Plays everywhere (H.264)", "Best for sharing. Slower, a little bigger.")}
        </div>
      )}
      <div className="mp4-opts" role="radiogroup" aria-label="What happens to this clip">
        <strong>What about {isMp4 ? "this one" : `the ${ext}`}?</strong>
        {opt("mp4-old", !replace, () => setReplace(false), "Keep it and make a copy")}
        {opt(
          "mp4-old",
          replace,
          () => setReplace(true),
          "Replace it",
          noReplace ? "Not on this network folder: it has no Recycle Bin." : inNas ? "The old one goes to the NAS app's Trash for 30 days." : "The old one goes to the Recycle Bin.",
          noReplace,
        )}
      </div>
    </ConfirmDialog>
  );
}
