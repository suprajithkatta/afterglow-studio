import { AfterglowStageHost } from "../src/renderers/stageHost";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { PersistedState, LyricDocument } from "../src/types";

const settings: PersistedState = {
  selectedStyle: "Ship", selectedEngine: "Kinetic", activeExperience: "Engines", selectedPlayer: "Automatic",
  fontName: "SF Pro Rounded", textScale: 1, textColor: "#f4f4f1", accentColor: "#baf26b",
  secondaryColor: "#98a2b3", matchArtwork: false, overlayEnabled: false, keepAwake: false,
  displayIDs: [], pinnedStyles: [], perTrackOffsets: {},
};
const text = ["Hello these are synthetic words", "Each moment drifts into daylight", "Keep every beat clear and steady"];
const documentFixture: LyricDocument = {
  title: "Synthetic", artist: "Test", sourceName: "fixture", timing: "word",
  lines: text.map((line, i) => ({
    start: 1 + 5*i, text: line,
    words: line.split(" ").map((word,j)=>({text:word,start:1+5*i+j*.8,end:1+5*i+(j+1)*.8}))
  })),
};
const frame = (positionSecs:number, style: PersistedState["selectedStyle"])=>({
  settings:{...settings,selectedStyle:style},document:documentFixture,positionSecs,durationSecs:18,
  isPlaying:true,isSample:true,sourceLabel:"SAMPLE",trackTitle:"Synthetic",trackArtist:"Test",
  artworkDataUrl:null,audio:NEUTRAL_AUDIO_FRAME,clockSecs:positionSecs,presentationMode:"timed" as const
});
const canonical = (node: Node): unknown => {
  if (node.nodeType===Node.ELEMENT_NODE) {
    const el=node as Element;
    return [el.namespaceURI,el.localName,Array.from(el.attributes).map(a=>[a.namespaceURI,a.name,a.value]).sort(),Array.from(el.childNodes).map(canonical)];
  }
  if(node.nodeType===Node.DOCUMENT_FRAGMENT_NODE) return Array.from(node.childNodes).map(canonical);
  return [node.nodeType,node.nodeValue];
};
const p95=(numbers:number[])=>numbers.length?numbers.slice().sort((a,b)=>a-b)[Math.min(numbers.length-1,Math.ceil(numbers.length*.95)-1)]:0;
const nextFrame=()=>new Promise<number>(resolve=>requestAnimationFrame(resolve));
interface SceneMetric { style:string; compact:boolean; frames:number; p95RenderLayoutMs:number; p95FrameIntervalMs:number; stableSceneFrames:number; keptRoot:number; equivalent:boolean }
(window as unknown as {runSmoothnessBench:(frames:number)=>Promise<SceneMetric[]>}).runSmoothnessBench=async(count:number)=>{
 const scenarios: SceneMetric[]=[];
 for(const compact of [true,false]){
  for(const style of ["Visual","Fisheye","Wall","Slot Machine","Ship"] as const){
   const mount=document.createElement("div"); mount.style.cssText=`position:relative;width:${compact?820:1280}px;height:${compact?270:720}px`;document.body.appendChild(mount);
   const host=new AfterglowStageHost({enableWebGL2:true,workerWebGL2:true,compact,fullscreen:!compact});host.attachTo(mount);
   const work:number[]=[], gaps:number[]=[];
   let lastKey="", lastRoot:Element|null=null, stableSceneFrames=0,keptRoot=0,equivalent=true,previousTimestamp=0;
   host.renderFrame(frame(1.9,style)); await nextFrame(); await nextFrame();
   for(let index=0;index<count;index++){
     const timestamp=await nextFrame();if(previousTimestamp)gaps.push(timestamp-previousTimestamp);previousTimestamp=timestamp;
     const start=performance.now(); const result=host.renderFrame(frame(1.9+index*.016,style));
     // Force the layout work relevant to frame pacing on this attached surface.
     void host.domLayer.getBoundingClientRect().width;
     work.push(performance.now()-start);
     if(lastRoot&&lastKey===result.transitionKey){stableSceneFrames++;if(lastRoot===host.domLayer.firstElementChild)keptRoot++;}
     lastKey=result.transitionKey;lastRoot=host.domLayer.firstElementChild;
     if(index===count-1||index===Math.floor(count/2)){
       const fresh=document.createElement("template");fresh.innerHTML=result.html;
       equivalent &&= JSON.stringify(Array.from(host.domLayer.childNodes).map(canonical))===JSON.stringify(canonical(fresh.content));
     }
   }
   scenarios.push({style,compact,frames:count,p95RenderLayoutMs:p95(work),p95FrameIntervalMs:p95(gaps),stableSceneFrames,keptRoot,equivalent});
   host.dispose();mount.remove();
  }
 }
 return scenarios;
};

import {SceneDomReconciler} from "../src/renderers/sceneDomReconciler";
(window as any).runDomUpdateBench=()=>{
 const results=[];
 for(const compact of [true,false]){
  for(const style of ["Visual","Fisheye","Wall","Slot Machine","Ship"] as const){
   const mount=document.createElement('div');mount.style.cssText=`position:relative;width:${compact?820:1280}px;height:${compact?270:720}px`;document.body.append(mount);
   const host=new AfterglowStageHost({enableWebGL2:false,compact,fullscreen:!compact});host.attachTo(mount);
   const frames=Array.from({length:96},(_,i)=>host.renderFrame(frame(1.9+i*.008,style))); host.dispose();
   const layer=document.createElement('div');layer.style.cssText="position:relative;width:100%;height:100%;display:grid;place-items:center";mount.append(layer);
   const times:{baseline:number[],candidate:number[]}={baseline:[],candidate:[]};
   for(const kind of ['baseline','candidate','candidate','baseline'] as const){
    const reconciler=new SceneDomReconciler();let lastKey='',lastHtml='';
    layer.replaceChildren();
    for(const [index,result] of frames.entries()){
     const start=performance.now();
     if(result.html!==lastHtml||result.transitionKey!==lastKey){
      if(kind==='baseline')layer.innerHTML=result.html;else reconciler.commit(layer,result.html,result.transitionKey===lastKey);
     }
     const child=layer.firstElementChild; if(child)void child.getBoundingClientRect();
     if(index>5)times[kind].push(performance.now()-start);
     lastHtml=result.html;lastKey=result.transitionKey;
    }
   }
   results.push({style,compact,baseline:p95(times.baseline),candidate:p95(times.candidate),baselineAvg:times.baseline.reduce((a,b)=>a+b,0)/times.baseline.length,candidateAvg:times.candidate.reduce((a,b)=>a+b,0)/times.candidate.length});
   mount.remove();
  }
 }return results;
};
