import { AfterglowStageHost } from "../src/renderers/stageHost";
import { branchAnchor, branchStemProgress, webScaffold } from "../src/renderers/styles";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { PersistedState,LyricDocument } from "../src/types";
const words1=["bright","river","cloud","tree","window","amber","silver","echo","lantern","garden","moon"];
const words2=["quiet","sunrise","water","path","shadow","sky","light"];
const starts1=[1,1.05,1.12,1.4,1.48,1.53,2,2.2,2.2,2.5,2.8];
const starts2=[4,4.08,4.19,4.55,4.59,4.78,5.2];
const toWords=(names:string[],times:number[])=>names.map((text,i)=>({text,start:times[i],end:times[i]+.22}));
const first=toWords(words1,starts1),second=toWords(words2,starts2);
const doc:LyricDocument={title:"Synthetic graph fixture",artist:"Test",sourceName:"Synthetic only",timing:"word",lines:[{start:1,text:words1.join(" "),words:first},{start:4,text:words2.join(" "),words:second}]};
const onset=new Map([...first,...second].map(w=>[w.text,w.start]));
const settings:PersistedState={selectedStyle:"Branches",selectedEngine:"Kinetic",activeExperience:"Engines",selectedPlayer:"Automatic",fontName:"SF Pro Rounded",textScale:1,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{}};
const raf=()=>new Promise<number>(resolve=>requestAnimationFrame(resolve));
const assert=(condition:boolean,message:string)=>{if(!condition)throw new Error(message)};
const p95=(n:number[])=>[...n].sort((a,b)=>a-b)[Math.ceil(n.length*.95)-1];
type Capture={word:string;alpha:number;bold:boolean};
const win=window as any;
win.runPureGraphChecks=()=>{
 let tested=0;
 const sets=[first.slice(0,9),first.slice(9),second,Array.from({length:15},(_,i)=>({text:"same"+i,start:1,end:1.1}))];
 for(const words of sets){
  let previous=0;
  for(let t=words[0].start-.3;t<words.at(-1)!.end+.3;t+=1/240){
   const stem=branchStemProgress(words,t);
   assert(stem>=previous-1e-8,"stem reversed"); previous=stem;
   const web=webScaffold(words,t);
   for(let i=0;i<words.length;i++)if(t>=words[i].start){
    assert(stem+1e-8>=branchAnchor(i,words.length),"branch detached at "+t);
    assert(web.spokes[web.wordSpokes[i]]>=.95,"web spoke detached at "+t);
   }
   for(let k=0;k<4;k++)for(let i=0;i<web.spokes.length;i++)if(web.rings[k][i]>0){
    assert(web.spokes[i]+1e-8>=[.28,.53,.78,1][k]&&web.spokes[(i+1)%web.spokes.length]+1e-8>=[.28,.53,.78,1][k],"web ring detached");
   }
   tested++;
  }
 }
 return tested;
};
win.runGraphBrowser=async(style:"Branches"|"Web",compact:boolean,sample:boolean)=>{
 const mount=document.createElement("div");mount.style.cssText="position:relative;width:"+(compact?820:2560)+"px;height:"+(compact?270:1600)+"px;overflow:hidden";document.body.appendChild(mount);
 const host=new AfterglowStageHost({enableWebGL2:true,workerWebGL2:true,compact,fullscreen:!compact});host.attachTo(mount);
 const ctx=host.canvas2d.getContext("2d")!;let captures:Capture[]=[];
 const native=ctx.fillText.bind(ctx);
 ctx.fillText=(text,x,y,maxWidth)=>{captures.push({word:text,alpha:ctx.globalAlpha,bold:ctx.font.startsWith("750")}); if(maxWidth===undefined)native(text,x,y);else native(text,x,y,maxWidth)};
 const frame=(positionSecs:number,isPlaying=true)=>({settings:{...settings,selectedStyle:style},document:doc,positionSecs,durationSecs:7,isPlaying,isSample:sample,sourceLabel:"SYNTHETIC",trackTitle:doc.title,trackArtist:doc.artist,artworkDataUrl:null,audio:NEUTRAL_AUDIO_FRAME,clockSecs:positionSecs,presentationMode:sample?"sample" as const:"timed" as const});
 const run=(position:number,playing=true)=>{
  captures=[];const start=performance.now();const result=host.renderFrame(frame(position,playing));void host.domLayer.getBoundingClientRect().width;
  return {labels:[...captures],elapsed:performance.now()-start,drawCanvas:!!result.drawCanvas,html:result.html};
 };
 await raf();await raf();run(1.5);await raf();
 const times=[...new Set([...starts1,...starts2].flatMap(t=>[t-.001,t,t+.001,t+.045,t+.12]).concat([2.499,2.5,2.55,2.62,2.73,3.999,4,4.05,4.12,4.23]))].sort((a,b)=>a-b);
 const elapsed:number[]=[];const all=new Set<string>();
 for(const time of times){
  await raf();const result=run(time);elapsed.push(result.elapsed);
  const seen=new Set<string>();
  for(const label of result.labels){
   assert((onset.get(label.word)??Infinity)<=time+1e-8,"future label "+label.word+" at "+time);
   assert(label.alpha>=0&&label.alpha<=1,"bad alpha");
   assert(!seen.has(label.word),"duplicate label "+label.word+" at "+time);seen.add(label.word);all.add(label.word);
  }
 }
 for(const word of [...words1,...words2])assert(all.has(word),"word omitted "+word);
 for(const [boundary,old,newWord] of [[2.5,"echo","garden"],[4,"moon","quiet"]] as const){
  const before=run(boundary-.001).labels.find(x=>x.word===old);const initial=run(boundary).labels;
  const fading=run(boundary+.12).labels.find(x=>x.word===old);
  const after=run(boundary+.23).labels;
  assert(!!before&&initial.some(x=>x.word===old)&&initial.some(x=>x.word===newWord),"crossfade missing at "+boundary);
  assert(!!fading&&fading.alpha<initial.find(x=>x.word===old)!.alpha&&!fading.bold,"outgoing not fading/active");
  assert(!after.some(x=>x.word===old),"outgoing lingered after fade");
 }
 const fixed=run(4.09,false),different=run(1.55,true),seek=run(4.09,false);
 assert(JSON.stringify(fixed.labels)===JSON.stringify(seek.labels)&&fixed.html===seek.html,"seek state depended on history");
 const pixel=ctx.getImageData(0,0,host.canvas2d.width,host.canvas2d.height).data;
 let nonempty=0;for(let i=3;i<pixel.length;i+=4)if(pixel[i]>0)nonempty++;
 assert(nonempty>0,"actual canvas blank");
 host.dispose();mount.remove();
 return {style,compact,sample,frames:times.length,p95Ms:p95(elapsed),maxMs:Math.max(...elapsed),allWords:all.size,pixels:nonempty,seek:true,crossfade:true};
};
