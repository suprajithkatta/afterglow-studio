// Optional browser stress, synthetic timed text, generated artwork and audio metrics only.
// Frame timings include synchronous rendering + forced layout, not display FPS.
import {AfterglowStageHost} from "../src/renderers/stageHost";
import {PRESET_DESCRIPTORS} from "../src/renderers/presets";
import {ALL_MOTION_SYSTEM_IDS} from "../src/renderers/motionSystems";
import {fitFontSize,measuredRows} from "../src/renderers/math";
import {NEUTRAL_AUDIO_FRAME} from "../src/shaders/webgl2Engine";
import type {PersistedState,LyricDocument} from "../src/types";
const doc:LyricDocument={title:"Synthetic track",artist:"Fixture",sourceName:"test",timing:"word",lines:["Quiet stars drift along a silver river","The warm evening opens wide across the sky","A small bright light goes through the clouds"].map((text,i)=>({text,start:i*3.2,words:text.split(" ").map((text,j)=>({text,start:i*3.2+j*.42,end:i*3.2+(j+1)*.42}))}))};
const art=document.createElement("canvas");art.width=1024;art.height=1024;const ctx=art.getContext("2d")!;const gradient=ctx.createLinearGradient(0,0,1024,1024);gradient.addColorStop(0,"#ad6a47");gradient.addColorStop(.5,"#5d325c");gradient.addColorStop(1,"#113352");ctx.fillStyle=gradient;ctx.fillRect(0,0,1024,1024);
const artUrl=art.toDataURL("image/jpeg",.85);
const settings={selectedStyle:"Ship",selectedEngine:"Presets",activeExperience:"Engines",selectedPlayer:"Automatic",fontName:"SF Pro Rounded",textScale:1,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",matchArtwork:true,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{},autoDirectorEnabled:false,selectedPreset:"Liquid Morph",backgroundSourceMode:"Original Image",backgroundMotionMode:"Subtle Movement",backgroundBlur:16,backgroundOpacity:.85,ambientParticlesEnabled:true,filmGrainEnabled:true} satisfies PersistedState;
const input={settings,document:doc,positionSecs:0,durationSecs:11,isPlaying:true,isSample:false,presentationMode:"timed" as const,sourceLabel:"SYNTHETIC",trackTitle:doc.title,trackArtist:doc.artist,artworkDataUrl:artUrl,audio:{...NEUTRAL_AUDIO_FRAME,isLiveSignal:true,isSilent:false,bass:.42,mid:.36,beatIntensity:.38},clockSecs:0};
const q95=(values:number[])=>values.slice().sort((a,b)=>a-b)[Math.floor(.95*(values.length-1))];
const results:any[]=[],errors:string[]=[];
for(const [width,height] of [[900,480],[2560,1600]]){
 const mount=document.createElement("div");mount.style.cssText=`position:relative;width:${width}px;height:${height}px;overflow:hidden`;document.body.append(mount);
 const host=new AfterglowStageHost({enableWebGL2:false,fullscreen:width>1000,compact:width<1000});host.attachTo(mount);
 const cases=[...Object.keys(PRESET_DESCRIPTORS).map(name=>({name,patch:{selectedPreset:name},count:name==="Liquid Morph"?144:12})),...ALL_MOTION_SYSTEM_IDS.map(name=>({name,patch:{selectedEngine:"Motion 30",selectedMotionSystem:name,autoMotionDirector:false},count:3}))];
 for(const {name,patch,count} of cases){
 let maxNodes=0,maxMarkup=0;const times:number[]=[];
 for(let i=0;i<count;i++){
 const t=count===144?i/60+.63:i*.19+.18;
 try{const start=performance.now(),result=host.renderFrame({...input,settings:{...settings,...patch},positionSecs:t,clockSecs:t});void host.domLayer.getBoundingClientRect();times.push(performance.now()-start);
 maxNodes=Math.max(maxNodes,host.domLayer.querySelectorAll("*").length);maxMarkup=Math.max(maxMarkup,result.html.length);
 if(!result.html&&!result.drawCanvas)errors.push(name+" empty at "+t);
 if(/NaN|Infinity/.test(result.html))errors.push(name+" nonfinite style");
 }catch(err){errors.push(name+":"+String(err));}
 }
 results.push({name,width,height,frames:count,p95:q95(times),max:Math.max(...times),maxNodes,maxMarkup});
 }
 host.dispose();mount.remove();
}
{
 // A malformed setting cannot enter an infinite sizing loop. A huge line
 // must keep its entire text while declining per-glyph layers.
 const words=doc.lines[0].words!;
 const sizes=[Infinity,NaN,-Infinity,1e100].map(x=>fitFontSize(x,words,900,480));
 if(sizes.some(x=>!Number.isFinite(x)||x<16||x>512))errors.push("bad finite sizing guard");
 if(measuredRows(words,800,50)!==measuredRows(words,800,50))errors.push("row cache not reused");
 const longDoc={...doc,lines:[{...doc.lines[0],text:Array.from({length:60},(_,i)=>"word"+i).join(" "),words:Array.from({length:60},(_,i)=>({text:"word"+i,start:i*.05,end:(i+1)*.05}))}]};
 const mount=document.createElement("div");mount.style.cssText="position:relative;width:1280px;height:720px";document.body.append(mount);
 const host=new AfterglowStageHost({enableWebGL2:false});host.attachTo(mount);
 for(const name of ["Letter Cascade","Wave Typography","Liquid Morph","Echo Trail"]){const result=host.renderFrame({...input,document:longDoc,settings:{...settings,selectedPreset:name,textScale:Infinity},positionSecs:1,clockSecs:1});if(!result.html.includes("word59")&&!result.html.includes("WORD59"))errors.push("lost last word in "+name);if(/NaN|Infinity/.test(result.html))errors.push("invalid long line "+name)}
 host.dispose();mount.remove();
}
(globalThis as any).__presetStress={results,errors,stats:{presets:Object.keys(PRESET_DESCRIPTORS).length,motion:ALL_MOTION_SYSTEM_IDS.length,frames:results.reduce((sum,row)=>sum+row.frames,0)}};
