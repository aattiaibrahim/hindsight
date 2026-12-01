export type Detection = { index: number; moment: number; kind: "elimination" | "ace" | "win"; evidence: string };
export type ProposalInput = { start: number; end: number };
export type ProposalTrim = ProposalInput & { moment?: number; evidence?: string; aligned: boolean };
/** Never mutate inputs or manufacture a highlight for an unrecognized clip. */
export function buildHighlightProposal(pieces: ProposalInput[], detections: Detection[], beats: number[], songDuration: number, songOffset: number): ProposalTrim[] {
  const rank = { ace: 3, elimination: 2, win: 1 };
  const validBeats = [...new Set(beats.filter(b => Number.isFinite(b) && b >= 0 && b < songDuration))].sort((a,b)=>a-b);
  let cursor = 0;
  return pieces.map((p,index) => {
    if (![p.start,p.end].every(Number.isFinite) || p.start < 0 || p.end <= p.start) throw Error("Invalid clip range");
    const hit = detections.filter(h => h.index === index && Number.isFinite(h.moment) && h.moment >= p.start && h.moment < p.end && h.kind in rank)
      .sort((a,b) => rank[b.kind] - rank[a.kind] || a.moment - b.moment)[0];
    if (!hit) { cursor += p.end-p.start; return { ...p, aligned: false }; }
    let start = Math.max(p.start,hit.moment-4), end = Math.min(p.end,hit.moment+3);
    let aligned = false;
    if (validBeats.length && Number.isFinite(songOffset) && songOffset >= 0 && songOffset < songDuration) {
      const latest = cursor + hit.moment - start;
      let chosen = -Infinity;
      for (const beat of validBeats) {
        const cycle = Math.floor((latest+songOffset-beat)/songDuration);
        const time = beat+cycle*songDuration-songOffset;
        if (time >= cursor+.75 && time <= latest+1e-8) chosen = Math.max(chosen,time);
      }
      if (Number.isFinite(chosen)) { start = Math.max(start,hit.moment-(chosen-cursor)); aligned = true; }
    }
    if (end-start < .5) { start=p.start; end=p.end; aligned=false; }
    cursor += end-start;
    return { start,end,moment:hit.moment,evidence:hit.evidence,aligned };
  });
}
