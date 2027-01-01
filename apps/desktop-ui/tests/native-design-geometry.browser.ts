import { AfterglowStageHost } from "../src/renderers/stageHost";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { LyricDocument, PersistedState } from "../src/types";

const styles=["Native Design","Native Design Money","Native Design Map","Native Design Notifications"] as const;
const dimensions=[
  {name:"listening-820",width:477,height:418,compact:false,fullscreen:false},
  {name:"listening-1600",width:810,height:560,compact:false,fullscreen:false},
  {name:"listening-2560",width:1271,height:1216,compact:false,fullscreen:false},
  {name:"cinema-820",width:820,height:720,compact:false,fullscreen:true},
  {name:"cinema-1600",width:1600,height:900,compact:false,fullscreen:true},
  {name:"cinema-2560",width:2560,height:1600,compact:false,fullscreen:true},
  {name:"overlay-420",width:420,height:170,compact:true,fullscreen:false},
  {name:"overlay-720",width:720,height:150,compact:true,fullscreen:false},
] as const;
const lines=["An original first phrase","Lanterns drift above the quiet town","Through distant fields the morning moves","Water carries small reflections",
  "Quiet lanterns drift across the silver river today","A new path opens beyond the trees"];
const longLines=[...lines];longLines[4]="Quiet lanterns drift across the silver river while the morning light touches the open sky";
const makeDocument=(text:string[]):LyricDocument=>({title:"Synthetic geometry",artist:"Fixture",sourceName:"Fixture",timing:"word",
  lines:text.map((line,i)=>{const words=line.split(" "),step=2.4/words.length;return{start:3*i,text:line,words:words.map((word,j)=>({text:word,start:3*i+j*step,end:3*i+(j+1)*step}))};})});
const shortDoc=makeDocument(lines),longDoc=makeDocument(longLines);
const base:PersistedState={selectedStyle:"Native Design",selectedEngine:"Kinetic",activeExperience:"Engines",selectedPlayer:"Automatic",fontName:"SF Pro Rounded",textScale:1,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{},filmGrainEnabled:false};
const rect=(e:Element)=>{const r=e.getBoundingClientRect();return{x:r.x,y:r.y,width:r.width,height:r.height,right:r.right,bottom:r.bottom};};
const within=(a:{x:number;y:number;right:number;bottom:number},b:{x:number;y:number;right:number;bottom:number},allowance=2)=>a.x>=b.x-allowance&&a.y>=b.y-allowance&&a.right<=b.right+allowance&&a.bottom<=b.bottom+allowance;
(window as unknown as {nativeSceneGeometry:()=>unknown}).nativeSceneGeometry=()=>{
 const rows=[];
 for(const d of dimensions){
  for(const style of styles){
   for(const mode of d.compact?["normal"]:["normal","long"]){
    const mount=document.createElement("div");mount.style.cssText=`position:relative;width:${d.width}px;height:${d.height}px;overflow:hidden;`;document.body.appendChild(mount);
    const host=new AfterglowStageHost({enableWebGL2:false,workerWebGL2:true,compact:d.compact,fullscreen:d.fullscreen,transparentBackground:d.compact});host.attachTo(mount);
    const doc=mode==="long"?longDoc:shortDoc;
    const frame=(positionSecs:number)=>host.renderFrame({settings:{...base,selectedStyle:style},document:doc,positionSecs,durationSecs:18,isPlaying:false,isSample:false,sourceLabel:"SYNTHETIC",trackTitle:"Synthetic geometry",trackArtist:"Fixture",artworkDataUrl:null,audio:NEUTRAL_AUDIO_FRAME,clockSecs:positionSecs,presentationMode:"timed"});
    // Test exact reveal timing before measuring settled geometry.
    frame(12.05);const future=host.domLayer.querySelector<HTMLElement>('[data-verci-word="3"]');
    const futureHidden=!!future&&Number.parseFloat(getComputedStyle(future).opacity)<.005;
    frame(14.8);const cardKey=style==="Native Design"?"chat:4":style==="Native Design Notifications"?"native-notification:4":"native-card:4";
    const row=host.domLayer.querySelector<HTMLElement>('[data-key="'+cardKey+'"]');
    const firstWord=row?.querySelector<HTMLElement>('[data-verci-word="0"]');
    const panel=style==="Native Design"?host.domLayer.querySelector<HTMLElement>('[aria-label="Lyric conversation"]'):row;
    const card=style==="Native Design"?firstWord?.parentElement:row;
    const stageRect=rect(host.element),panelRect=panel?rect(panel):null,cardRect=card?rect(card):null;
    const words=Array.from(row?.querySelectorAll<HTMLElement>("[data-verci-word]")??[]);
    const expected=doc.lines[4].words.map(w=>w.text).join(" ");
    const actual=words.map(w=>w.textContent??"").join(" ");
    const wordRects=words.flatMap(w=>Array.from(w.getClientRects()).map(r=>({x:r.x,y:r.y,right:r.right,bottom:r.bottom,width:r.width,height:r.height})));
    const clippedWords=wordRects.filter(r=>r.width>0&&r.height>0&&(!within(r,stageRect)||!!cardRect&&!within(r,cardRect))).length;
    const settledWords=words.every(w=>Number.parseFloat(getComputedStyle(w).opacity)>.98);
    rows.push({name:d.name,style,mode,compact:d.compact,panelWidth:panelRect?.width??0,panelHeight:panelRect?.height??0,cardWidth:cardRect?.width??0,cardHeight:cardRect?.height??0,
      fontSize:firstWord?parseFloat(getComputedStyle(firstWord).fontSize):0,stageWidth:stageRect.width,stageHeight:stageRect.height,
      contained:!!cardRect&&within(cardRect,stageRect)&&!!panelRect&&within(cardRect,panelRect),clippedWords,
      futureHidden,settledWords,textMatches:actual===expected,wordCount:words.length,
      pointerSafe:getComputedStyle(host.element).pointerEvents==="none"&&getComputedStyle(host.canvas2d).pointerEvents==="none"});
    host.dispose();mount.remove();
   }
  }
 }
 return rows;
};