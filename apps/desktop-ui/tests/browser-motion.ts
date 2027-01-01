import { AfterglowStageHost } from "../src/renderers/stageHost";
import { ALL_STYLE_IDS } from "../src/renderers/styles";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { PersistedState, LyricDocument } from "../src/types";
const phrases=["Quiet stars drift over water","Then the morning opens wide","Follow little sparks of silver"];
const doc:LyricDocument={title:"Synthetic motion study",artist:"QA",sourceName:"fixture",timing:"word",lines:phrases.map((text,i)=>({start:i*4,text,words:text.split(" ").map((text,j)=>({text,start:i*4+j*.72,end:i*4+(j+1)*.72}))}))};
const settings={selectedStyle:"Ship",selectedEngine:"Kinetic",activeExperience:"Engines",selectedPlayer:"Automatic",fontName:"SF Pro Rounded",textScale:1,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{}} satisfies PersistedState;
const base={settings,document:doc,positionSecs:.1,durationSecs:12,isPlaying:true,isSample:false,sourceLabel:"TEST",trackTitle:doc.title,trackArtist:doc.artist,artworkDataUrl:null,audio:NEUTRAL_AUDIO_FRAME,clockSecs:.1,presentationMode:"timed" as const};
document.body.style.cssText="margin:0;padding:12px;background:#08090d;display:grid;grid-template-columns:repeat(3,1fr);gap:6px;color:#ddd;font:14px system-ui";
const changed=["Ship","Visual","Fisheye","Fisheye Visual","Wall","Butter","Slot Machine","Silk"];
const errors:string[]=[];
for (const [label,width,height,fullscreen,compact] of [["Studio compact",420,236,false,true],["Cinema",1280,800,true,false]] as const){
for(const style of ALL_STYLE_IDS){
const tile=document.createElement("div");tile.style.cssText=`position:relative;height:${height}px;width:${width}px;overflow:hidden;border-radius:10px;border:1px solid #29303d`;
document.body.appendChild(tile);
const host=new AfterglowStageHost({enableWebGL2:false,fullscreen,compact});host.attachTo(tile);
let last="",seenChange=false;
for(const t of [.02,.12,.24,.4,.74,.85,1.17,2.18,2.38,3.4,4.01,4.2,5.2,9.2]){
 const scene=host.renderFrame({...base,settings:{...settings,selectedStyle:style},positionSecs:t,clockSecs:t});
 if(!scene.html&&!scene.drawCanvas)errors.push(label+" "+style+" empty at "+t);
 if(/NaN|Infinity/.test(scene.html))errors.push(label+" "+style+" invalid geometry at "+t);
 if(scene.html!==last && last)seenChange=true;last=scene.html;
}
if(changed.includes(style)&&!seenChange)errors.push(label+" "+style+" animation static");
// Settle on third word: actual on-screen word should stay in the stage at both scales.
if(changed.includes(style)){
 host.renderFrame({...base,settings:{...settings,selectedStyle:style},positionSecs:1.8,clockSecs:1.8});
 const rect=host.element.getBoundingClientRect();
 const nodes=Array.from(host.domLayer.querySelectorAll("span,div")).filter(e=>e.textContent?.trim().toLowerCase()==="drift");
 if(!nodes.some(node=>{const b=node.getBoundingClientRect();return b.width>0&&b.left>=rect.left-1&&b.right<=rect.right+1&&b.top>=rect.top-1&&b.bottom<=rect.bottom+1}))errors.push(label+" "+style+" settled drift not fully within stage");
}
host.dispose();tile.remove();
}}
(globalThis as any).__motionTest={errors,styles:ALL_STYLE_IDS.length,frames:ALL_STYLE_IDS.length*14*2,dimensions:["420x236 compact","1280x800 cinema"]};
