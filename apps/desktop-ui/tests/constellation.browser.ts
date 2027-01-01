import { AfterglowStageHost } from "../src/renderers/stageHost";
import { constellationPose } from "../src/renderers/styles";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { PersistedState,LyricDocument } from "../src/types";
const words1=["bright","river","cloud","tree","window","amber","silver","echo","lantern","garden","moon"];
const words2=["quiet","sunrise","water","path","shadow","sky","light"];
const starts1=[1,1.05,1.12,1.4,1.48,1.53,2,2.2,2.2,2.5,2.8];
const starts2=[4,4.08,4.19,4.55,4.59,4.78,5.2];
const toWords=(names:string[],times:number[])=>names.map((text,i)=>({text,start:times[i],end:times[i]+.22}));
const first=toWords(words1,starts1),second=toWords(words2,starts2);
const doc:LyricDocument={title:"Synthetic constellation fixture",artist:"Test",sourceName:"Synthetic only",timing:"word",lines:[{start:1,text:words1.join(" "),words:first},{start:4,text:words2.join(" "),words:second}]};
const onset=new Map([...first,...second].map(w=>[w.text,w.start]));
const settings:PersistedState={selectedStyle:"Constellation",selectedEngine:"Kinetic",activeExperience:"Engines",selectedPlayer:"Automatic",fontName:"SF Pro Rounded",textScale:1,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{}};
const raf=()=>new Promise<number>(resolve=>requestAnimationFrame(resolve));
const assert=(condition:boolean,message:string)=>{if(!condition)throw new Error(message)};
const p95=(n:number[])=>[...n].sort((a,b)=>a-b)[Math.ceil(n.length*.95)-1];
const distance=(a:{x:number;y:number},b:{x:number;y:number})=>Math.hypot(a.x-b.x,a.y-b.y);
type Point={x:number;y:number};
type Capture={word:string;alpha:number;weight:number;x:number;y:number};
const win=window as any;
win.runConstellationPure=()=>{
 let tested=0,maxStep=0,maxFocusDelta=0;
 const sets=[first.slice(0,7),first.slice(7),second,Array.from({length:15},(_,i)=>({text:"same"+i,start:1,end:1.1}))];
 for(const words of sets){
  let last:ReturnType<typeof constellationPose>=[];
  for(let t=words[0].start-.1;t<words.at(-1)!.end+.35;t+=1/240){
   const pose=constellationPose(words,t,2560,1600,0);
   assert(pose.length===words.filter(w=>w.start<=t).length,"future/missing star");
   for(let i=0;i<pose.length;i++){
    const p=pose[i];assert(p.opacity>=0&&p.opacity<=1&&p.focus>=0&&p.focus<=1,"invalid star alpha");
    if(last[i]){
      maxStep=Math.max(maxStep,distance(p,last[i]));maxFocusDelta=Math.max(maxFocusDelta,Math.abs(p.focus-last[i].focus));
      assert(distance(p,last[i])<120,"star jumped");
      assert(Math.abs(p.focus-last[i].focus)<.08,"focus jumped");
    }
   }
   last=pose;tested++;
  }
  for(const word of words){
   const t=word.start,pose=constellationPose(words,t,2560,1600,0),i=pose.findIndex(p=>p.word===word);
   assert(i>=0,"missing exact-onset star");
   if(i>0)assert(distance(pose[i],pose[i-1])<1e-6,"new star detached at onset");
   assert(pose[i].focus===0,"focus appeared before onset easing");
  }
 }
 return {tested,maxStep,maxFocusDelta};
};
win.runConstellationBrowser=async(compact:boolean,sample:boolean)=>{
 const w=compact?820:2560,h=compact?270:1600;
 const mount=document.createElement("div");mount.style.cssText="position:relative;width:"+w+"px;height:"+h+"px;overflow:hidden";document.body.appendChild(mount);
 const host=new AfterglowStageHost({enableWebGL2:true,workerWebGL2:true,compact,fullscreen:!compact});host.attachTo(mount);
 const ctx=host.canvas2d.getContext("2d")!;let captures:Capture[]=[],path:Point[]=[],trails:Point[][]=[],stars:Point[]=[];
 const nativeText=ctx.fillText.bind(ctx),begin=ctx.beginPath.bind(ctx),move=ctx.moveTo.bind(ctx),line=ctx.lineTo.bind(ctx),stroke=ctx.stroke.bind(ctx),fill=ctx.fill.bind(ctx);
 ctx.fillText=(text,x,y,maxWidth)=>{captures.push({word:text,alpha:ctx.globalAlpha,weight:Number(ctx.font.split(" ")[0])||400,x,y}); if(maxWidth===undefined)nativeText(text,x,y);else nativeText(text,x,y,maxWidth)};
 ctx.beginPath=()=>{path=[];begin();};
 ctx.moveTo=(x,y)=>{path.push({x,y});move(x,y);};
 ctx.lineTo=(x,y)=>{path.push({x,y});line(x,y);};
 ctx.stroke=()=>{if(path.length===2)trails.push([...path]);stroke();};
 ctx.fill=()=>{if(path.length===8)stars.push({x:path.reduce((s,p)=>s+p.x,0)/8,y:path.reduce((s,p)=>s+p.y,0)/8});fill();};
 const frame=(positionSecs:number,isPlaying=true)=>({settings:{...settings},document:doc,positionSecs,durationSecs:7,isPlaying,isSample:sample,sourceLabel:"SYNTHETIC",trackTitle:doc.title,trackArtist:doc.artist,artworkDataUrl:null,audio:NEUTRAL_AUDIO_FRAME,clockSecs:positionSecs,presentationMode:sample?"sample" as const:"timed" as const});
 const run=(position:number,playing=true)=>{
  captures=[];trails=[];stars=[];const start=performance.now();const result=host.renderFrame(frame(position,playing));void host.domLayer.getBoundingClientRect().width;
  return {labels:[...captures],trails:[...trails],stars:[...stars],elapsed:performance.now()-start,html:result.html};
 };
 await raf();await raf();run(1.5);await raf();
 const times=[...new Set([...starts1,...starts2].flatMap(t=>[t-.001,t,t+.001,t+.045,t+.12]).concat([2.199,2.2,2.25,2.37,2.55,3.999,4,4.05,4.17,4.35]))].sort((a,b)=>a-b);
 const elapsed:number[]=[];const all=new Set<string>();let connected=0;
 for(const time of times){
  await raf();const result=run(time);elapsed.push(result.elapsed);
  const seen=new Set<string>();
  for(const label of result.labels){
   assert((onset.get(label.word)??Infinity)<=time+1e-8,"future label "+label.word+" at "+time);
   assert(label.alpha>=0&&label.alpha<=1,"bad alpha");
   assert(!seen.has(label.word),"duplicate label "+label.word+" at "+time);seen.add(label.word);all.add(label.word);
  }
  for(const trail of result.trails)for(const endpoint of trail){
   assert(result.stars.some(star=>distance(star,endpoint)<.001),"trail disconnected at "+time);
   connected++;
  }
 }
 for(const word of [...words1,...words2])assert(all.has(word),"word omitted "+word);
 for(const [boundary,old,newWord] of [[2.2,"silver","echo"],[4,"moon","quiet"]] as const){
  const before=run(boundary-.001).labels.find(x=>x.word===old);const initial=run(boundary).labels;
  const fading=run(boundary+.17).labels.find(x=>x.word===old);
  const after=run(boundary+.35).labels;
  assert(!!before&&initial.some(x=>x.word===old)&&initial.some(x=>x.word===newWord),"crossfade missing at "+boundary);
  assert(!!fading&&fading.alpha<initial.find(x=>x.word===old)!.alpha,"outgoing not fading");
  assert(!after.some(x=>x.word===old),"outgoing lingered after fade");
 }
 const fixed=run(4.09,false);run(1.55,true);const seek=run(4.09,false);
 assert(JSON.stringify(fixed.labels)===JSON.stringify(seek.labels)&&JSON.stringify(fixed.stars)===JSON.stringify(seek.stars),"seek state depended on history");
 const pixel=ctx.getImageData(0,0,host.canvas2d.width,host.canvas2d.height).data;
 let nonempty=0;for(let i=3;i<pixel.length;i+=4)if(pixel[i]>0)nonempty++;
 assert(nonempty>0,"actual canvas blank");
 host.dispose();mount.remove();
 return {compact,sample,frames:times.length,p95Ms:p95(elapsed),maxMs:Math.max(...elapsed),allWords:all.size,pixels:nonempty,seek:true,crossfade:true,connected};
};
