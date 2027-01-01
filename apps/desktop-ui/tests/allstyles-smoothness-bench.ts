import { AfterglowStageHost } from "../src/renderers/stageHost";
import { ALL_STYLE_IDS } from "../src/renderers/styles";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { PersistedState, LyricDocument } from "../src/types";

const settings: PersistedState = {
  selectedStyle:"Ship", selectedEngine:"Kinetic",activeExperience:"Engines",selectedPlayer:"Automatic",
  fontName:"SF Pro Rounded",textScale:1,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",
  matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{}
};
const texts=["Bright windows trace the morning sky today","Quiet echoes drift along the silver river","Small lanterns rise beyond the distant hills","Open paths unfold towards the amber horizon"];
const documentFixture:LyricDocument={
  title:"Synthetic benchmark",artist:"Fixture",sourceName:"Synthetic fixture",timing:"word",
  lines:texts.map((text,i)=>({text,start:1+5*i,words:text.split(" ").map((word,j)=>({text:word,start:1+5*i+.65*j,end:1+5*i+.65*(j+1)}))}))
};
const frame=(positionSecs:number,style:PersistedState["selectedStyle"])=>({
  settings:{...settings,selectedStyle:style},document:documentFixture,positionSecs,durationSecs:24,
  isPlaying:true,isSample:false,sourceLabel:"SYNTHETIC",trackTitle:"Synthetic benchmark",trackArtist:"Fixture",
  artworkDataUrl:null,audio:NEUTRAL_AUDIO_FRAME,clockSecs:positionSecs,presentationMode:"timed" as const
});
const raf=()=>new Promise<number>(r=>requestAnimationFrame(r));
const pct=(ns:number[],q:number)=>ns.length?[...ns].sort((a,b)=>a-b)[Math.min(ns.length-1,Math.ceil(ns.length*q)-1)]:0;
const canonical=(node:Node):unknown=>node.nodeType===Node.ELEMENT_NODE?
 [(node as Element).namespaceURI,(node as Element).localName,Array.from((node as Element).attributes).map(a=>[a.namespaceURI,a.name,a.value]).sort(),Array.from(node.childNodes).map(canonical)]
 :node.nodeType===Node.DOCUMENT_FRAGMENT_NODE?Array.from(node.childNodes).map(canonical):[node.nodeType,node.nodeValue];
const win=window as any;
win.runScenario=async(style:PersistedState["selectedStyle"],compact:boolean,hz:number,count:number)=> {
 const mount=document.createElement("div"); mount.style.cssText="position:relative;margin:0;width:"+(compact?820:1280)+"px;height:"+(compact?270:720)+"px;overflow:hidden";document.body.appendChild(mount);
 const host=new AfterglowStageHost({enableWebGL2:true,workerWebGL2:true,compact,fullscreen:!compact});host.attachTo(mount);
 await raf();host.renderFrame(frame(1.6,style));await raf();await raf();
 const work:number[]=[], gaps:number[]=[], render:number[]=[], lineStarts=[1.6,5.9,7.2];
 let prevRAF=0, prevHtml="",prevKey="",prevRoot:Element|null=null,stable=0,retained=0,changed=0,empty=0,match=true;
 const checkpoints=[];
 for(const start of lineStarts){
   prevRAF=0;prevRoot=null;prevKey="";host.renderFrame(frame(start,style));await raf();
   for(let i=0;i<count;i++){
     const stamp=await raf();
     if(prevRAF)gaps.push(stamp-prevRAF);prevRAF=stamp;
     const position=start+i/hz;
     const t0=performance.now();const result=host.renderFrame(frame(position,style));const t1=performance.now();
     // Force descendant layout, not merely stage container dimensions.
     const el=host.domLayer.firstElementChild;
     if(el)void el.getBoundingClientRect().height;else void host.domLayer.getBoundingClientRect().height;
     const t2=performance.now(); work.push(t2-t0); render.push(t1-t0);
     if(result.html!==prevHtml)changed++;
     if(prevRoot&&prevKey===result.transitionKey){stable++;if(prevRoot===el)retained++;}
     if(!el&&!result.drawCanvas)empty++;
     prevRoot=el;prevKey=result.transitionKey;prevHtml=result.html;
     if(i===count-1){
       const template=document.createElement("template");template.innerHTML=result.html;
       match&&=JSON.stringify(Array.from(host.domLayer.childNodes).map(canonical))===JSON.stringify(canonical(template.content));
       checkpoints.push({position,markupBytes:result.html.length,canvas:!!result.drawCanvas});
     }
   }
 }
 host.dispose();mount.remove();await raf();
 return {style,compact,hz,frames:work.length,p50Ms:pct(work,.5),p95Ms:pct(work,.95),maxMs:Math.max(...work),
 renderP95Ms:pct(render,.95),over60:work.filter(x=>x>1000/60).length,over120:work.filter(x=>x>1000/120).length,over240:work.filter(x=>x>1000/240).length,
 gapP50:pct(gaps,.5),gapP95:pct(gaps,.95),stable,retained,changed,empty,match,checkpoints};
};
win.styles=ALL_STYLE_IDS;
win.idleGaps=async()=>{let last=await raf();const values:number[]=[];for(let i=0;i<40;i++){const curr=await raf();values.push(curr-last);last=curr;}return {p50:pct(values,.5),p95:pct(values,.95),max:Math.max(...values)}};
