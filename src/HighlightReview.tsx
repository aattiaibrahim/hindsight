import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { fmtTime, mediaSrc } from "./api";
import { dbToGain, mediaCors, setLevel } from "./boost";
import type { ProposalTrim } from "./highlightProposal";
type Piece = ProposalTrim & { clip: {path:string;name:string}; volumeDb?:number };
export function HighlightReview({pieces,song,songOffset,songDb,clipDb,onAccept,onClose,note,straightCuts=true}:{note?:string;straightCuts?:boolean;pieces:Piece[];song:{path:string;duration:number}|null;songOffset:number;songDb:number;clipDb:number;onAccept:()=>void;onClose:()=>void}) {
 const dialog=useRef<HTMLDivElement>(null);
 const video=useRef<HTMLVideoElement>(null),audio=useRef<HTMLAudioElement>(null);
 const [index,setIndex]=useState(0),[playing,setPlaying]=useState(false),[error,setError]=useState("");
 const playingRef=useRef(false);playingRef.current=playing;
 const piece=pieces[index],base=pieces.slice(0,index).reduce((n,p)=>n+p.end-p.start,0);
 const total=pieces.reduce((n,p)=>n+p.end-p.start,0);
 const sync=()=>{const v=video.current,a=audio.current;if(v&&a&&song){a.currentTime=(songOffset+base+Math.max(0,v.currentTime-piece.start))%song.duration;setLevel(a,dbToGain(songDb),false);if(playingRef.current)void a.play().catch(()=>setError("Music could not play. Try starting playback again."));}};
 const ready=()=>{const v=video.current;if(!v)return;v.currentTime=piece.start;setLevel(v,clipDb<=-60||(piece.volumeDb??0)<=-60?0:dbToGain(clipDb+(piece.volumeDb??0)),false);sync();if(playingRef.current)void v.play().catch(()=>setError("This clip could not play in the preview."));};
 useEffect(()=>{const v=video.current;if(v&&v.readyState>=1)ready();},[index]); // also seek when consecutive pieces share a source
 useEffect(()=>{const key=(e:KeyboardEvent)=>{if(e.key==="Escape"){e.preventDefault();onClose();} if(e.key==="Tab"){const items=Array.from(dialog.current?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')??[]);const first=items[0],last=items[items.length-1];if(e.shiftKey&&document.activeElement===first){e.preventDefault();last?.focus();}else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first?.focus();}}};window.addEventListener("keydown",key);return()=>window.removeEventListener("keydown",key);},[onClose]);
 const pause=()=>{playingRef.current=false;setPlaying(false);video.current?.pause();audio.current?.pause();};
 const next=()=>{if(index+1<pieces.length){audio.current?.pause();setIndex(index+1);}else{pause();}};
 const toggle=()=>{if(playing){pause();return;}playingRef.current=true;setPlaying(true);setError("");if(index===pieces.length-1&&video.current&&video.current.currentTime>=piece.end-.05){setIndex(0);if(index===0)ready();return;}sync();void video.current?.play().catch(()=>{pause();setError("Preview could not start. Check that the clip is still available.");});};
 return createPortal(<div className="modal-backdrop" onMouseDown={e=>{if(e.target===e.currentTarget){pause();onClose();}}}><div ref={dialog} className="modal highlight-review" role="dialog" aria-modal="true" aria-label="Review proposed montage">
 <h2>Review proposed montage</h2><p className="muted">{pieces.length} clips · {fmtTime(total)}{straightCuts ? " · straight cuts" : ""}. Your montage is unchanged until you accept.</p>
 <video ref={video} src={mediaSrc(piece.clip.path)} crossOrigin={mediaCors(mediaSrc(piece.clip.path))} playsInline preload="auto" onLoadedMetadata={ready} onTimeUpdate={()=>{if(playingRef.current&&video.current&&video.current.currentTime>=piece.end-.025)next();}} onEnded={()=>{if(playingRef.current)next();}} onError={()=>{pause();setError("This clip cannot play in the preview. Discard and check the source clip.");}} />
 {song&&<audio ref={audio} src={mediaSrc(song.path)} crossOrigin={mediaCors(mediaSrc(song.path))} loop preload="auto" onLoadedMetadata={sync} />}
 <div className="row"><button className="btn" autoFocus onClick={toggle}>{playing?"Pause":"Play complete proposal"}</button><small>Clip {index+1}: {piece.clip.name}</small></div>
 {error&&<p className="err-text" role="alert">{error}</p>}
 {pieces.map((p,i)=><div className="proposal-row" key={i}><div><strong>{p.clip.name}</strong><br/><small>{p.evidence?`Possible highlight: ${p.evidence}`:"No confirmed visual evidence; original selection kept."}</small></div><small>{fmtTime(p.start)}–{fmtTime(p.end)}<br/>{p.aligned?"Aligned to a suggested music beat":"Timing kept around the moment"}</small></div>)}
 <p className="muted">{note ?? "These are visual suggestions, not verified kills. Listen and review the full sequence; music-beat suggestions may be imperfect."}</p>
 <div className="row"><button className="btn" onClick={()=>{pause();onClose();}}>Discard proposal</button><button className="btn primary" disabled={!!error} onClick={()=>{pause();onAccept();}}>Use this montage</button></div>
 </div></div>,document.body);
}
