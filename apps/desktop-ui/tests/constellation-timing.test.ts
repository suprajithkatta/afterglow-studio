import test from "node:test";
import assert from "node:assert/strict";
import { constellationPose } from "../src/renderers/styles";

const times = [[1,1.05,1.12,1.4,1.48,1.53,2], [2.2,2.2,2.5,2.8],
  [4,4.08,4.19,4.55,4.59,4.78,5.2], Array.from({length:15},()=>1)];
const distance=(a:{x:number;y:number},b:{x:number;y:number})=>Math.hypot(a.x-b.x,a.y-b.y);

test("Constellation follows the prior star continuously at exact word onset and 240Hz timing",()=>{
  for (const sequence of times) {
    const words=sequence.map((start,i)=>({text:"synthetic "+i,start,end:start+.22}));
    let previous:ReturnType<typeof constellationPose>=[];
    for(let t=sequence[0]-.1;t<words.at(-1)!.end+.35;t+=1/240){
      const pose=constellationPose(words,t,2560,1600,0);
      assert.equal(pose.length,words.filter(word=>word.start<=t).length);
      pose.forEach((p,i)=>{
        assert.ok(p.opacity>=0&&p.opacity<=1&&p.focus>=0&&p.focus<=1);
        if(previous[i]){assert.ok(distance(p,previous[i])<120);assert.ok(Math.abs(p.focus-previous[i].focus)<.08);}
      });
      previous=pose;
    }
    for(const word of words){
      const pose=constellationPose(words,word.start,2560,1600,0);
      const i=pose.findIndex(p=>p.word===word);
      assert.ok(i>=0);
      if(i>0)assert.ok(distance(pose[i],pose[i-1])<1e-6);
      assert.equal(pose[i].focus,0);
    }
  }
});
