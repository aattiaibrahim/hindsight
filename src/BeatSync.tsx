import { useEffect, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import { Player } from "@remotion/player";
import { AbsoluteFill, Html5Audio, Html5Video } from "remotion";
import { beatOffset, beatsFromWaveform } from "./beatCandidates";
import { mediaSrc, Waveform } from "./api";
import { mediaCors } from "./boost";

const FPS = 30;
type PreviewProps = { video: string; song: string; clipStart: number; songOffset: number; clipVolume: number; songVolume: number };
function BeatPreview({ video, song, clipStart, songOffset, clipVolume, songVolume }: PreviewProps) {
  return <AbsoluteFill style={{ backgroundColor: "#000" }}>
    <Html5Video src={video} crossOrigin={mediaCors(video)} startFrom={Math.round(clipStart * FPS)} style={{ width: "100%", height: "100%", objectFit: "contain" }} volume={clipVolume} />
    <Html5Audio src={song} crossOrigin={mediaCors(song)} startFrom={Math.round(songOffset * FPS)} volume={songVolume} />
  </AbsoluteFill>;
}
function PreviewError({ onError }: { onError: () => void }) {
  useEffect(() => { onError(); }, [onError]);
  return <div role="alert" className="err-text">The preview couldn't play this file. Try an H.264 MP4 clip and an MP3 or WAV song.</div>;
}

export function BeatSync({ clipPath, clipStart, clipLength, songPath, songDuration, waveform, initialMoment, clipVolumeDb, songVolumeDb, onApply, onClose }: {
  clipPath: string; clipStart: number; clipLength: number; songPath: string; songDuration: number;
  waveform: Waveform; clipVolumeDb: number; songVolumeDb: number;
  initialMoment: number; onApply: (offset: number, moment: number) => void; onClose: () => void;
}) {
  const [momentText, setMomentText] = useState(initialMoment.toFixed(2));
  const [beat, setBeat] = useState<number | null>(null);
  const [previewError, setPreviewError] = useState(false);
  const video = mediaSrc(clipPath);
  const song = mediaSrc(songPath);
  const moment = momentText.trim() === "" ? NaN : Number(momentText);
  const validMoment = Number.isFinite(moment) && moment >= 0 && moment < clipLength;
  const offset = beat !== null && validMoment ? beatOffset(moment, beat, songDuration) : null;
  const previewLength = offset === null ? 0 : Math.min(clipLength, songDuration - offset, 30);
  const inputs = useMemo(() => ({
    video: video ?? "", song: song ?? "", clipStart, songOffset: offset ?? 0,
    clipVolume: clipVolumeDb <= -60 ? 0 : Math.min(1, 10 ** (clipVolumeDb / 20)),
    songVolume: songVolumeDb <= -60 ? 0 : Math.min(1, 10 ** (songVolumeDb / 20)),
  }), [video, song, clipStart, offset, clipVolumeDb, songVolumeDb]);
  useEffect(() => setPreviewError(false), [offset, video, song]);
  const beats = useMemo(() => {
    return beatsFromWaveform(waveform.levels, waveform.step, songDuration);
  }, [waveform, songDuration]);
  const compatibleBeats = validMoment ? beats.filter((b) => beatOffset(moment, b, songDuration) !== null) : [];
  const shownBeats = compatibleBeats.slice(0, 100);
  const songSupported = /\.(mp3|wav|m4a|aac)$/i.test(songPath);

  useEffect(() => {
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onClose]);

  return createPortal(<div className="modal-backdrop" onClick={onClose}>
    <div className="modal beat-sync" role="dialog" aria-modal="true" aria-label="Sync a moment to music" onClick={(e) => e.stopPropagation()}>
      <h2>Sync a moment to music <span className="beta-tag">TRIAL</span></h2>
      <p>Choose a moment in your clip and a suggested beat. The song start moves to line them up.</p>
      <label className="beat-sync-moment">Moment in the clip (seconds from the start of this montage)
        <input className="text-input" type="number" min="0" max={clipLength} step="0.01" value={momentText} onChange={(e) => setMomentText(e.target.value)} />
      </label>
      {!validMoment && <small className="err-text">Choose a moment inside the clip.</small>}
      {!songSupported && <small className="err-text" role="alert">This preview supports MP3, WAV, M4A and AAC songs. Choose one of those formats for this trial.</small>}
      <><small className="muted">{!validMoment ? "Enter a valid moment to see beats." : shownBeats.length ? `Suggested beats (may include other sounds)${compatibleBeats.length > shownBeats.length ? "; showing the first 100" : ""}:` : "No matching beats found. Try another moment or song."}</small>
        <div className="beat-sync-beats">{shownBeats.map((b, i) => <button key={i} className={`chip ${beat === b ? "on" : ""}`} onClick={() => setBeat(b)}>{b.toFixed(2)} s</button>)}</div>
      </>
      {offset !== null && beat !== null && <small className="muted">Song starts at {offset.toFixed(2)} s, so the beat at {beat.toFixed(2)} s lines up with the moment at {moment.toFixed(2)} s.</small>}
      {songSupported && video && song && offset !== null && previewLength > moment && <div>
        <Player key={`${video}|${song}|${offset}`} component={BeatPreview} inputProps={inputs} durationInFrames={Math.max(1, Math.floor(previewLength * FPS))} compositionWidth={1280} compositionHeight={720} fps={FPS} controls errorFallback={() => <PreviewError onError={() => setPreviewError(true)} />} style={{ width: "100%", aspectRatio: "16/9", background: "#000" }} />
        <small className="muted">Preview uses the first {Math.min(30, previewLength).toFixed(1)} seconds and one clip audio track. Export mixes tracks and fades the song at the end.</small>
      </div>}
      {offset !== null && previewLength <= moment && <small className="err-text">This moment is beyond the 30-second trial preview or the end of the song.</small>}
      <small className="muted">Preview powered by Remotion. Beat suggestions can be wrong; listen before exporting.</small>
      <div className="row" style={{ justifyContent: "flex-end" }}>
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn primary" disabled={!songSupported || previewError || offset === null || previewLength <= moment} onClick={() => { if (offset !== null) onApply(offset, moment); }}>Use this timing</button>
      </div>
    </div>
  </div>, document.body);
}
