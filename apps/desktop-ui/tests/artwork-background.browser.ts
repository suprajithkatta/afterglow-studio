import { ArtworkBackground as Candidate } from "../src/renderers/artworkBackground";
import type { PersistedState } from "../src/types";
const settings = {
  selectedStyle:"Ship", selectedEngine:"Kinetic", activeExperience:"Engines",
  accentColor:"#baf26b",secondaryColor:"#98a2b3",filmGrainEnabled:true,
} as PersistedState;
const errors:string[]=[];
function check(condition: unknown, label: string) { if (!condition) errors.push(label); }
function snapshot(bg: Candidate) {
  const [image,shade,grain]=Array.from(bg.element.children) as HTMLElement[];
  return {image,shade,grain,background:bg.element.style.background};
}
const art=new Candidate();
art.element.style.position="relative";art.element.style.width="640px";art.element.style.height="360px";
document.body.appendChild(art.element);
art.update(settings,null,0,0,640,360,true);
const observer=new MutationObserver(()=>{});
observer.observe(art.element,{attributes:true,subtree:true});
for(let i=0;i<180;i++) art.update({...settings},null,i/60,Math.sin(i),640,360,true);
const staticMutations=observer.takeRecords().length;
check(staticMutations===0,"static reference backdrop changed DOM attributes");
check(art.hasReferenceGrain,"reference grain enabled");
const first=snapshot(art).background;
settings.selectedStyle="Silk";
art.update(settings,null,3,0,640,360,true);
check(snapshot(art).background!==first,"style change didn't update reference palette");
settings.filmGrainEnabled=false;
art.update(settings,null,3,0,640,360,true);
check(!art.hasReferenceGrain&&snapshot(art).grain.style.display==="none","grain toggle");
settings.filmGrainEnabled=true;
art.update(settings,null,3,0,640,360,false);
check(!art.hasReferenceGrain&&art.element.style.display==="none","transparent background");
art.update(settings,null,3,0,640,360,true);
check(art.hasReferenceGrain&&art.element.style.display==="block","reenabled grain");
const c=document.createElement("canvas");c.width=16;c.height=16;
const ctx=c.getContext("2d")!;ctx.fillStyle="#123fed";ctx.fillRect(0,0,8,16);ctx.fillStyle="#ee6543";ctx.fillRect(8,0,8,16);
const source=c.toDataURL("image/png");
check(art.update(settings,source,4,.3,640,360,true),"original artwork visible");
const old=snapshot(art).image.style.transform;
art.update(settings,source,6,.5,640,360,true);
check(snapshot(art).image.style.transform!==old,"moving artwork transform");
check(!art.hasReferenceGrain&&snapshot(art).shade.style.display==="block","artwork shade");
settings.backgroundMotionMode="Static";
art.update(settings,source,7,.3,640,360,true);
observer.takeRecords();for(let i=0;i<120;i++)art.update({...settings},source,7+i/60,i/120,640,360,true);
const imageStaticMutations=observer.takeRecords().length;
check(imageStaticMutations===0,"static album artwork changed DOM");
settings.backgroundSourceMode="Color Theme";
art.update(settings,source,9,0,640,360,true);
check(art.hasReferenceGrain&&snapshot(art).image.style.opacity==="0.32","color theme retains blurred artwork");
art.update(settings,"https://example.invalid/image.png",9,0,640,360,true);
check(snapshot(art).image.style.display==="none"&&!snapshot(art).image.hasAttribute("src"),"non-embedded artwork rejected");
observer.disconnect();art.element.remove();
(window as any).__artworkResult={errors,staticMutations,imageStaticMutations};
