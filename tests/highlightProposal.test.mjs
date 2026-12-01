import test from 'node:test';
import assert from 'node:assert/strict';
import {buildHighlightProposal} from '../src/highlightProposal.ts';
test('keeps unrecognized clips and original inputs untouched',()=>{
 const pieces=[{start:0,end:20},{start:2,end:12}]; const before=JSON.stringify(pieces);
 const out=buildHighlightProposal(pieces,[{index:0,moment:9,kind:'elimination',evidence:'Center medal'}],[],0,0);
 assert.deepEqual(out[1],{...pieces[1],aligned:false});assert.equal(out[0].start,5);assert.equal(out[0].end,12);assert.equal(JSON.stringify(pieces),before);
});
test('aligns highlights after unchanged clips and through song loops',()=>{
 const pieces=[{start:0,end:11},{start:0,end:20},{start:0,end:20}];
 const out=buildHighlightProposal(pieces,[{index:1,moment:10,kind:'ace',evidence:'ACE'},{index:2,moment:12,kind:'elimination',evidence:'ELIMINATED'}],[.5,1.5,2.5,3.5],4,.25);
 let cursor=0;for(const p of out){if(p.aligned){const beat=(cursor+p.moment-p.start+.25)%4;assert.ok([.5,1.5,2.5,3.5].some(b=>Math.abs(b-beat)<1e-7));assert.ok(p.moment-p.start>=.75);}cursor+=p.end-p.start;}
 assert.ok(out[1].aligned&&out[2].aligned);
});
test('rejects invalid timings and ignores out of range model claims',()=>{
 assert.throws(()=>buildHighlightProposal([{start:3,end:1}],[],[],0,0));
 const out=buildHighlightProposal([{start:2,end:12}],[{index:0,moment:NaN,kind:'ace',evidence:'ACE'},{index:0,moment:100,kind:'win',evidence:'VICTORY'}],[],0,0);
 assert.equal(out[0].moment,undefined);
});
test('bounded trimming over varied ranges and song offsets',()=>{
 for(let i=0;i<500;i++){
  const start=(i%11)/3,end=start+1+(i%41),moment=start+(end-start)*((i%99)/100);
  const [p]=buildHighlightProposal([{start,end}],[{index:0,moment,kind:'elimination',evidence:'medal'}],[0,.5,1,1.5,2,2.5],3,(i%29)/10);
  assert.ok(p.start>=start-1e-8&&p.end<=end+1e-8&&p.start<=moment&&p.end>moment&&p.end-p.start>=.5);
 }
});
