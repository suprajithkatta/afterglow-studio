import { AfterglowStageHost } from "../src/renderers/stageHost";
import { SceneDomReconciler } from "../src/renderers/sceneDomReconciler";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { PersistedState, LyricDocument } from "../src/types";
const errors:string[]=[];
const check=(value:boolean,description:string)=>{if(!value) errors.push(description);};
const layer=document.createElement("div");document.body.append(layer);const reconcile=new SceneDomReconciler();
const first='<div><span data-hero-key="1:0">old</span><span data-hero-key="1:1" data-verci-word="1">one</span><span data-hero-key="2:0">two</span></div>';
const next='<div><span data-hero-key="1:1">one</span><span data-verci-word="0" data-hero-key="2:0">two</span><span data-hero-key="2:1">new</span></div>';
reconcile.commit(layer,first,false);const root=layer.firstElementChild!,one=root.children[1],two=root.children[2];
reconcile.commit(layer,next,true);
check(layer.firstElementChild===root&&root.children[0]===one&&root.children[1]===two,"rolling keys lost shared nodes");
check(!one.hasAttribute("data-verci-word")&&two.getAttribute("data-verci-word")==="0"&&root.children[2].textContent==="new","semantic marker / new node incorrect");
reconcile.commit(layer,'<div><span data-hero-key="1:1" data-action="dismiss">one</span><span data-hero-key="2:0">two</span></div>',true);
check(root.children[0]!==one&&root.children[1]===two,"changed action identity incorrectly reused or intact neighbor lost");
layer.remove();
const settings:PersistedState={selectedStyle:"Ship",selectedEngine:"Kinetic",activeExperience:"Engines",selectedPlayer:"Automatic",fontName:"SF Pro Rounded",textScale:1,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{}};
const documentFixture:LyricDocument={title:"Synthetic",artist:"Test",sourceName:"fixture",timing:"word",lines:[{start:1,text:"a synthetic phrase",words:[{text:"a",start:1,end:1.8},{text:"synthetic",start:1.8,end:2.6},{text:"phrase",start:2.6,end:3.4}]},{start:3.5,text:"more test words",words:[{text:"more",start:3.5,end:4},{text:"test",start:4,end:4.5},{text:"words",start:4.5,end:5}]}]};
const mount=document.createElement("div");mount.style.cssText="position:relative;width:480px;height:260px";document.body.append(mount);
const host=new AfterglowStageHost({enableWebGL2:false,workerWebGL2:true,compact:true});host.attachTo(mount);
const ctx=host.canvas2d.getContext("2d")!;const oldClear=ctx.clearRect.bind(ctx);let clears=0;ctx.clearRect=(...args)=>{clears++;oldClear(...args)};
const draw=(style:PersistedState["selectedStyle"],clock=2,grain=false,custom=false)=>host.renderFrame({settings:{...settings,selectedStyle:style,filmGrainEnabled:grain,backgroundSourceMode:custom?"Color Theme":"Original Image",accentColor:custom?"#ffcc66":"#baf26b"},document:documentFixture,positionSecs:clock,durationSecs:5,isPlaying:true,isSample:true,sourceLabel:"SAMPLE",trackTitle:"Synthetic",trackArtist:"Test",artworkDataUrl:null,audio:NEUTRAL_AUDIO_FRAME,clockSecs:clock});
const hasPixels=()=>ctx.getImageData(0,0,host.canvas2d.width,host.canvas2d.height).data.some((v,i)=>i%4===3&&v>0);
draw("Ship",2);draw("Ship",2.01);check(clears===0&&host.canvas2d.style.visibility==="hidden","DOM-only scene dirtied canvas");
draw("Record",2);draw("Record",2.01);check(clears===2&&hasPixels()&&host.canvas2d.style.visibility==="visible","canvas animation did not draw every frame");
draw("Ship",2);draw("Ship",2.01);check(clears===3&&!hasPixels()&&host.canvas2d.style.visibility==="hidden","canvas-to-DOM transition failed to clear once");
draw("Ship",2,true,true);check(clears===4&&hasPixels(),"grain-only canvas did not draw");
draw("Ship",2.01,true,true);check(clears===4,"identical 24Hz grain tick redrawn");
draw("Ship",2.05,true,true);check(clears===5&&hasPixels(),"new grain tick failed");
host.syncSize(500,300);check(clears===6&&hasPixels(),"static resize failed to restore canvas");
draw("Ship",2.05,true,false);check(clears===7&&!hasPixels()&&host.canvas2d.style.visibility==="hidden","reference CSS grain retained stale canvas");
// Exercise real renderer rolls through both word and line boundaries.
for(const style of ["Ship","Visual","Fisheye","Fisheye Visual"] as const) {
  let previous=new Map<string,Element>(), stable=0, kept=0;
  for(let i=0;i<84;i++){
    const result=draw(style,1.05+i*.045);
    const current=new Map(Array.from(host.domLayer.querySelectorAll("[data-hero-key]")).map(el=>[el.getAttribute("data-hero-key")!,el]));
    for(const [key,el] of current){if(previous.has(key)){stable++;if(previous.get(key)===el) kept++;}}
    previous=current;
    const tpl=document.createElement("template");tpl.innerHTML=result.html;
    const canonical=(node:Node):unknown=>node.nodeType===Node.ELEMENT_NODE
      ?[(node as Element).localName,Array.from((node as Element).attributes).map(a=>[a.name,a.value]).sort(),Array.from(node.childNodes).map(canonical)]
      :[node.nodeType,node.nodeValue];
    check(JSON.stringify(Array.from(tpl.content.childNodes).map(canonical))===JSON.stringify(Array.from(host.domLayer.childNodes).map(canonical)),style+" markup differs at "+i);
  }
  check(stable>0&&kept/stable>.96,style+" rolling nodes preserved "+kept+"/"+stable);
}
// Wall has a moving range of timestamped rows. Preserve shared rows when the
// range advances and verify exact row identity, not just the container root.
const wallDoc:LyricDocument={title:"Synthetic Wall",artist:"Test",sourceName:"fixture",timing:"word",
  lines:Array.from({length:15},(_,i)=>({start:i*2,text:"steady row "+i,words:[
    {text:"steady",start:i*2,end:i*2+.6},
    {text:"row",start:i*2+.6,end:i*2+1.2},
    {text:String(i),start:i*2+1.2,end:i*2+1.8}
  ]}))};
let wallPrevious=new Map<string,Element>(), wallStable=0, wallKept=0;
for(let i=0;i<31;i++){
  host.renderFrame({settings:{...settings,selectedStyle:"Wall"},document:wallDoc,positionSecs:i*.9,durationSecs:30,
    isPlaying:true,isSample:true,sourceLabel:"SAMPLE",trackTitle:"Synthetic",trackArtist:"Test",artworkDataUrl:null,
    audio:NEUTRAL_AUDIO_FRAME,clockSecs:i*.9});
  const current=new Map(Array.from(host.domLayer.querySelectorAll("[data-verci-wall-row]")).map(el=>[el.getAttribute("data-verci-wall-row")!,el]));
  for(const [key,el] of current){if(wallPrevious.has(key)){wallStable++;if(wallPrevious.get(key)===el)wallKept++;}}
  wallPrevious=current;
}
check(wallStable>0&&wallKept===wallStable,"Wall shared rows preserved "+wallKept+"/"+wallStable);
host.dispose();mount.remove();
(window as unknown as {stageCanvasSafetyResult:{errors:string[],clears:number}}).stageCanvasSafetyResult={errors,clears};