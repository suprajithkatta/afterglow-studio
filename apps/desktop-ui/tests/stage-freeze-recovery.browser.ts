import { AfterglowStageHost, getActiveStageLoopCount, type StageFrameInput } from "../src/renderers/stageHost";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { LyricDocument, PersistedState } from "../src/types";

const settings: PersistedState = {
  selectedStyle:"Ship",selectedEngine:"Presets",activeExperience:"Engines",selectedPreset:"Liquid Morph",selectedPlayer:"Automatic",
  autoDirectorEnabled:false,ambientParticlesEnabled:true,filmGrainEnabled:true,backgroundSourceMode:"Original Image",backgroundMotionMode:"Subtle Movement",
  backgroundDarkness:.38,backgroundOpacity:1,backgroundBlur:0,textScale:1,fontName:"SF Pro Rounded",textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",
  matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{}
};
const doc: LyricDocument = { title:"Synthetic stage fixture", artist:"QA", sourceName:"Synthetic", timing:"word",
  lines:["Bright windows trace the morning sky today","Quiet lights flow along a river","Each new moment softly arrives"].map((text,i)=>({text,start:1+i*5,
    words:text.split(" ").map((word,j)=>({text:word,start:1+i*5+j*.6,end:1+i*5+(j+1)*.6}))})) };
const art=document.createElement("canvas");art.width=art.height=512;
const artCtx=art.getContext("2d")!;
const grad=artCtx.createLinearGradient(0,0,512,512);grad.addColorStop(0,"#573d79");grad.addColorStop(.5,"#b66b98");grad.addColorStop(1,"#122e48");artCtx.fillStyle=grad;artCtx.fillRect(0,0,512,512);
const artwork=art.toDataURL("image/png");
const frame=(secs:number, preset:PersistedState["selectedPreset"]="Liquid Morph"):StageFrameInput=>({
  settings:{...settings,selectedPreset:preset},document:doc,positionSecs:secs,durationSecs:20,isPlaying:true,isSample:false,sourceLabel:"SPOTIFY FIXTURE",trackTitle:doc.title,trackArtist:doc.artist,
  artworkDataUrl:artwork,audio:NEUTRAL_AUDIO_FRAME,clockSecs:secs,presentationMode:"timed",trackKey:"synthetic-track"
});
const wait=(ms:number)=>new Promise<void>(resolve=>setTimeout(resolve,ms));
const waitFor=async (condition:()=>boolean, timeout=5000)=>{const end=performance.now()+timeout;while(!condition()&&performance.now()<end)await wait(25);return condition();};
const percentile=(times:number[],q:number)=>times.slice().sort((a,b)=>a-b)[Math.min(times.length-1,Math.ceil(times.length*q)-1)]??0;
(window as unknown as {runStageFreezeQA:()=>Promise<unknown>}).runStageFreezeQA=async()=>{
 const errors:string[]=[];const check=(ok:boolean,what:string)=>{if(!ok) errors.push(what);};
 const initialLoops=getActiveStageLoopCount();
 const mount=document.createElement("div");mount.style.cssText="position:relative;width:1280px;height:800px";document.body.append(mount);
 const button=document.createElement("button");button.textContent="Synthetic control";mount.append(button);let clicks=0;button.onclick=()=>clicks++;
 let diagnostics=0, webglCalls=0, unhandled=0;
 const oldGet=HTMLCanvasElement.prototype.getContext;
 HTMLCanvasElement.prototype.getContext=function(type:string,...args:unknown[]){if(type.startsWith("webgl")){webglCalls++;throw Error("main-thread WebGL forbidden");}return (oldGet as Function).call(this,type,...args);} as typeof oldGet;
 const onError=(e:ErrorEvent)=>{unhandled++;e.preventDefault();};window.addEventListener("error",onError);
 const host=new AfterglowStageHost({enableWebGL2:true,workerWebGL2:true,fullscreen:true,onDiagnostic:stage=>{if(stage==="stage-frame-error")diagnostics++;}});host.attachTo(mount);
 const live=frame(2);let htmlChanges=0,lastHtml="";const timings:number[]=[];
 for(let i=0;i<240;i++){
  const secs=2+i/240,start=performance.now();const result=host.renderFrame(frame(secs));void host.domLayer.getBoundingClientRect().width;timings.push(performance.now()-start);
  if(result.html!==lastHtml)htmlChanges++;lastHtml=result.html;
  check(result.transitionKey.startsWith("preset-liquid-")&&!!result.drawCanvas,"Liquid preset did not render");
 }
 check(htmlChanges>60,"Liquid scene not animating across 240Hz timeline");check(host.canvas2d.style.visibility==="visible","canvas hidden");
 check(host.element.querySelector("img")?.getAttribute("src")===artwork,"artwork absent");
 check(!host.element.querySelector(".ag-stage-webgl")&&webglCalls===0,"unexpected GPU initialization");
 // The first injected provider error reproduces the otherwise silent permanent
 // rAF death in the old stage host. User controls still accept clicks.
 let providers=0,faults=0,mode:PersistedState["selectedPreset"]="Liquid Morph",persistent=false;const began=performance.now();
 host.setRenderProvider(()=>{providers++;if(providers===3||persistent){faults++;throw new Error("synthetic transient provider failure");}return frame(2+(performance.now()-began)/1000,mode);});
 host.startLoop();check(await waitFor(()=>providers>=3),"initial loop did not run");
 button.click();check(clicks===1,"control not responsive");
 const recovered=await waitFor(()=>providers>=6,2500);check(recovered,"render loop permanently stopped after transient exception");
 if(recovered){
  const ctx=host.canvas2d.getContext("2d")!,clear=ctx.clearRect.bind(ctx);let drawFault=false;
  ctx.clearRect=(...args)=>{if(!drawFault){drawFault=true;throw Error("synthetic canvas failure");}clear(...args);};
  const before=providers;check(await waitFor(()=>drawFault&&providers>=before+3),"loop failed to recover from canvas draw exception");ctx.clearRect=clear;
  persistent=true;const attempts=providers;await wait(750);const retryCount=providers-attempts;
  check(retryCount>=1&&retryCount<=7,"persistent errors busy-looped or never retried: "+retryCount);
  button.click();check(clicks===2,"control blocked during retry");
  persistent=false;mode="Glitch Distortion";const after=providers;check(await waitFor(()=>providers>=after+2&&host.domLayer.innerHTML.includes("grid-area"),5000),"preset switch did not recover after fault");
  const reparent=document.createElement("div");reparent.style.cssText="position:relative;width:960px;height:540px";document.body.append(reparent);
  host.attachTo(reparent);const atMove=providers;check(host.element.parentElement===reparent&&await waitFor(()=>providers>=atMove+2),"reparent froze stage");
  host.attachTo(mount);reparent.remove();
  // Ensure a pending retry is safely canceled as well as an ordinary rAF.
  persistent=true;const beforeStop=providers;check(await waitFor(()=>providers>=beforeStop+2),"persistent fault did not retry");host.stopLoop();const stop=providers;await wait(350);check(providers===stop,"pending retry or rAF survived stopLoop");
  persistent=false;
  host.startLoop();check(await waitFor(()=>providers>stop),"stop/start failed");
 }
 host.dispose();window.removeEventListener("error",onError);HTMLCanvasElement.prototype.getContext=oldGet;mount.remove();
 check(getActiveStageLoopCount()===initialLoops,"stage loop lifecycle leaked");
 check(unhandled===0&&webglCalls===0&&diagnostics>=3,"fault diagnostics or error isolation failed");
 return {errors,htmlChanges,providers,faults,diagnostics,unhandled,webglCalls,clicks,p95Ms:percentile(timings,.95),over240:timings.filter(n=>n>1000/240).length,over120:timings.filter(n=>n>1000/120).length,physicalPixels:1280*800*(window.devicePixelRatio||1)**2};
};