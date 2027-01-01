// Faithful port of all 19 StyleID visual renderers from PhaseOneRenderers.swift
// and AdvancedRenderers.swift.

import {
  AnimationMath,
  MotionEasing,
  TeluguTypography,
  wordIconSvg,
} from "./math";
import { escapeHtml, formatMmSs, type RenderStageData, type StyleRenderResult } from "./types";
import { renderMagneticField } from "./magneticParticles";

export const ALL_STYLE_IDS = [
  "Ship",
  "Fisheye",
  "Visual",
  "Fisheye Visual",
  "Wall",
  "Butter",
  "Slot Machine",
  "Silk",
  "Codestyle",
  "Codestyle Visual",
  "Branches",
  "Web",
  "Constellation",
  "Record",
  "Magnetic Rose",
  "Native Design",
  "Native Design Money",
  "Native Design Map",
  "Native Design Notifications",
] as const;

export function renderStyleScene(styleId: string, data: RenderStageData): StyleRenderResult {
  switch (styleId) {
    case "Ship":
      return renderShip(data, 1.0, false);
    case "Visual":
      return renderVisualStack(data);
    case "Fisheye":
      return renderFisheye(data, false);
    case "Fisheye Visual":
      return renderFisheye(data, true);
    case "Wall":
      return renderWall(data);
    case "Butter":
      return renderButter(data);
    case "Slot Machine":
      return renderSlotMachine(data);
    case "Silk":
      return renderSilk(data);
    case "Codestyle":
      return renderCodestyle(data, false);
    case "Codestyle Visual":
      return renderCodestyle(data, true);
    case "Branches":
      return renderBranches(data);
    case "Web":
      return renderWeb(data);
    case "Constellation":
      return renderConstellation(data);
    case "Record":
      return renderMagneticField("record",data,renderRecord(data));
    case "Magnetic Rose":
      return renderMagneticField("rose",data,renderMagneticRose(data));
    case "Native Design":
      return renderConversation(data);
    case "Native Design Money":
      return renderMoney(data);
    case "Native Design Map":
      return renderMap(data);
    case "Native Design Notifications":
      return renderNotificationScene(data);
    default:
      return renderShip(data, 1.0, false);
  }
}

/**
 * Reference-informed word wall and travelling lens. Positions are derived
 * solely from the lyric clock (no CSS keyframe reset on DOM updates).
 */
interface HeroWord {
  text:string; start:number; end:number; lineIndex:number; wordIndex:number; average:number; seed:number;
}
const heroTimelineCache=new WeakMap<RenderStageData["lines"],HeroWord[]>();
const heroLineCache=new WeakMap<RenderStageData["lines"][number],HeroWord[]>();
function heroLineWords(line:RenderStageData["lines"][number]):HeroWord[]{
  let words=heroLineCache.get(line);
  if(!words){words=line.words.map((w,i)=>({...w,lineIndex:line.index,wordIndex:i,average:line.averageWordDuration,
    seed:AnimationMath.stableSeed(`${line.index}:${i}:${w.text}`)}));heroLineCache.set(line,words);}
  return words;
}
function lastTimedIndex<T>(items:readonly T[],position:number,stamp:(item:T)=>number):number{
  let low=0,high=items.length;
  while(low<high){const mid=(low+high)>>>1;if(stamp(items[mid])<=position)low=mid+1;else high=mid;}
  return low-1;
}
function smoothArrival(age:number,duration:number):number{
  const t=MotionEasing.clamp01(age/Math.max(.004,duration));
  return t*t*(3-2*t);
}
function heroTrack(data:RenderStageData,plainFocal=false) {
  const current=data.currentLine??data.lines[0];
  if(!current)return {words:[] as HeroWord[],active:-1,focus:0,arrival:1};
  let words:HeroWord[];
  if(data.isPlain)words=heroLineWords(current);
  else{
    let cached=heroTimelineCache.get(data.lines);
    if(!cached){cached=data.lines.flatMap(heroLineWords).sort((a,b)=>a.start-b.start||a.lineIndex-b.lineIndex||a.wordIndex-b.wordIndex);
      heroTimelineCache.set(data.lines,cached);}
    words=cached;
  }
  const active=data.isPlain?Math.min(words.length-1,plainFocal?1:3):lastTimedIndex(words,data.position,w=>w.start);
  const word=words[active];
  const age=Math.max(0,data.position-(word?.start??data.position));
  // Even short syllables settle by the real next onset; no minimum duration
  // which overruns dense words and causes a focal-position jump.
  const interval=word?Math.max(.004,(words[active+1]?.start??word.end)-word.start):.25;
  const arrival=data.isPlain||active<=0?1:smoothArrival(age,Math.min(.30,interval*.86));
  return {words,active,focus:active<=0?Math.max(0,active):active-1+arrival,arrival};
}
function heroDimensions(data:RenderStageData){
  const h=Math.max(62,Math.min(data.size.height*.69,data.size.width*.65));
  const w=Math.max(82,Math.min(data.size.width*(data.compact?.72:.48),h*1.46));
  const scale=MotionEasing.clamp(data.textScale,.7,1.45);
  return {h,w,scale};
}
function heroBand(word:HeroWord){
  const dur=Math.max(.06,word.end-word.start);
  return AnimationMath.seeded(word.seed,3)<.22||
    (dur>word.average*1.35&&AnimationMath.seeded(word.seed,5)<.65);
}
function heroFont(word:HeroWord,limit:number,width:number,hasIcon:boolean){
  const count=Math.max(2,Array.from(word.text).length);
  // Reserve the highlight padding and semantic glyph so a long word has
  // predictable bounds rather than wrapping or spilling.
  return Math.max(10,Math.min(limit,width/(count*.61+(hasIcon?1.15:.45))));
}
function heroIcon(data:RenderStageData,word:HeroWord,size:number,age:number){
  const warm=AnimationMath.seeded(word.seed,7)<.18;
  return wordIconSvg(word.text,size,warm?"#f4d4a5":data.textColor,Math.max(.035,age));
}
function heroSurface(html:string,key:string,w:number,h:number):StyleRenderResult{
  return {html:`<div style="position:relative;width:${w.toFixed(2)}px;height:${h.toFixed(2)}px;overflow:visible;pointer-events:none">${html}</div>`,transitionKey:key};
}
function renderShip(data:RenderStageData,sway:number,withIcons:boolean):StyleRenderResult{
  const track=heroTrack(data);
  if(track.active<0)return {html:"",transitionKey:"ship-empty"};
  const {h,w,scale}=heroDimensions(data);
  const step=h*.185;
  const top=Math.max(0,track.focus-4);
  const center=(track.focus+top)/2;
  const rows:string[]=[];
  for(let i=Math.max(0,Math.floor(top)-1);i<=track.active;i++){
    const word=track.words[i],age=data.isPlain?1:Math.max(0,data.position-word.start);
    const t=data.isPlain?1:MotionEasing.clamp01(age/Math.min(.29,Math.max(.004,(track.words[i+1]?.start??word.end)-word.start)*.84));
    const land=t*t*(3-2*t);
    const weight=MotionEasing.clamp(Math.sqrt(Math.max(.06,word.end-word.start)/Math.max(.08,word.average)),.80,1.19);
    const varied=.80+.32*AnimationMath.seeded(word.seed,1);
    const fontSize=heroFont(word,step*.92*weight*varied*scale,w*.76,withIcons);
    const icon=withIcons?heroIcon(data,word,fontSize*.68,age):null;
    const d=track.focus-i;
    const opacity=(.38+.62*MotionEasing.clamp01(1-Math.abs(d)*.42))*MotionEasing.clamp01(1-(top-i))*land;
    if(opacity<=.001)continue;
    const side=AnimationMath.seeded(word.seed,2)*2-1;
    const x=side*w*.125+(1-land)*side*fontSize*.74;
    const y=(i-center)*step+(1-land)*fontSize*.42;
    const depth=-Math.max(0,d)*h*.025+(1-land)*h*.10;
    const band=heroBand(word);
    const color=band?"#161719":data.textColor;
    const bg=band?"background:#f8f7f5;padding:.015em .095em;border-radius:1px;":"";
    const angle=(AnimationMath.seeded(word.seed,9)*2-1)*3;
    rows.push(`<div data-hero-key="${word.lineIndex}:${word.wordIndex}" style="position:absolute;left:50%;top:50%;display:flex;align-items:center;gap:.13em;opacity:${opacity.toFixed(3)};transform:translate(-50%,-50%) translate3d(${x.toFixed(2)}px,${y.toFixed(2)}px,${depth.toFixed(2)}px) rotateX(${((1-land)*-22).toFixed(2)}deg) rotateZ(${angle.toFixed(2)}deg) scale(${(.84+.16*land).toFixed(3)});white-space:nowrap">
    <span style="font-family:${TeluguTypography.fontFamily(data.fontName,word.text)};font-size:${fontSize.toFixed(2)}px;line-height:${TeluguTypography.lineHeight(word.text)};font-weight:800;letter-spacing:${TeluguTypography.safeTracking(-fontSize*.034,word.text)}px;color:${color};${bg}">${escapeHtml(word.text)}</span>${icon??""}</div>`);
  }
  // A gentle camera tilt, tied to the track position so pausing does not keep
  // rotating the lyric wall or break seek reproducibility.
  const clock=data.position;
  const rx=Math.sin(clock*.65)*5*sway,ry=Math.sin(clock*.49+.4)*14*sway;
  return heroSurface(`<div style="position:absolute;inset:0;transform-style:preserve-3d;transform:perspective(${Math.max(260,h*2.7)}px) rotateX(${rx.toFixed(2)}deg) rotateY(${ry.toFixed(2)}deg)">${rows.join("")}</div>`,`ship-wall-${withIcons}`,w,h);
}

/** Chronological word selection, with a short landing transition that never advances timing. */
export function kineticStackProgress(line:NonNullable<RenderStageData["currentLine"]>,position:number,isPlain:boolean) {
  const words=line.words;
  let index=0;
  if(isPlain)index=Math.min(1,Math.max(0,words.length-1));
  else for(let i=0;i<words.length;i++)if(words[i].start<=position)index=i;
  const word=words[index];
  const age=word?Math.max(0,position-word.start):0;
  const duration=word?Math.max(.08,word.end-word.start):.3;
  const settle=isPlain||index===0?1:MotionEasing.easeOutCubic(age/Math.min(.24,duration*.65));
  return {index,center:index===0?0:index-1+settle,age};
}


function renderVisualStack(data:RenderStageData):StyleRenderResult{
  const track=heroTrack(data);
  if(track.active<0)return {html:"",transitionKey:"visual-empty"};
  const {h,w,scale}=heroDimensions(data);
  const step=h*.225;
  const top=Math.max(0,track.focus-3),center=(track.focus+top)/2;
  const rows:string[]=[];
  for(let i=Math.max(0,Math.floor(top)-1);i<=Math.min(track.words.length-1,track.active+1);i++){
    const word=track.words[i],age=data.isPlain?1:data.position-word.start;
    const future=age<0;
    const t=data.isPlain?1:MotionEasing.clamp01(age/Math.min(.28,Math.max(.004,(track.words[i+1]?.start??word.end)-word.start)*.84));
    const land=t*t*(3-2*t);
    const emphasis=MotionEasing.clamp(Math.sqrt(Math.max(.06,word.end-word.start)/Math.max(.08,word.average)),.82,1.15);
    const varied=.87+.23*AnimationMath.seeded(word.seed,4);
    const fontSize=heroFont(word,step*.97*scale*emphasis*varied,w*.91,true);
    const icon=heroIcon(data,word,fontSize*.67,Math.max(0,age));
    const d=track.focus-i;
    const opacity=future?0:(.64+.36*MotionEasing.clamp01(1-Math.abs(d)*.35))*land*MotionEasing.clamp01(1-(top-i));
    const side=AnimationMath.seeded(word.seed,2)*2-1;
    const x=side*w*.075+(1-land)*side*fontSize*.44;
    const y=(i-center)*step+(1-land)*fontSize*.42;
    const band=heroBand(word);
    const text=`<span style="font-family:${TeluguTypography.fontFamily(data.fontName,word.text)};font-size:${fontSize.toFixed(2)}px;line-height:1.02;font-weight:850;letter-spacing:${TeluguTypography.safeTracking(-fontSize*.032,word.text)}px;color:${band?"#161719":data.textColor};${band?"background:#f8f7f5;padding:.015em .11em;border-radius:1px;":""}">${escapeHtml(word.text)}</span>`;
    rows.push(`<div ${word.lineIndex===data.currentLine?.index?`data-verci-word="${word.wordIndex}"`:""} data-hero-key="${word.lineIndex}:${word.wordIndex}" style="position:absolute;left:50%;top:50%;display:flex;align-items:center;gap:${fontSize*.12}px;opacity:${opacity.toFixed(3)};transform:translate(-50%,-50%) translate3d(${x.toFixed(2)}px,${y.toFixed(2)}px,0) scale(${(.88+.12*land).toFixed(3)});white-space:nowrap">${side<0?icon??"":""}${text}${side>=0?icon??"":""}</div>`);
  }
  return heroSurface(rows.join(""),"visual-stack-wall",w,h);
}

function renderFisheye(data:RenderStageData,withIcons:boolean):StyleRenderResult {
  const track=heroTrack(data,true);
  if(track.active<0)return {html:"",transitionKey:"fisheye-empty"};
  const {h,w,scale}=heroDimensions(data);
  const rows:string[]=[];
  // Continuous 3-word lens. At the midpoint, a disappearing outer word
  // crosses the zero-opacity threshold as the next outer word enters, so
  // no jump in the visible plane or the retained word widths.
  for(let i=Math.max(0,Math.floor(track.focus)-1);i<=Math.min(track.words.length-1,Math.ceil(track.focus)+1);i++){
    const word=track.words[i],delta=i-track.focus,d=Math.abs(delta);
    if(d>=1.5)continue;
    const focusWeight=Math.pow(Math.max(0,1-Math.min(1,d)),1.35);
    const sideWeight=1-focusWeight;
    const opacity=(.42+.58*focusWeight)*MotionEasing.clamp01((1.5-d)*2);
    if(opacity<.002)continue;
    const age=data.isPlain?1:data.position-word.start;
    const fs=heroFont(word,h*.35*scale,w*.76,withIcons);
    const icon=withIcons?heroIcon(data,word,fs*.66,Math.max(0,age)):null;
    const wide=1.0+sideWeight*.13;
    const vertical=.31+.69*focusWeight;
    const y=delta*h*.29/(1+.20*d);
    const band=heroBand(word);
    const bandAmount=band?(data.isPlain?1:smoothArrival(Math.max(0,age),Math.min(.16,Math.max(.025,word.end-word.start)*.50))):0;
    const shade=Math.round(244-222*bandAmount);
    const bandStyle=band?`background:rgba(248,247,245,${bandAmount.toFixed(3)});padding:.025em .12em;clip-path:polygon(2% 0,98% 0,100% 100%,0 100%);`:"";
    const bandColor=band?`rgb(${shade},${shade},${shade})`:data.textColor;
    const leftIcon=AnimationMath.seeded(word.seed,2)>.50;
    rows.push(`<div ${word.lineIndex===data.currentLine?.index?`data-verci-word="${word.wordIndex}"`:""} data-hero-key="${word.lineIndex}:${word.wordIndex}" style="position:absolute;left:50%;top:50%;display:flex;align-items:center;gap:${fs*.10}px;opacity:${opacity.toFixed(3)};white-space:nowrap;transform:translate(-50%,-50%) translateY(${y.toFixed(2)}px) perspective(${h*2.25}px) rotateX(${(-delta*24).toFixed(2)}deg) skewX(${(delta*-2.5).toFixed(2)}deg) scale(${wide.toFixed(3)},${vertical.toFixed(3)});z-index:${Math.round(100-d*30)}">
    ${leftIcon?icon??"":""}<span style="font-family:${TeluguTypography.fontFamily(data.fontName,word.text)};font-size:${fs.toFixed(2)}px;font-weight:850;letter-spacing:${TeluguTypography.safeTracking(-fs*.045,word.text)}px;line-height:1.02;color:${bandColor};${bandStyle}">${escapeHtml(word.text)}</span>${leftIcon?"":icon??""}</div>`);
  }
  return heroSurface(rows.join(""),`fisheye-travelling-${withIcons}`,w,h);
}

const wallSegmenter = typeof Intl.Segmenter === "function" ? new Intl.Segmenter(undefined, { granularity: "grapheme" }) : null;
const wallGraphemeCache = new Map<string,string[]>();
function wallGraphemes(text:string):string[] {
  const cached=wallGraphemeCache.get(text);
  if(cached)return cached;
  const parts=TeluguTypography.needsClusterSafeAnimation(text)?[text]:
    wallSegmenter?Array.from(wallSegmenter.segment(text),part=>part.segment):Array.from(text);
  wallGraphemeCache.set(text,parts);
  if(wallGraphemeCache.size>256)wallGraphemeCache.delete(wallGraphemeCache.keys().next().value!);
  return parts;
}

const wallLineMetrics=new WeakMap<RenderStageData["lines"][number],{text:string;weight:number;word:VerciPhraseWord;count:number;rtl:boolean}[]>();
function wallWords(line:RenderStageData["lines"][number]){
  let metrics=wallLineMetrics.get(line);
  if(!metrics){metrics=line.words.map(word=>{
    const text=TeluguTypography.displayCased(word.text,true);
    const complex=TeluguTypography.needsClusterSafeAnimation(word.text);
    const count=Math.max(1,wallGraphemes(text).length);
    return {text,weight:complex?Array.from(word.text).length*.96:count*.68,word,count,rtl:/[\u0590-\u08ff]/u.test(text)};
  });wallLineMetrics.set(line,metrics);}
  return metrics;
}
function renderWall(data: RenderStageData): StyleRenderResult {
  // The reading column remains fixed; only its vertical position changes with lyric time.
  const activeIdx = verciPhraseLineIndex(data);
  const line = data.lines[activeIdx];
  if (!line) return { html: "", transitionKey: "wall-empty" };
  const width = data.size.width * .54;
  const fsBase = Math.max(12, Math.min(data.size.width * .052, data.size.height * .083) * data.textScale);
  const spacing = Math.max(20, Math.min(data.size.height * .19, fsBase * 1.38));
  const gapAfter = (i:number) => {
    const row = data.lines[i], next = data.lines[i+1];
    return row && next && next.start - row.end > 1.1 ? spacing * 1.65 : spacing;
  };
  const span = Math.max(.06, (data.lines[activeIdx + 1]?.start ?? line.end) - line.start);
  const progress = data.isPlain || activeIdx === data.lines.length-1 ? 0 : MotionEasing.clamp01((data.position-line.start)/span);
  const scroll = progress * gapAfter(activeIdx);
  const rows: string[] = [];
  const minR = Math.max(0, activeIdx - Math.ceil(data.size.height/spacing/2)-2);
  const maxR = Math.min(data.lines.length-1,activeIdx+Math.ceil(data.size.height/spacing/2)+2);
  for (let i = minR; i <= maxR; i++) {
    const ln = data.lines[i];
    let y = -scroll;
    for(let j=activeIdx;j<i;j++) y+=gapAfter(j);
    for(let j=i;j<activeIdx;j++) y-=gapAfter(j);
    const distance = Math.abs(y)/Math.max(1,spacing);
    if (Math.abs(y)>data.size.height*.65) continue;
    const words=wallWords(ln);
    const weight=words.reduce((sum,w)=>sum+w.weight,0)+(words.length-1)*.30;
    const fontSize = Math.max(8,Math.min(fsBase,width/Math.max(1,weight)));
    const mode = i % 5;
    const align = mode === 1 || mode === 4 ? "flex-end" : mode === 2 && words.length > 1 ? "space-between" : "flex-start";
    const rowOpacity = y <= 0 ? Math.max(.06,1-distance*.20) : Math.max(.20,1-distance*.29);
    const inner=words.map(({word,text,count,rtl},wordIndex)=>{
      const reveal=data.isPlain?1:MotionEasing.clamp01((data.position-word.start)/Math.max(.008,word.end-word.start));
      // One stable node per word. Give the currently sounding word a narrow
      // light-to-dim ink front; yesterday's/remainder words only require a
      // solid color. No per-grapheme DOM mutation or weight-dependent reflow.
      const direction=rtl?"270deg":"90deg";
      const edge=Math.min(.24,1/count);
      const front=100*reveal,soft=100*edge*.36;
      const ink=reveal>=1?"color:#fff;":reveal<=0?"color:rgba(255,255,255,.31);":
        `color:transparent;background:linear-gradient(${direction},#fff ${Math.max(0,front-soft).toFixed(1)}%,rgba(255,255,255,.31) ${Math.min(100,front+soft).toFixed(1)}%);background-clip:text;-webkit-background-clip:text;`;
      const rise=Math.sin(Math.PI*reveal)*fontSize*.045;
      return `<span data-key="wall:${ln.index}:${wordIndex}" style="display:inline-block;font-family:${TeluguTypography.fontFamily(data.fontName,word.text)};font-size:${fontSize.toFixed(2)}px;font-weight:800;white-space:nowrap;transform:translateY(${(-rise).toFixed(2)}px);${ink}">${escapeHtml(text)}</span>`;
    }).join("");
    rows.push(`<div data-verci-wall-row="${ln.index}" data-key="wall:${ln.index}" data-hero-key="wall:${ln.index}" style="position:absolute;left:50%;top:50%;width:${width}px;display:flex;align-items:baseline;justify-content:${align};gap:${fontSize*.28}px;opacity:${rowOpacity.toFixed(3)};transform:translate(-50%,-50%) translateY(${y.toFixed(2)}px);line-height:${TeluguTypography.lineHeight(ln.text)}">${inner}</div>`);
  }
  // A constant transition key keeps the same stage instead of crossfading on every row.
  return {html:`<div data-verci-wall style="position:relative;width:100%;height:100%;overflow:hidden;mask-image:linear-gradient(transparent,#000 14%,#000 84%,transparent)">${rows.join("")}</div>`,transitionKey:"wall-scroll"};
}

type VerciPhraseWord = NonNullable<RenderStageData["currentLine"]>["words"][number];
function verciPhraseLineIndex(data:RenderStageData):number {
  if(data.isPlain)return data.currentLineIndex??0;
  return Math.max(0,lastTimedIndex(data.lines,data.position,l=>l.start));
}

const phraseGroupCache=new WeakMap<RenderStageData["lines"][number],Map<number,VerciPhraseWord[][]>>();
const emptyPhrase:VerciPhraseWord[]=[];
function phraseGroups(line:RenderStageData["lines"][number]|undefined,count:number):VerciPhraseWord[][]{
  if(!line)return [];
  let counts=phraseGroupCache.get(line);if(!counts){counts=new Map();phraseGroupCache.set(line,counts);}
  let groups=counts.get(count);if(!groups){groups=[];for(let i=0;i<line.words.length;i+=count)groups.push(line.words.slice(i,i+count));counts.set(count,groups);}
  return groups;
}
// Word groups and animations are calculated from the actual playback position, never wall time.
function verciPhrase(data:RenderStageData,count:number) {
  const lines=data.lines;
  const idx=verciPhraseLineIndex(data);
  const line=lines[idx];
  if(!line)return null;
  const active=data.isPlain?0:Math.max(0,lastTimedIndex(line.words,data.position,w=>w.start));
  const start=Math.floor(active/count)*count;
  const words=phraseGroups(line,count)[Math.floor(start/count)]??emptyPhrase;
  const priorLine=start===0?lines[idx-1]:line;
  const priorStart=start>0?start-count:Math.max(0,Math.floor(((priorLine?.words.length??1)-1)/count)*count);
  const previous=phraseGroups(priorLine,count)[Math.floor(priorStart/count)]??emptyPhrase;
  const elapsed=data.isPlain?1:Math.max(0,data.position-(words[0]?.start??line.start));
  return {line,words,previous,active:active-start,start,elapsed};
}

// Additional original silhouettes are only used when an actual lyric word matches their meaning.
const verciPhraseIcons:Array<[RegExp,string]> = [
  [/\b(boat|ship|sail|sailing)\b/i,'<path fill="currentColor" d="M11 2h2v3l7 9h-7v2h9l-3 4H5l-3-4h9v-2H4l7-9z"/>'],
  [/\b(heart|love|kiss|soul)\b/i,'<path fill="currentColor" d="M12 21 3.5 12.4C-2 6 6 1 12 7c6-6 14-1 8.5 5.4z"/>'],
  [/\b(sun|sunny|morning|daylight)\b/i,'<circle fill="currentColor" cx="12" cy="12" r="5"/><path stroke="currentColor" stroke-width="2" stroke-linecap="round" d="M12 1v3m0 16v3M1 12h3m16 0h3M4 4l2 2m12 12 2 2M4 20l2-2M18 6l2-2"/>'],
  [/\b(moon|midnight|night)\b/i,'<path fill="currentColor" d="M20.8 15.3A9 9 0 0 1 8.7 3.2 9.5 9.5 0 1 0 20.8 15.3z"/>'],
  [/\b(bird|birds|fly|flying|wings)\b/i,'<path fill="currentColor" d="M2 6c5 0 8 3 10 6 2-3 5-6 10-6-2 6-5 9-10 12C7 15 4 12 2 6z"/>'],
  [/\b(flower|flowers|rose|garden|bloom)\b/i,'<path fill="currentColor" d="M12 2c3-2 5 1 4 4 4-2 7 2 4 5 4 3 0 7-4 5 1 4-6 5-7 1-4 2-8-2-5-5-3-4 1-7 5-5-1-4 1-6 3-5zm0 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM11 19h2v4h-2z"/>'],
  [/\b(city|home|house|door|room)\b/i,'<path fill="currentColor" d="M2 11 12 2l10 9-2 2-2-2v10h-5v-6h-3v6H6V11l-2 2z"/>'],
  [/\b(road|drive|driving|car)\b/i,'<path fill="currentColor" d="m5 4-3 9v6h4v-3h12v3h4v-6l-3-9H5zm1.5 2h11l1.5 5H5zM6 12a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zm12 0a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3z"/>'],
  [/\b(rain|water|tear|tears|ocean)\b/i,'<path fill="currentColor" d="M12 1C9 7 5 11 5 15a7 7 0 0 0 14 0c0-4-4-8-7-14z"/>'],
  [/\b(eye|eyes|see|look|watch)\b/i,'<path fill="currentColor" d="M1 12c7-10 15-10 22 0-7 10-15 10-22 0zm11-4a4 4 0 1 0 0 8 4 4 0 0 0 0-8z"/>'],
  [/\b(hand|hands|hold|touch)\b/i,'<path fill="currentColor" d="M7 12V6a2 2 0 0 1 3 0V3a1.6 1.6 0 1 1 3 0v7-5a1.6 1.6 0 0 1 3 0v6-3a1.6 1.6 0 0 1 3 0v8c0 4-3 7-7 7s-6-3-9-7a2 2 0 0 1 3-3z"/>'],
  [/\b(mountain|mountains|hill|hills)\b/i,'<path fill="currentColor" d="m1 21 9-16 4 7 3-5 6 14z"/>'],
  [/\b(sleep|dream|dreams|bed)\b/i,'<path fill="currentColor" d="M2 8h3v7h17v6h-3v-3H5v3H2zm5 1h5v5H7zm7 1h5a3 3 0 0 1 3 3v1h-8z"/>'],
];
const phraseIconCache=new Map<string,string|null>();
function verciPhraseIcon(text:string,size:number,age:number):string|null {
  let silhouette=phraseIconCache.get(text);
  if(silhouette===undefined){silhouette=verciPhraseIcons.find(([re])=>re.test(text))?.[1]??null;phraseIconCache.set(text,silhouette);if(phraseIconCache.size>768)phraseIconCache.delete(phraseIconCache.keys().next().value!);}
  if(silhouette)return `<svg aria-hidden="true" viewBox="0 0 24 24" width="${Math.max(1,Math.round(size))}" height="${Math.max(1,Math.round(size))}" style="flex:none;display:inline-block;color:#fff">${silhouette}</svg>`;
  return wordIconSvg(text,size,"#fff",age);
}
const phraseWidthCache=new Map<string,{width:number,icon:boolean}>();
function verciWordWidth(w:VerciPhraseWord,icons:boolean):number{
  let metric=phraseWidthCache.get(w.text);
  if(!metric){
    const width=TeluguTypography.needsClusterSafeAnimation(w.text)?w.text.length*.91:Math.max(1,Array.from(w.text).length)*.63;
    metric={width,icon:verciPhraseIcon(w.text,1,1)!==null};
    phraseWidthCache.set(w.text,metric);
    if(phraseWidthCache.size>768)phraseWidthCache.delete(phraseWidthCache.keys().next().value!);
  }
  return metric.width+(icons&&metric.icon?1.10:0);
}
const phraseFontCache=new WeakMap<VerciPhraseWord[],Map<string,number>>();
const phraseRowsCache=new WeakMap<VerciPhraseWord[],Map<string,VerciPhraseWord[][]>>();
function verciPhraseFont(data:RenderStageData,words:VerciPhraseWord[],width:number,base:number,icons:boolean,rows:number,reserved=0):number{
  let cache=phraseFontCache.get(words);if(!cache){cache=new Map();phraseFontCache.set(words,cache);}
  const key=`${width}:${base}:${data.textScale}:${icons}:${rows}:${reserved}`;
  const cached=cache.get(key);if(cached!==undefined)return cached;
  const units=words.reduce((sum,w)=>sum+verciWordWidth(w,icons),0)+Math.max(0,words.length-1)*.24;
  const widest=Math.max(1,...words.map(w=>verciWordWidth(w,icons)));
  let fs=Math.max(7,Math.min(base*data.textScale,width/Math.max(widest,reserved+units/rows)));
  if(rows>1)while(fs>7&&verciPhraseRows(words,fs,width,icons).length>2)fs*=.92;
  if(cache.size>=12)cache.clear();cache.set(key,fs);return fs;
}
function verciPhraseRows(words:VerciPhraseWord[],fs:number,width:number,icons:boolean):VerciPhraseWord[][] {
  let cache=phraseRowsCache.get(words);if(!cache){cache=new Map();phraseRowsCache.set(words,cache);}
  const key=`${fs}:${width}:${icons}`;const cached=cache.get(key);if(cached)return cached;
  const rows:VerciPhraseWord[][]=[];
  let row:VerciPhraseWord[]=[],used=0;
  for(const word of words){
    const next=verciWordWidth(word,icons)*fs+(row.length?fs*.24:0);
    if(row.length&&used+next>width){rows.push(row);row=[];used=0;}
    row.push(word);used+=verciWordWidth(word,icons)*fs+(row.length>1?fs*.24:0);
  }
  if(row.length)rows.push(row);
  if(cache.size>=18)cache.clear();cache.set(key,rows);
  return rows;
}
function verciPhraseAdvance(age:number,duration:number,isPlain:boolean):number{
  return isPlain?1:smoothArrival(Math.max(0,age),Math.min(.38,Math.max(.020,duration*.82)));
}
const phraseSettledHtmlCache=new WeakMap<VerciPhraseWord,Map<string,string>>();
function verciPhraseWordHtml(word:VerciPhraseWord,fs:number,data:RenderStageData,kind:"butter"|"silk",streak:number):string{
  const age=data.isPlain?1:data.position-word.start;
  const land=verciPhraseAdvance(age,word.end-word.start,data.isPlain);
  const blur=(1-land)*(kind==="silk"?Math.min(12,fs*.24):Math.min(9,fs*.18));
  const staticFrame=land>=1&&(data.isPlain||age>1.2)&&(kind==="silk"||streak>=130);
  const cacheKey=`${fs}:${data.fontName}:${kind}:${data.isPlain}`;
  let cached=staticFrame?phraseSettledHtmlCache.get(word):undefined;
  if(staticFrame&&cached?.has(cacheKey))return cached.get(cacheKey)!;
  const opacity=(kind==="silk"?.08:.10)+(kind==="silk"?.92:.90)*land;
  const icon=verciPhraseIcon(word.text,fs*.83,Math.max(0,age));
  const highlight=kind==="butter"?`background:linear-gradient(110deg, #f4f4f4 ${streak-17}%, #e0e0e0 ${streak-8}%, #fff ${streak-3}%, #fff ${streak+2}%, #f4f4f4 ${streak+15}%);background-clip:text;-webkit-background-clip:text;color:transparent;`:"color:#fff;";
  const html=`<span data-verci-phrase-word data-key="phrase:${word.start}:${escapeHtml(word.text)}" style="display:inline-flex;align-items:center;gap:.16em;font-family:${TeluguTypography.fontFamily(data.fontName,word.text)};font-size:${fs}px;font-weight:850;letter-spacing:${TeluguTypography.safeTracking(-.25,word.text)}px;line-height:${TeluguTypography.lineHeight(word.text)};white-space:nowrap;opacity:${opacity.toFixed(3)};filter:${blur<.01?"none":`blur(${blur.toFixed(2)}px)`};transform:${kind==="butter"&&land<1?`translateX(${((1-land)*fs*.16).toFixed(2)}px)`:"none"}">${icon??""}<span style="${highlight}">${escapeHtml(word.text)}</span></span>`;
  if(staticFrame){if(!cached){cached=new Map();phraseSettledHtmlCache.set(word,cached);}if(cached.size>=10)cached.clear();cached.set(cacheKey,html);}
  return html;
}
function verciPhraseBody(words:VerciPhraseWord[],fs:number,width:number,data:RenderStageData,kind:"butter"|"silk",sweep:number):string {
  return verciPhraseRows(words,fs,width,true).map(row=>`<div style="display:flex;align-items:center;justify-content:center;gap:${fs*.24}px;min-height:${fs*1.17}px">${row.map(word=>verciPhraseWordHtml(word,fs,data,kind,sweep)).join("")}</div>`).join("");
}

function renderButter(data: RenderStageData): StyleRenderResult {
  const phrase=verciPhrase(data,5);
  if(!phrase||!phrase.words.length)return {html:"",transitionKey:"butter-empty"};
  const width=data.size.width*.54;
  const fs=verciPhraseFont(data,phrase.words,width,Math.min(data.size.width*.069,data.size.height*.12),true,1.65);
  const land=data.isPlain?1:smoothArrival(phrase.elapsed,.36);
  // The specular streak moves within the glyphs, not on the backdrop.
  const streak=data.isPlain?130:-30+160*MotionEasing.clamp01(phrase.elapsed/.85);
  const prior=phrase.previous.length&&!data.isPlain&&land<1;
  const prevFs=verciPhraseFont(data,phrase.previous,width,Math.min(data.size.width*.069,data.size.height*.12),true,1.65);
  const body=verciPhraseBody(phrase.words,fs,width,data,"butter",streak);
  return {html:`<div data-verci-butter style="position:relative;width:100%;height:100%;display:grid;place-items:center">${prior?`<div data-key="butter:${phrase.previous[0].start}" aria-hidden="true" style="position:absolute;left:50%;top:50%;width:${width}px;transform:translate(-50%,-50%) translateX(${-land*width*.19}px);opacity:${1-land};filter:blur(${land*7}px)">${verciPhraseBody(phrase.previous,prevFs,width,data,"butter",130)}</div>`:""}<div data-key="butter:${phrase.words[0].start}" style="width:${width}px;transform:${land<1?`translateX(${((1-land)*width*.12).toFixed(2)}px)`:"none"};opacity:${(.28+.72*land).toFixed(3)}">${body}</div></div>`,transitionKey:"butter-flow"};
}

function renderSlotMachine(data: RenderStageData): StyleRenderResult {
  const phrase=verciPhrase(data,3);
  if(!phrase||!phrase.words.length)return {html:"",transitionKey:"slot-empty"};
  const width=data.size.width*.45;
  const iconWords=phrase.words.filter(w=>verciWordWidth(w,true)>verciWordWidth(w,false));
  const fs=verciPhraseFont(data,phrase.words,width,Math.min(data.size.width*.065,data.size.height*.12),false,1,iconWords.length?1.40:0);
  const iconWordIndex=data.isPlain?(iconWords.length?0:-1):lastTimedIndex(iconWords,data.position,w=>w.start);
  const currentIconWord=iconWords[iconWordIndex];
  const previousIconWord=iconWords[iconWordIndex-1];
  const iconLand=currentIconWord?(data.isPlain?1:smoothArrival(data.position-currentIconWord.start,Math.min(.19,Math.max(.02,(iconWords[iconWordIndex+1]?.start??currentIconWord.end)-currentIconWord.start)*.74))):0;
  const iconSlot=iconWords.length?`<span data-key="slot-icon:${phrase.words[0].start}" style="position:relative;flex:none;width:${fs*1.16}px;height:${fs*1.16}px;display:grid;place-items:center">${previousIconWord&&iconLand<1?`<span style="position:absolute;opacity:${(1-iconLand).toFixed(3)};transform:translateY(${-iconLand*fs*.20}px)">${verciPhraseIcon(previousIconWord.text,fs*1.16,1)??""}</span>`:""}${currentIconWord?`<span style="position:absolute;opacity:${iconLand.toFixed(3)};transform:translateY(${(1-iconLand)*fs*.36}px)">${verciPhraseIcon(currentIconWord.text,fs*1.16,Math.max(.04,data.position-currentIconWord.start))??""}</span>`:""}</span>`:"";
  const phraseLand=data.isPlain?1:smoothArrival(phrase.elapsed,.26);
  const oldIconWord=phrase.previous.filter(w=>verciWordWidth(w,true)>verciWordWidth(w,false)).at(-1);
  const priorFs=verciPhraseFont(data,phrase.previous,width,Math.min(data.size.width*.065,data.size.height*.12),false,1,oldIconWord?1.4:0);
  const rowHeight=(phrase.previous.length&&phraseLand<1?priorFs+(fs-priorFs)*phraseLand:fs)*1.5;
  const prior=phrase.previous.length&&phraseLand<1?`<div aria-hidden="true" style="position:absolute;inset:0;display:flex;align-items:center;justify-content:center;gap:${priorFs*.27}px;opacity:${1-phraseLand};transform:translateY(${-phraseLand*priorFs*.7}px);filter:blur(${phraseLand*4}px);font-size:${priorFs}px;color:#fff;font-weight:850;white-space:nowrap">${oldIconWord?verciPhraseIcon(oldIconWord.text,priorFs*1.16,1):""}${phrase.previous.map(w=>`<span style="font-family:${TeluguTypography.fontFamily(data.fontName,w.text)}">${escapeHtml(w.text)}</span>`).join("")}</div>`:"";
  const words=phrase.words.map((word,local)=>{
    const age=data.isPlain?1:data.position-word.start;
    const letters=wallGraphemes(word.text);
    const available=Math.max(.008,Math.min(word.end,phrase.words[local+1]?.start??word.end)-word.start);
    const span=Math.min(.34,available*.92);
    const step=Math.min(.030,span*.32/Math.max(1,letters.length-1));
    const duration=Math.max(.004,span-step*Math.max(0,letters.length-1));
    const html=letters.map((letter,i)=>{
      const land=data.isPlain?1:smoothArrival(Math.max(0,age-i*step),duration);
      if(land>=1)return `<span data-verci-slot-letter style="display:inline-block;transform:none;opacity:1;filter:none">${escapeHtml(letter)}</span>`;
      return `<span data-verci-slot-letter style="display:inline-block;transform:translateY(${(-1.08*(1-land)*fs).toFixed(2)}px) rotateX(${(-48*(1-land)).toFixed(2)}deg);opacity:${(.03+.97*land).toFixed(3)};filter:blur(${((1-land)*Math.min(4,fs*.08)).toFixed(2)}px)">${escapeHtml(letter)}</span>`;
    }).join("");
    return `<span data-verci-word="${phrase.start+local}" data-key="slot:${word.start}:${local}" style="font-family:${TeluguTypography.fontFamily(data.fontName,word.text)};font-size:${fs}px;font-weight:850;line-height:${TeluguTypography.lineHeight(word.text)};white-space:nowrap;color:#fff;letter-spacing:${TeluguTypography.safeTracking(-.15,word.text)}px">${html}</span>`;
  }).join("");
  return {html:`<div data-verci-slot-row style="position:relative;width:${width}px;display:flex;align-items:center;justify-content:center;gap:${fs*.27}px;height:${rowHeight.toFixed(2)}px;overflow:hidden;perspective:520px">${prior}${iconSlot}${words}</div>`,transitionKey:"slot-flow"};
}

function renderSilk(data: RenderStageData): StyleRenderResult {
  const phrase=verciPhrase(data,5);
  if(!phrase||!phrase.words.length)return {html:"",transitionKey:"silk-empty"};
  const width=data.size.width*.44;
  const base=Math.min(data.size.width*.063,data.size.height*.105);
  const fs=verciPhraseFont(data,phrase.words,width,base,true,1.55);
  const priorFs=verciPhraseFont(data,phrase.previous,width,base,true,1.55);
  const land=data.isPlain?1:smoothArrival(phrase.elapsed,.46);
  const lingering=Math.exp(-Math.max(0,phrase.elapsed-.36)*2.4);
  const body=verciPhraseBody(phrase.words,fs,width,data,"silk",130);
  const bodyRows=verciPhraseRows(phrase.words,fs,width,true).length;
  const previousRows=verciPhraseRows(phrase.previous,priorFs,width,true).length;
  const priorAlpha=(1-.80*land)*lingering;
  const prior=phrase.previous.length&&!data.isPlain&&priorAlpha>.004?
    `<div data-key="silk:${phrase.previous[0].start}" aria-hidden="true" style="position:absolute;left:50%;top:50%;width:${width}px;transform:translate(-50%,-50%) translateY(${(-(priorFs*previousRows*.59+fs*bodyRows*.59+fs*.38)*land).toFixed(2)}px);filter:${land>0?`blur(${(7*land).toFixed(2)}px)`:"none"};opacity:${priorAlpha.toFixed(3)}">${verciPhraseBody(phrase.previous,priorFs,width,data,"silk",130)}</div>`:"";
  return {html:`<div data-verci-silk style="position:relative;width:100%;height:100%;display:grid;place-items:center">${prior}<div data-key="silk:${phrase.words[0].start}" style="width:${width}px;transform:${land<1?`translateY(${((1-land)*fs*.24).toFixed(2)}px)`:"none"}">${body}</div></div>`,transitionKey:"silk-focus"};

}

const FIRST_PERSON = new Set(["i", "im", "i'm", "ive", "i've", "id", "i'd", "ill", "i'll", "me", "my"]);
const OTHER_PERSON = new Set(["you", "youre", "you're", "your", "youve", "you've", "youll", "you'll", "u", "ur", "she", "shes", "she's", "he", "hes", "he's", "her", "him"]);

function renderCodestyle(data: RenderStageData, withIcons: boolean): StyleRenderResult {
  const line = data.currentLine ?? data.lines[0];
  if (!line) return { html: "", transitionKey: "code-empty" };
  const lineIndex=verciPhraseLineIndex(data);
  const current=data.lines[lineIndex]??line;
  const previousLines=data.lines.slice(Math.max(0,lineIndex-3),lineIndex+1);
  const span=Math.min(.32,Math.max(.025,(data.lines[lineIndex+1]?.start??current.end)-current.start)*.78);
  const arrival=data.isPlain||lineIndex===0?1:smoothArrival(data.position-current.start,span);
  const focus=lineIndex===0?0:lineIndex-1+arrival;
  const rowStep=Math.max(24,Math.min(data.size.height*.122,data.size.width*.085));
  const cursorColor = "#ff302e";
  const cursorOpacity=data.isPlain||!data.isPlaying?1:.42+.58*(.5+.5*Math.sin(Math.PI*2*data.position*1.1));
  const activeWord=data.isPlain?Math.max(0,current.words.length-1):Math.max(0,lastTimedIndex(current.words,data.position,w=>w.start));

  const renderRow = (ln: typeof line, isCurrent: boolean): string => {
    const fs = Math.max(18, Math.min(data.size.height * 0.077 * data.textScale, data.size.width * 0.66 / (Math.max(12, ln.text.length) * 0.65)));
    if (TeluguTypography.needsClusterSafeAnimation(ln.text)) {
      const font = TeluguTypography.fontFamily(data.fontName, ln.text);
      const html = ln.words
        .map((w,wi) => {
          const age = data.isPlain ? 0.8 : data.position - w.start;
          const active = isCurrent && !data.isPlain && data.position >= w.start && data.position < w.end;
          const pop = data.isPlain ? 1 : 1 + .08 * Math.exp(-Math.max(0,age)/.14);
          const opacity=!isCurrent||data.isPlain?1:smoothArrival(Math.max(0,age),Math.min(.12,Math.max(.02,w.end-w.start)*.60));
          const cursor=isCurrent&&wi===activeWord&&age>=0?`<span aria-hidden="true" style="position:absolute;left:100%;top:0;width:${Math.max(4,fs*.18)}px;height:1em;background:${cursorColor};opacity:${cursorOpacity}"></span>`:"";
          return `<span data-key="code-word:${ln.index}:${wi}" style="position:relative;display:inline-block;opacity:${opacity};font-family:${font};font-size:${(fs * 1.05).toFixed(1)}px;font-weight:700;color:${active ? "#ddd9ff" : "#98a5e3"};transform:scale(${pop.toFixed(3)})">${escapeHtml(w.text)}${cursor}</span>`;
        })
        .join("");

      return `<div style="display:flex;align-items:center;justify-content:center;flex-wrap:wrap;gap:10px">${html}</div>`;
    }

    const seed = Math.round(ln.start * 1000) + ln.text.length * 7;
    const isComment = AnimationMath.seeded(seed, 1) < 0.14;
    

    const parts = ln.words.map((w, wi) => {
      const bare = w.text.toLowerCase().replace(/[^a-z']/g, "");
      const cleaned = w.text.toLowerCase().replace(/^[,.;:!?\-–—"'()[\]]+|[,.;:!?\-–—"'()[\]]+$/g, "") || w.text.toLowerCase();
      const active = isCurrent && !data.isPlain && data.position >= w.start && data.position < w.end;
      const roleColor = active ? "#e2dfff" : isComment
        ? "#9ea6b3"
        : FIRST_PERSON.has(bare)
          ? "#b0bbff"
          : OTHER_PERSON.has(bare)
            ? "#aba7ff"
            : wi === ln.words.length - 1 && ln.words.length > 1
              ? "#ffffff"
              : "#8fabff";
      const age = data.isPlain ? 0.8 : data.position - w.start;
      const pop = data.isPlain ? 1 : 1 + 0.08 * Math.exp(-Math.max(0,age)/.12)*Math.cos(18*Math.max(0,age));
      const chars=wallGraphemes(cleaned);
      const reveal=data.isPlain||!isCurrent?1:MotionEasing.clamp01(age/Math.min(.36,Math.max(.10,(w.end-w.start)*.75)));
      const typedCount=Math.min(chars.length,Math.max(0,Math.ceil(chars.length*reveal)));
      const typed=chars.slice(0,typedCount).join("");
      const opacity=!isCurrent||data.isPlain?1:smoothArrival(Math.max(0,age),Math.min(.09,Math.max(.015,w.end-w.start)*.52));
      const cursor=isCurrent&&wi===activeWord&&age>=0?`<span aria-hidden="true" style="position:absolute;display:inline-block;width:${Math.max(5,fs*.20)}px;height:1.08em;background:${cursorColor};opacity:${cursorOpacity.toFixed(3)};z-index:2"></span>`:"";
      // Hidden remainder reserves the final token width. The cursor is
      // absolute and cannot shove already-typed glyphs or the row sideways.
      const typedInk=`${escapeHtml(typed)}${cursor}<span aria-hidden="true" style="visibility:hidden">${escapeHtml(chars.slice(typedCount).join(""))}</span>`;
      const wrap = !isComment && wi === ln.words.length - 1 && ln.words.length > 1;
      const prefix = isComment ? (wi === 0 ? `// ` : ` `) : wi > 0 ? `<span style="color:rgba(143,171,255,0.75)">.</span>` : "";
      const tokenBg = "";
      const inner = wrap
        ? `<span style="color:rgba(143,171,255,0.75)">(</span><span style="color:#fff">${typedInk}</span><span style="color:rgba(143,171,255,0.75)">)</span>`
        : `<span style="color:${roleColor}">${typedInk}</span>`;
      const semi = !isComment && wi === ln.words.length - 1 && AnimationMath.seeded(seed, 3) < 0.65 ? `<span style="color:rgba(143,171,255,0.75)">;</span>` : "";
      return `<span data-key="code-word:${ln.index}:${wi}" style="position:relative;display:inline-block;opacity:${opacity};${tokenBg}transform:translateY(${data.isPlain ? 0 : -Math.exp(-Math.max(0,age)/.12)*3}px) scale(${pop.toFixed(3)});text-shadow:${active?`0 0 8px ${AnimationMath.rgba(roleColor,0.26)}`:"none"}">${prefix}${withIcons ? wordIconSvg(w.text, fs*.7, "#a5b1ff", Math.max(0,age)) ?? "" : ""}${inner}${semi}</span>`;
    });


    return `<div>
      <div style="display:flex;align-items:center;justify-content:center;flex-wrap:wrap;font-family:${TeluguTypography.monoFamily("a")};font-size:${fs.toFixed(1)}px;font-weight:700;line-height:1.25">${parts.join("")}</div>
      
    </div>`;
  };

  const rows=previousLines.map(ln=>{
    const delta=ln.index-focus, distance=Math.abs(delta), isCurrent=ln.index===lineIndex;
    const entering=isCurrent?arrival:1;
    const opacity=(.44+.56*MotionEasing.clamp01(1-distance))*entering*MotionEasing.clamp01(3-distance);
    if(opacity<.004)return "";
    const blur=3.2*MotionEasing.clamp01(distance);
    return `<div data-key="code-line:${ln.index}" style="position:absolute;left:50%;top:50%;width:100%;transform:translate(-50%,-50%) translateY(${(delta*rowStep).toFixed(2)}px);opacity:${opacity.toFixed(3)};filter:${blur<.02?"none":`blur(${blur.toFixed(2)}px)`}">${renderRow(ln,isCurrent)}</div>`;
  }).join("");
  return {html:`<div style="position:relative;width:76%;height:100%;pointer-events:none">${rows}</div>`,
    transitionKey:`code-${withIcons}`};
}


/** Compact timed node field. Keep graph membership stable within a lyric chunk. */
function secondaryGraphWords(data: RenderStageData, line: NonNullable<RenderStageData["currentLine"]>, count: number) {
  if(data.isPlain) return line.words.slice(0,count);
  const index=kineticStackProgress(line,data.position,false).index;
  return line.words.slice(Math.floor(index/count)*count,Math.floor(index/count)*count+count);
}
function secondaryGraphLabel(ctx: CanvasRenderingContext2D, data: RenderStageData, word: {text:string;start:number;end:number}, x:number,y:number, active:boolean, width:number, base:number) {
  const life=data.isPlain?0:Math.max(0,data.position-word.end);
  const opacity=active?1:data.isPlain?.64:Math.max(.13,.62*Math.exp(-life*.6));
  const fs=Math.max(9,Math.min(base*(active?1.24:.90),width/Math.max(1,Array.from(word.text).length*.53)));
  ctx.save();ctx.globalAlpha*=opacity;ctx.font=(active?"750 ":"450 ")+fs.toFixed(1)+"px "+TeluguTypography.fontFamily(data.fontName,word.text);
  ctx.textAlign="center";ctx.textBaseline="middle";ctx.fillStyle=active?"#fff":"#e8e8ee";
  if(active){ctx.shadowColor="rgba(255,255,255,.42)";ctx.shadowBlur=6;}
  ctx.fillText(word.text,x,y,width);ctx.restore();
}
type SecondaryGraphWord={text:string;start:number;end:number};

// Keep equal-onset words in the same graph chunk; an index-based slice could
// otherwise skip the last word in a fast or simultaneous phrase.
function secondaryTimelineGraphWords(data:RenderStageData,line:NonNullable<RenderStageData["currentLine"]>,count:number) {
  const words=line.words;if(data.isPlain)return words.slice(0,count);
  const index=kineticStackProgress(line,data.position,false).index;
  let lo=0;
  while(lo<words.length){
    let hi=Math.min(words.length,lo+count);
    while(hi<words.length&&words[hi-1].start===words[hi].start)hi++;
    if(index<hi)return words.slice(lo,hi);
    lo=hi;
  }
  return [];
}
// Outgoing geometry is frozen at the last legal time before the new chunk;
// calculated solely from playback position, never an accumulated animation
// clock. No future lyric is rendered, and a seek produces the same frame.
function secondaryGraphOutgoing(data:RenderStageData,line:NonNullable<RenderStageData["currentLine"]>,words:readonly SecondaryGraphWord[]) {
  const first=words[0];if(data.isPlain||!first)return null;
  const age=data.position-first.start;
  if(age<0||age>=.22)return null;
  if(line.index===0&&first===line.words[0])return null;
  const position=first.start-1e-6;
  const previousIndex=verciPhraseLineIndex({...data,position});
  const previousLine=data.lines[previousIndex];if(!previousLine)return null;
  const priorData={...data,position,currentLine:previousLine,currentLineIndex:previousIndex};
  if(previousLine===line&&secondaryTimelineGraphWords(priorData,previousLine,8)[0]===first)return null;
  const t=smoothArrival(age,.22);
  return {data:priorData,outgoing:1-t,incoming:.08+.92*t};
}

// Shared deterministic timeline geometry. The stem target for every word is
// reached *before* its true onset, even for compressed or irregular word spans.
// Simultaneous onsets are grouped; no branch is ever drawn past the stem tip.
export function branchAnchor(index:number,count:number):number {
  return count<=1?.5:.055+.89*index/(count-1);
}
export function branchStemProgress(words:readonly SecondaryGraphWord[],position:number,isPlain=false):number {
  if(!words.length)return 0;
  if(isPlain)return 1;
  const first=words[0],last=words[words.length-1];
  let previousTime=first.start-.25,previousValue=0;
  const knots:Array<{time:number;value:number}>=[];
  for(let i=0;i<words.length;i++){
    const time=Math.max(previousTime,words[i].start-.035);
    const value=Math.min(1,branchAnchor(i,words.length)+.025);
    if(knots.length&&time<=knots[knots.length-1].time)knots[knots.length-1].value=value;
    else knots.push({time,value});
  }
  knots.push({time:Math.max(last.end,knots[knots.length-1].time+.12),value:1});
  for(const knot of knots){
    if(position<knot.time)
      return previousValue+(knot.value-previousValue)*smoothArrival(position-previousTime,knot.time-previousTime);
    previousTime=knot.time;previousValue=knot.value;
  }
  return 1;
}
function secondaryBranchStemY(t:number,index:number):number {
  return .50+.030*Math.sin(Math.PI*t)*Math.sin(6.4*Math.PI*t+index*.69);
}
function secondaryGraphArrival(word:SecondaryGraphWord,data:RenderStageData):number {
  return data.isPlain?1:smoothArrival(data.position-word.start,Math.max(.09,Math.min(.26,(word.end-word.start)*.65)));
}
function renderBranches(data: RenderStageData,allowTransition=true,outgoing=false): StyleRenderResult {
  const line=data.lines[verciPhraseLineIndex(data)]??data.lines[0];if(!line)return {html:"",transitionKey:"branches-empty"};
  const words=secondaryTimelineGraphWords(data,line,8);
  const active=outgoing?undefined:words.find(w=>!data.isPlain&&data.position>=w.start&&data.position<w.end);
  const transition=allowTransition?secondaryGraphOutgoing(data,line,words):null;
  const prior=transition?renderBranches(transition.data,false,true):null;
  const i=active?words.indexOf(active):-1;
  const anchor=branchAnchor(i,words.length),side=i%2===0?-1:1, arrival=active?secondaryGraphArrival(active,data):0;
  const icon=active?wordIconSvg(active.text,Math.max(11,data.size.height*.042),"#f5f5ff",Math.max(0,data.position-active.start)):null;
  return {
    html:icon&&active&&arrival>.03?'<div style="position:absolute;left:'+((.22+.56*anchor+.011*side*arrival)*100)+'%;top:'+((secondaryBranchStemY(anchor,line.index)+side*(.115*arrival+.11))*100)+'%;opacity:'+(arrival*(transition?.incoming??1)).toFixed(3)+';transform:translate(-50%,-50%);pointer-events:none">'+icon+'</div>':"",
    drawCanvas(ctx,w,h) {
      if(transition&&prior?.drawCanvas){ctx.save();ctx.globalAlpha*=transition.outgoing;prior.drawCanvas(ctx,w,h);ctx.restore();}
      ctx.save();ctx.globalAlpha*=transition?.incoming??1;
      const growth=branchStemProgress(words,data.position,data.isPlain);
      const stem:Array<{x:number;y:number}>=[];
      for(let j=0;j<=64;j++){const t=j/64;stem.push({x:w*(.22+t*.56),y:h*secondaryBranchStemY(t,line.index)});}
      // tracePartialPath may do nothing at zero progress. Start a fresh path
      // and only stroke nonzero geometry to avoid replaying the prior frame.
      if(growth>0){AnimationMath.tracePartialPath(ctx,stem,0,growth);ctx.strokeStyle="rgba(249,249,255,.82)";ctx.lineWidth=Math.max(.8,h*.0018);ctx.lineCap="round";ctx.stroke();}
      const fs=Math.max(11,Math.min(h*.048,w*.038)*data.textScale);
      words.forEach((word,j)=>{
        const age=data.isPlain?1:data.position-word.start;if(age<0)return;
        const t=branchAnchor(j,words.length);
        if(growth+1e-8<t)return; // Defensive geometry gate, also protects a seek.
        const hit=word===active, fade=data.isPlain?.6:Math.max(.12,.66*Math.exp(-Math.max(0,data.position-word.end)*.68));
        const p=AnimationMath.pointOnPath(stem,t),side=j%2===0?-1:1;
        const settle=secondaryGraphArrival(word,data);
        const ex=p.x+w*.011*side*settle,ey=p.y+h*.115*side*settle;
        // Mark the supporting node before extending the offshoot from it.
        ctx.fillStyle="rgba(255,255,255,"+(hit?1:fade)+")";ctx.beginPath();ctx.arc(p.x,p.y,hit?2.1:1.4,0,Math.PI*2);ctx.fill();
        if(settle>0){ctx.strokeStyle="rgba(245,245,255,"+(hit?.92:fade)+")";ctx.lineWidth=Math.max(.7,h*.0014);
          ctx.beginPath();ctx.moveTo(p.x,p.y);ctx.quadraticCurveTo(p.x,ey,ex,ey);ctx.stroke();
          ctx.beginPath();ctx.arc(ex,ey,(hit?3.1:1.8)*(.4+.6*settle),0,Math.PI*2);ctx.fill();}
        secondaryGraphLabel(ctx,data,word,ex,ey+side*(hit?fs*.75:fs*.59),hit,w*.59/Math.max(1,words.length)*1.48,fs);
      });
      ctx.restore();
    },transitionKey:"branches-"+line.index
  };
}

const WEB_MIN_SPOKES=12;
// Word spokes, intermediate scaffolding spokes and connecting rings all share
// one ordered reveal schedule. A lyric strand overlays its own fully built
// spoke, rather than shooting across an independent, still-growing web.
export function webScaffold(words:readonly SecondaryGraphWord[],position:number,isPlain=false) {
  const count=Math.max(WEB_MIN_SPOKES,words.length);
  const wordSpokes=words.map((_,i)=>Math.floor(i*count/Math.max(1,words.length)));
  const ends=Array.from({length:count},(_,i)=>{
    if(!words.length)return 0;
    let right=wordSpokes.findIndex(s=>s>=i);
    if(right<0){
      const last=words.at(-1)!;
      return last.start+Math.min(.18,Math.max(.04,(last.end-last.start)*.6))*(i-wordSpokes.at(-1)!)/(count-wordSpokes.at(-1)!)-.035;
    }
    if(right===0||wordSpokes[right]===i)return words[right].start-.035;
    const left=right-1,f=(i-wordSpokes[left])/(wordSpokes[right]-wordSpokes[left]);
    return words[left].start+(words[right].start-words[left].start)*f-.035;
  });
  const spokes=ends.map((end,i)=>{
    const previous=i===0?end-.28:ends[i-1];
    const duration=Math.max(.11,Math.min(.32,(end-previous)*.95+.10));
    return isPlain?1:smoothArrival(position-end+duration,duration);
  });
  const rings=[.28,.53,.78,1].map((radius,k)=>spokes.map((reach,i)=>{
    const next=(i+1)%count;
    // Never draw a connective ring until *both* ends of its underlying
    // spokes are supported. Delay successive rings slightly for a flow.
    if(reach+1e-8<radius||spokes[next]+1e-8<radius)return 0;
    const start=Math.max(ends[i],ends[next])+k*.035;
    return isPlain?1:smoothArrival(position-start,.16);
  }));
  return {wordSpokes,spokes,rings};
}
function renderWeb(data: RenderStageData,allowTransition=true,outgoing=false): StyleRenderResult {
  const line=data.lines[verciPhraseLineIndex(data)]??data.lines[0];if(!line)return {html:"",transitionKey:"web-empty"};
  const words=secondaryTimelineGraphWords(data,line,8);
  const transition=allowTransition?secondaryGraphOutgoing(data,line,words):null;
  const prior=transition?renderWeb(transition.data,false,true):null;
  return {html:"",drawCanvas(ctx,w,h) {
    if(transition&&prior?.drawCanvas){ctx.save();ctx.globalAlpha*=transition.outgoing;prior.drawCanvas(ctx,w,h);ctx.restore();}
    ctx.save();ctx.globalAlpha*=transition?.incoming??1;
    const cx=w*.5,cy=h*.5,radius=Math.min(w*.29,h*.34),seed=Math.round(line.start*1000);
    const scaffold=webScaffold(words,data.position,data.isPlain);
    // Rotation is a deterministic function of playback position: a paused
    // frame is stable and seeks never accumulate a different rotation.
    const turn=AnimationMath.seeded(seed,1)*Math.PI*2+.09*Math.max(0,data.position-line.start);
    const rings=[.28,.53,.78,1],spokes=scaffold.spokes.length;
    const point=(i:number,r:number)=>({x:cx+Math.cos(turn+Math.PI*2*i/spokes)*radius*r*1.14,y:cy+Math.sin(turn+Math.PI*2*i/spokes)*radius*r});
    ctx.lineWidth=Math.max(.65,h*.0014);ctx.strokeStyle="rgba(235,237,245,.44)";ctx.lineCap="round";
    // Build structure first using the exact same radial points as lyric nodes.
    ctx.beginPath();
    for(let i=0;i<spokes;i++){const f=scaffold.spokes[i];if(f<=0)continue;const p=point(i,f);ctx.moveTo(cx,cy);ctx.lineTo(p.x,p.y);}
    rings.forEach((ring,k)=>{for(let i=0;i<spokes;i++){
      const f=scaffold.rings[k][i];if(f<=0)continue;
      const a=point(i,ring),b=point(i+1,ring);
      ctx.moveTo(a.x,a.y);ctx.lineTo(a.x+(b.x-a.x)*f,a.y+(b.y-a.y)*f);
    }});ctx.stroke();
    const body=Math.max(4,radius*.047);
    ctx.save();ctx.translate(cx,cy);ctx.rotate(turn*.16-.18);ctx.fillStyle="#e5e5eb";ctx.strokeStyle="#d8d8df";ctx.lineWidth=Math.max(.8,body*.18);ctx.beginPath();ctx.ellipse(0,body*.5,body*.70,body*1.08,0,0,Math.PI*2);ctx.fill();ctx.beginPath();ctx.arc(0,-body*.75,body*.47,0,Math.PI*2);ctx.fill();
    for(const side of [-1,1])for(let j=0;j<4;j++){const y=(j-1.5)*body*.49;ctx.beginPath();ctx.moveTo(side*body*.48,y);ctx.lineTo(side*body*1.30,y+(j-1.5)*body*.35);ctx.lineTo(side*body*2.05,y+(j-1.5)*body*.91);ctx.stroke();}ctx.restore();
    const base=Math.max(10,h*.043*data.textScale);
    words.forEach((word,i)=>{
      const age=data.isPlain?1:data.position-word.start;if(age<0)return;
      const spoke=scaffold.wordSpokes[i],ring=.55+(i%3)*.20;
      if(scaffold.spokes[spoke]+1e-8<ring)return;
      const isActive=!outgoing&&!data.isPlain&&data.position>=word.start&&data.position<word.end;
      const angle=turn+Math.PI*2*spoke/spokes;
      const arrival=secondaryGraphArrival(word,data);
      const start=point(spoke,0),end=point(spoke,ring*arrival);
      const fade=isActive?1:data.isPlain?.56:Math.max(.12,.55*Math.exp(-Math.max(0,data.position-word.end)*.55));
      if(arrival>0){ctx.strokeStyle="rgba(247,247,255,"+fade+")";ctx.lineWidth=isActive?1.5:.75;ctx.beginPath();ctx.moveTo(start.x,start.y);ctx.lineTo(end.x,end.y);ctx.stroke();}
      ctx.fillStyle="rgba(255,255,255,"+fade+")";ctx.beginPath();ctx.arc(end.x,end.y,(isActive?3:1.6)*(.4+.6*arrival),0,Math.PI*2);ctx.fill();
      secondaryGraphLabel(ctx,data,word,end.x+Math.cos(angle)*base*.9,end.y+Math.sin(angle)*base*.9,isActive,w*.18,base);
    });
    ctx.restore();
  },transitionKey:"web-"+line.index};
}
// Constellation transitions are evaluated from the lyric timeline, not from
// frame history. A new star travels outward from its preceding visible star,
// keeping its connection attached to the moving endpoint at every timestamp.
export function constellationPose(words:readonly SecondaryGraphWord[],position:number,w:number,h:number,lineIndex:number,isPlain=false,chunkIndex=0) {
  const stars:Array<{x:number;y:number;arrival:number;focus:number;opacity:number;word:SecondaryGraphWord;index:number}>=[];
  const count=words.length;
  for(let i=0;i<count;i++){
    const word=words[i],age=position-word.start;if(!isPlain&&age<0)continue;
    const u=count===1?.5:i/(count-1);
    const seed=lineIndex*47+chunkIndex*19+i;
    const target={x:w*(.30+u*.40),y:h*(.50+.12*Math.sin(u*Math.PI*2+lineIndex*.69+chunkIndex*.38)+.045*(AnimationMath.seeded(seed,3)-.5))};
    const duration=Math.max(.16,Math.min(.32,(word.end-word.start)*.75));
    const arrival=isPlain?1:smoothArrival(age,duration);
    const previous=stars.at(-1);
    const x=previous?previous.x+(target.x-previous.x)*arrival:target.x;
    const y=previous?previous.y+(target.y-previous.y)*arrival:target.y;
    const release=Math.min(word.end,words[i+1]?.start??word.end);
    // The old active star dims over time instead of instantly dropping its
    // weight/radius when the next lyric begins. New focus grows from zero and
    // overlaps the retiring focus briefly, even for quick repeated onsets.
    const attack=isPlain?0:smoothArrival(age,.16);
    const focus=isPlain?0:attack*(1-smoothArrival(position-release,.24));
    const life=isPlain?0:Math.max(0,position-release);
    const resting=Math.max(.14,.56*Math.exp(-life*.55));
    const opacity=(isPlain?.58:resting+(1-resting)*focus)*(.12+.88*arrival);
    stars.push({x,y,arrival,focus,opacity,word,index:i});
  }
  return stars;
}
function constellationOutgoing(data:RenderStageData,line:NonNullable<RenderStageData["currentLine"]>,words:readonly SecondaryGraphWord[]) {
  if(data.isPlain||!words.length)return null;
  const first=words[0],age=data.position-first.start;
  // Freeze the prior constellation at its last legitimate instant and
  // crossfade both groups over a deterministic 340 ms playback window.
  if(age<0||age>=.34||line.index===0&&first===line.words[0])return null;
  const position=first.start-1e-6;
  const previousIndex=verciPhraseLineIndex({...data,position});
  const previousLine=data.lines[previousIndex];if(!previousLine)return null;
  const priorData={...data,position,currentLine:previousLine,currentLineIndex:previousIndex};
  if(previousLine===line&&secondaryTimelineGraphWords(priorData,previousLine,7)[0]===first)return null;
  const t=smoothArrival(age,.34);
  return {data:priorData,outgoing:1-t,incoming:.06+.94*t};
}
function renderConstellation(data: RenderStageData,allowTransition=true): StyleRenderResult {
  // The stage may anticipate a line for other experiences. A constellation's
  // visible stars and labels follow the actual onset, never the preview lead.
  const line=data.lines[verciPhraseLineIndex(data)]??data.lines[0];
  if(!line)return {html:"",transitionKey:"constellation-empty"};
  const words=data.isPlain?secondaryGraphWords(data,line,7):secondaryTimelineGraphWords(data,line,7);
  const chunkIndex=Math.max(0,line.words.indexOf(words[0]));
  const transition=allowTransition?constellationOutgoing(data,line,words):null;
  const prior=transition?renderConstellation(transition.data,false):null;
  return {html:"",drawCanvas(ctx,w,h) {
    if(transition&&prior?.drawCanvas){ctx.save();ctx.globalAlpha*=transition.outgoing;prior.drawCanvas(ctx,w,h);ctx.restore();}
    ctx.save();ctx.globalAlpha*=transition?.incoming??1;
    const groupAlpha=ctx.globalAlpha;
    const stars=constellationPose(words,data.position,w,h,line.index,data.isPlain,chunkIndex);
    const radius=Math.max(2.4,Math.min(h*.016,w*.014));
    const font=Math.max(10,Math.min(h*.042,w*.033)*data.textScale);
    // Draw connected trails behind the stars. Both endpoints are the live
    // positions, so very rapid arrivals cannot float ahead of their anchor.
    ctx.lineCap="round";
    for(let i=1;i<stars.length;i++){
      const a=stars[i-1],p=stars[i];
      if(p.arrival<=0)continue;
      ctx.globalAlpha=groupAlpha*Math.max(.10,p.opacity*.77);
      ctx.strokeStyle="#f6f7ff";ctx.lineWidth=Math.max(.65,Math.min(1.5,h*.001));
      ctx.beginPath();ctx.moveTo(a.x,a.y);ctx.lineTo(p.x,p.y);ctx.stroke();
    }
    for(const p of stars){
      const r=radius*(.58+.42*p.focus)*(.35+.65*p.arrival);
      ctx.globalAlpha=groupAlpha*p.opacity;
      ctx.fillStyle="#f4f5ff";AnimationMath.traceStarPath(ctx,p.x,p.y,r);ctx.fill();
      // Small procedural halo instead of a costly canvas blur per star,
      // easing radius and opacity with the real focus envelope.
      if(p.focus>.001){
        ctx.globalAlpha=groupAlpha*p.focus*.16;ctx.beginPath();ctx.arc(p.x,p.y,r*2.10,0,Math.PI*2);ctx.fill();
        ctx.globalAlpha=groupAlpha*p.focus*.58;ctx.strokeStyle="#eef1ff";ctx.lineWidth=Math.max(.65,Math.min(1.1,h*.00085));
        ctx.beginPath();ctx.arc(p.x,p.y,r*(1.45+.40*p.arrival),0,Math.PI*2);ctx.stroke();
      }
      const labelWidth=Math.max(22,Math.min(w*.42/Math.max(1,words.length)*1.65,w*.31));
      const fs=Math.max(9,Math.min(font*(.86+.27*p.focus),labelWidth/Math.max(1,Array.from(p.word.text).length*.53)));
      const direction=p.index%2===0?1:-1;
      const labelY=Math.max(fs*.65,Math.min(h-fs*.65,p.y+direction*(r+fs*(.64+.22*p.arrival))));
      const labelX=Math.max(labelWidth*.5,Math.min(w-labelWidth*.5,p.x));
      ctx.globalAlpha=groupAlpha*p.opacity;ctx.fillStyle="#f5f5ff";
      ctx.font=Math.round(450+300*p.focus)+" "+fs.toFixed(1)+"px "+TeluguTypography.fontFamily(data.fontName,p.word.text);
      ctx.textAlign="center";ctx.textBaseline="middle";
      ctx.fillText(p.word.text,labelX,labelY,labelWidth);
    }
    ctx.restore();
  },transitionKey:"constellation-"+line.index};
}
function renderRecord(data: RenderStageData): StyleRenderResult {
  const line = data.currentLine ?? data.lines[0];
  return {
    html: "",
    drawCanvas(ctx, w, h) {
      const cx = w / 2;
      const cy = h / 2;
      const outer = Math.min(w, h) * 0.42;
      const spin = data.clock * 0.65;

      const disc = ctx.createRadialGradient(cx, cy, outer * 0.25, cx, cy, outer);
      disc.addColorStop(0, "rgb(23,26,28)");
      disc.addColorStop(1, "rgb(8,9,10)");
      ctx.fillStyle = disc;
      ctx.beginPath();
      ctx.arc(cx, cy, outer, 0, Math.PI * 2);
      ctx.fill();

      ctx.strokeStyle = "rgba(255,255,255,0.045)";
      ctx.lineWidth = 0.7;
      for (let g = outer * 0.38; g <= outer * 0.96; g += 6) {
        ctx.beginPath();
        ctx.arc(cx, cy, g, 0, Math.PI * 2);
        ctx.stroke();
      }

      for (let wedge = 0; wedge < 2; wedge++) {
        const startA = spin + wedge * Math.PI;
        ctx.fillStyle = "rgba(255,255,255,0.045)";
        ctx.beginPath();
        ctx.moveTo(cx, cy);
        ctx.arc(cx, cy, outer * 0.97, startA, startA + 0.52);
        ctx.closePath();
        ctx.fill();
      }

      ctx.fillStyle = AnimationMath.rgba(data.accentColor, 0.88);
      ctx.beginPath();
      ctx.arc(cx, cy, outer * 0.26, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = "rgb(13,15,18)";
      ctx.beginPath();
      ctx.arc(cx, cy, outer * 0.055, 0, Math.PI * 2);
      ctx.fill();

      const words = line?.words ?? [];
      const orbitR = outer * 0.66;
      words.forEach((word, idx) => {
        const frac = idx / Math.max(1, words.length);
        const angle = spin + frac * Math.PI * 2 - Math.PI / 2;
        const px = cx + Math.cos(angle) * orbitR;
        const py = cy + Math.sin(angle) * orbitR;
        const active = !data.isPlain && data.position >= word.start && data.position < word.end;
        ctx.fillStyle = active ? data.accentColor : "rgba(255,255,255,0.45)";
        ctx.beginPath();
        ctx.arc(px, py, active ? 4 : 1.8, 0, Math.PI * 2);
        ctx.fill();

        ctx.save();
        ctx.translate(px, py);
        ctx.rotate(angle + Math.PI / 2);
        ctx.font = `${active ? 700 : 500} ${Math.max(10, outer * 0.105 * data.textScale).toFixed(1)}px ${TeluguTypography.fontFamily(data.fontName, word.text)}`;
        ctx.fillStyle = active ? data.accentColor : AnimationMath.rgba(data.textColor, 0.88);
        ctx.textAlign = "center";
        ctx.textBaseline = "bottom";
        ctx.fillText(word.text, 0, -10);
        ctx.restore();
      });

      const pivotX = cx + outer * 1.24;
      const pivotY = cy - outer * 0.68;
      const armA = 0.56 + MotionEasing.clamp01(data.progress) * 0.22;
      const tipX = pivotX - Math.sin(armA) * outer * 0.64;
      const tipY = pivotY + Math.cos(armA) * outer * 0.64;
      ctx.strokeStyle = "rgba(255,255,255,0.48)";
      ctx.lineWidth = 2.6;
      ctx.lineCap = "round";
      ctx.beginPath();
      ctx.moveTo(pivotX, pivotY);
      ctx.lineTo(tipX, tipY);
      ctx.stroke();
      ctx.fillStyle = "rgba(255,255,255,0.32)";
      ctx.beginPath();
      ctx.arc(pivotX, pivotY, 7, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = data.accentColor;
      ctx.beginPath();
      ctx.arc(tipX, tipY, 4, 0, Math.PI * 2);
      ctx.fill();
    },
    transitionKey: `record-${line?.index ?? 0}`,
  };
}

function renderMagneticRose(data: RenderStageData): StyleRenderResult {
  const line = data.currentLine ?? data.lines[0];
  let activeWord = line?.words[0];
  if (line && !data.isPlain) {
    for (const w of line.words) if (w.start <= data.position) activeWord = w;
  }
  const age = data.isPlain ? 0.5 : Math.max(0, data.position - (activeWord?.start ?? 0));
  const bloom = 1 + 0.16 * Math.exp(-age / 0.28);
  const wordText = activeWord?.text ?? line?.text ?? "";
  const fs = Math.max(22, Math.min(data.size.width * 0.075, 48)) * data.textScale;

  return {
    html: `<div style="display:flex;flex-direction:column;align-items:center;gap:6px;padding:0 36px;text-align:center">
      <div style="font-family:${TeluguTypography.fontFamily(data.fontName, wordText)};font-size:${fs.toFixed(1)}px;font-weight:700;color:${data.textColor};text-shadow:0 0 22px ${AnimationMath.rgba(data.accentColor, 0.35)}">${escapeHtml(wordText)}</div>
      ${line && activeWord ? `<div style="font-family:${TeluguTypography.fontFamily(data.fontName, line.text)};font-size:${Math.max(12, 13 * data.textScale).toFixed(1)}px;color:${AnimationMath.rgba(data.secondaryColor, 0.76)};max-width:90%;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(line.text)}</div>` : ""}
    </div>`,
    drawCanvas(ctx, w, h) {
      const cx = w / 2;
      const cy = h / 2;
      const baseR = Math.min(w, h) * 0.42;
      const g = ctx.createRadialGradient(cx, cy, 10, cx, cy, baseR * 0.85);
      g.addColorStop(0, AnimationMath.rgba(data.accentColor, 0.14));
      g.addColorStop(0.6, AnimationMath.rgba(data.accentColor, 0.03));
      g.addColorStop(1, "rgba(0,0,0,0)");
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(cx, cy, baseR * 0.85, 0, Math.PI * 2);
      ctx.fill();

      for (let i = 0; i < 340; i++) {
        const t = (i / 340) * Math.PI * 2;
        const layer = i % 4;
        const rose = Math.cos(5 * t + data.clock * (0.28 + layer * 0.05));
        const r = baseR * (0.24 + 0.76 * Math.abs(rose)) * (0.58 + layer * 0.14) * bloom;
        const x = cx + Math.cos(t + data.clock * 0.12) * r;
        const y = cy + Math.sin(t + data.clock * 0.12) * r;
        const dotR = (2.6 + (layer === 3 ? 2.4 : 1.3) * (1 - 0.25 * Math.abs(rose))) / 2;
        ctx.fillStyle = AnimationMath.rgba(layer >= 2 ? data.accentColor : data.textColor, 0.38 + 0.52 * Math.abs(rose));
        ctx.beginPath();
        ctx.arc(x, y, dotR, 0, Math.PI * 2);
        ctx.fill();
      }
    },
    transitionKey: `rose-${line?.index ?? 0}`,
  };
}

// Native scenes are full-size interface compositions, not miniature phone
// previews. Size from the stage itself (not the desktop viewport), with a
// height bound for shallow floating/overlay windows and wide displays.
function nativeWidth(data: RenderStageData): number {
  const {width, height} = data.size;
  return Math.max(1, Math.min(width * (data.compact ? .88 : .58), height * 2.1, 740));
}

function nativeDensity(data: RenderStageData): number {
  return Math.max(.48, Math.min(1.7, nativeWidth(data) / 315, data.size.height / 230));
}

function nativeFont(data: RenderStageData): number {
  return Math.max(9, Math.min(31, nativeWidth(data) * .054, data.size.height * .14)) * data.textScale;
}

// Long or non-Latin lines retain their complete layout while typing. Reduce
// unusually long lines only when necessary to fit the available card area.
function nativeLineFont(data: RenderStageData, text: string, scale: number, heightFraction: number, widthFraction = .83): number {
  const base = nativeFont(data) * scale;
  const width = nativeWidth(data) * widthFraction;
  const height = data.size.height * heightFraction;
  const count = nativeLineGraphemes(text).length;
  const estimatedLines = Math.max(1, Math.ceil(count * base * .65 / Math.max(1, width)));
  const fit = Math.sqrt(Math.max(.01, height / Math.max(1, estimatedLines * base * 1.6)));
  return Math.max(7, base * Math.min(1, fit));
}

function nativeEntry(data: RenderStageData, start: number, duration = .42): number {
  return data.isPlain ? 1 : smoothArrival(Math.max(0, data.position - start),duration);
}

// Reserve the complete lyric's layout while its ink reveals at the real timing.
// In a line-synced document typing follows only the line's start, not guessed word timings.
const nativeLineGraphemeCache=new Map<string,string[]>();
function nativeLineGraphemes(text:string):string[]{
  let parts=nativeLineGraphemeCache.get(text);
  if(!parts){parts=wallSegmenter?Array.from(wallSegmenter.segment(text),s=>s.segment):Array.from(text);nativeLineGraphemeCache.set(text,parts);if(nativeLineGraphemeCache.size>256)nativeLineGraphemeCache.delete(nativeLineGraphemeCache.keys().next().value!);}
  return parts;
}
function nativeInk(data: RenderStageData, line: RenderStageData["lines"][number], current: boolean,retainWordNodes=false): string {
  if(data.isPlain)return escapeHtml(line.text);
  // Only the outgoing row must retain its token nodes until the transition
  // ends. Older settled history uses identical text without dozens of spans.
  if(!current&&!retainWordNodes)return escapeHtml(line.isWordSynced?line.words.map(word=>word.text).join(" "):line.text);
  if (line.isWordSynced && line.words.length) {
    return line.words.map((word, i) => {
      const p = current?smoothArrival(data.position-word.start,Math.min(.24,Math.max(.008,word.end-word.start))):1;
      return '<span data-key="native-word:'+line.index+':'+i+'" ' + (current?'data-verci-word="'+i+'" ':'') + 'style="display:inline;opacity:' + p.toFixed(3) + '">' + escapeHtml(word.text) + '</span>';
    }).join(" ");
  }
  const parts = nativeLineGraphemes(line.text);
  const time = Math.max(.16, Math.min(.85, parts.length * .022, (line.end - line.start) * .45));
  const count = current?MotionEasing.clamp01((data.position - line.start) / time) * parts.length:parts.length;
  const visible = Math.floor(count);
  return escapeHtml(parts.slice(0, visible).join("")) +
    '<span style="opacity:' + (count - visible).toFixed(3) + '">' + escapeHtml(parts[visible] ?? "") + '</span><span style="visibility:hidden">' + escapeHtml(parts.slice(visible + 1).join("")) + '</span>';
}

function renderConversation(data: RenderStageData): StyleRenderResult {
  const index = data.currentLineIndex ?? 0;
  const lines = data.lines.slice(Math.max(0, index - 5), index + 1);
  const width = nativeWidth(data);
  const unit = nativeDensity(data);
  const fs = nativeFont(data);
  const current = lines.at(-1);
  const entrance = current ? nativeEntry(data, current.start, .48) : 1;
  const messages = lines.map((ln) => {
    const isCurrent = ln.index === index;
    const incoming = ln.index % 2 === 0;
    const corner = (18*unit).toFixed(1)+"px", tip = (6*unit).toFixed(1)+"px";
    const radius = incoming ? corner+" "+corner+" "+corner+" "+tip : corner+" "+corner+" "+tip+" "+corner;
    const lineFs = nativeLineFont(data,ln.text,1,.67,.71);
    const bg = incoming ? "#303034" : "#087df8";
    const body=nativeInk(data,ln,isCurrent,ln.index===index-1&&entrance<1);
    const tail = incoming ? "left:calc(-5 * var(--native-unit));clip-path:polygon(54% 0,100% 0,100% 100%,0 100%,36% 71%,51% 35%)" : "right:calc(-5 * var(--native-unit));clip-path:polygon(0 0,46% 0,49% 35%,64% 71%,100% 100%,0 100%)";
    const row = '<div style="display:flex;justify-content:' + (incoming ? "flex-start" : "flex-end") + ';padding:calc(3 * var(--native-unit)) calc(5 * var(--native-unit));opacity:' + (isCurrent ? entrance : 1) + ';transform:translateY(' + (isCurrent ? (1-entrance)*13*unit : 0) + 'px)">' +
      '<div style="position:relative;max-width:86%;box-sizing:border-box;padding:calc(9 * var(--native-unit)) calc(13 * var(--native-unit));border-radius:' + radius + ';background:' + bg + ';color:#fff;font-family:' + TeluguTypography.fontFamily(data.fontName, ln.text) + ';font-size:' + lineFs.toFixed(2) + 'px;font-weight:500;line-height:' + TeluguTypography.lineHeight(ln.text) + ';white-space:pre-wrap;overflow-wrap:anywhere">' + body +
      '<span aria-hidden="true" style="position:absolute;bottom:0;width:calc(9 * var(--native-unit));height:calc(9 * var(--native-unit));background:' + bg + ';' + tail + '"></span></div></div>';
    return '<div data-key="chat:'+ln.index+'" style="flex:none;display:grid;grid-template-rows:' + (isCurrent?entrance:1).toFixed(4) + 'fr"><div style="min-height:0;overflow:hidden">' + row + '</div></div>';
  }).join("");
  return {
    html: '<div aria-label="Lyric conversation" style="width:' + width.toFixed(1) + 'px;height:' + Math.min(data.size.height*.8, 690).toFixed(1) + 'px;--native-unit:' + unit.toFixed(3) + 'px;display:flex;flex-direction:column;overflow:hidden;position:relative;isolation:isolate">' +
      '<div style="min-height:0;flex:1;overflow:hidden;display:flex;flex-direction:column;justify-content:flex-end;mask-image:linear-gradient(transparent,#000 9%,#000);padding-bottom:5px">' +
      '<div style="flex:none;font:500 ' + Math.max(9, fs*.58).toFixed(1) + 'px system-ui;color:rgba(255,255,255,.68);text-align:center;padding:calc(6 * var(--native-unit)) 0 calc(10 * var(--native-unit))">' + formatMmSs(current?.start ?? 0) + '</div>' + messages + '</div></div>',
    transitionKey: 'chat-thread',
  };
}

function nativeCardSwap(data:RenderStageData,index:number,p:number,width:number,body:(line:RenderStageData["lines"][number],current:boolean)=>string,offset=0):string{
  const line=data.lines[index];if(!line)return "";
  const previous=data.lines[index-1];
  const unit=nativeDensity(data);
  const prior=previous&&p<1&&!data.isPlain?`<div data-key="native-card:${previous.index}" aria-hidden="true" style="position:absolute;left:50%;top:50%;width:100%;transform:translate(-50%,-50%) translateY(${(offset-p*18*unit).toFixed(2)}px);opacity:${(1-p).toFixed(3)}">${body(previous,false)}</div>`:"";
  return `<div style="position:relative;width:min(88%,${width}px);--native-unit:${unit.toFixed(3)}px">${prior}<div data-key="native-card:${line.index}" style="transform:${p>=1&&offset===0?"none":`translateY(${(offset+(1-p)*14*unit).toFixed(2)}px)`};opacity:${p.toFixed(3)}">${body(line,true)}</div></div>`;
}
function renderMoney(data: RenderStageData): StyleRenderResult {
  const index=verciPhraseLineIndex(data);
  const line=data.lines[index];
  if(!line)return {html:"",transitionKey:"money-empty"};
  const p=nativeEntry(data,line.start,.45);
  const body=(line:RenderStageData["lines"][number],current:boolean)=> '<div style="width:100%;box-sizing:border-box;border-radius:calc(22 * var(--native-unit));background:#161817;color:#fff;padding:calc(17 * var(--native-unit)) calc(18 * var(--native-unit));box-shadow:0 8px 32px #0003;font-family:system-ui">' +
      '<div style="display:flex;align-items:center;gap:calc(12 * var(--native-unit))"><span aria-hidden="true" style="display:grid;place-items:center;width:calc(34 * var(--native-unit));height:calc(34 * var(--native-unit));flex:none;border-radius:50%;background:#34c759;color:#06190b;font-size:calc(22 * var(--native-unit));font-weight:600">✓</span><div style="flex:1;min-width:0;text-align:left"><div style="font-size:max(9px,calc(11 * var(--native-unit)));color:#b5c0b7">Lyric received</div><div style="font-size:max(10px,calc(12 * var(--native-unit)));color:#e3e9e4;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">' + escapeHtml(data.trackTitle) + '</div></div><time style="font-size:max(9px,calc(11 * var(--native-unit)));color:#a9b5ab">' + formatMmSs(line?.start ?? 0) + '</time></div>' +
      '<div style="padding:calc(16 * var(--native-unit)) 0 calc(12 * var(--native-unit));font-family:' + TeluguTypography.fontFamily(data.fontName,line?.text ?? "") + ';font-size:' + nativeLineFont(data,line.text,1.35,.46).toFixed(2) + 'px;font-weight:600;letter-spacing:-.035em;line-height:' + TeluguTypography.lineHeight(line?.text ?? "") + ';overflow-wrap:anywhere">' + nativeInk(data,line,current,!current) + '</div>' +
      '<div style="height:1px;background:#ffffff16"></div><div style="display:flex;justify-content:space-between;align-items:center;padding-top:calc(12 * var(--native-unit));color:#afb9b2;font-size:max(9px,calc(11 * var(--native-unit)))"><span>Transaction ' + (line.index+1).toString().padStart(2,"0") + '</span><span style="color:#61da7b">Complete</span></div></div>';
  return {html:nativeCardSwap(data,index,p,nativeWidth(data),body),transitionKey:'money-flow'};
}

function renderMap(data: RenderStageData): StyleRenderResult {
  const index=verciPhraseLineIndex(data);
  const line=data.lines[index];
  if(!line)return {html:"",transitionKey:"map-empty"};
  const p=nativeEntry(data,line.start,.42);
  const body=(line:RenderStageData["lines"][number],current:boolean)=> '<div style="position:relative;width:100%;border:1px solid #ffffff18;box-sizing:border-box;border-radius:calc(20 * var(--native-unit));background:#1c2026;color:#fff;padding:calc(13 * var(--native-unit)) calc(15 * var(--native-unit));box-shadow:0 10px 28px #0004"><div style="display:flex;align-items:center;gap:calc(9 * var(--native-unit));font:600 max(9px,calc(11 * var(--native-unit))) system-ui;color:#9fbaff;margin-bottom:calc(8 * var(--native-unit))"><span aria-hidden="true" style="display:grid;place-items:center;width:calc(26 * var(--native-unit));height:calc(26 * var(--native-unit));border-radius:50%;background:#087df8;color:white;font-size:calc(18 * var(--native-unit))">↑</span><span>Next direction</span><span style="margin-left:auto;color:#adb7c4;font-weight:400">' + formatMmSs(line?.start ?? 0) + '</span></div><div style="font-family:' + TeluguTypography.fontFamily(data.fontName,line?.text ?? "") + ';font-size:' + nativeLineFont(data,line.text,1.13,.38).toFixed(2) + 'px;font-weight:600;line-height:' + TeluguTypography.lineHeight(line?.text ?? "") + ';overflow-wrap:anywhere">' + nativeInk(data,line,current,!current) + '</div><span aria-hidden="true" style="position:absolute;left:50%;bottom:calc(-7 * var(--native-unit));width:calc(12 * var(--native-unit));height:calc(12 * var(--native-unit));transform:translateX(-50%) rotate(45deg);background:#1c2026;border-bottom:1px solid #ffffff18;border-right:1px solid #ffffff18"></span></div>';
  return {html:nativeCardSwap(data,index,p,nativeWidth(data),body,-data.size.height*.13),
    drawCanvas(ctx, w, h) {
      const unit=nativeDensity(data);
      const route: Array<{x:number;y:number}> = [];
      for(let n=0;n<=80;n++) {
        const t=n/80;
        route.push({x:w*(.15+.70*t),y:h*(.85-.17*t+.045*Math.sin(t*Math.PI*4))});
      }
      ctx.save();
      ctx.lineCap="round";ctx.lineJoin="round";
      // Restrained road network, with wider major roads and thinner cross-streets.
      for (let n=-2;n<12;n++) {
        ctx.strokeStyle=n%3===0?"rgba(255,255,255,.10)":"rgba(255,255,255,.045)";
        ctx.lineWidth=n%3===0?5:1.5;
        ctx.beginPath();ctx.moveTo(w*n/9,0);ctx.lineTo(w*(n/9+.27),h);ctx.stroke();
        ctx.beginPath();ctx.moveTo(0,h*n/9);ctx.lineTo(w,h*(n/9-.17));ctx.stroke();
      }
      AnimationMath.tracePartialPath(ctx,route,0,1);
      ctx.strokeStyle="#ffffff26";ctx.lineWidth=8*unit;ctx.stroke();
      const progress=data.isPlain ? .5 : MotionEasing.clamp01(data.progress);
      AnimationMath.tracePartialPath(ctx,route,0,progress);
      ctx.strokeStyle="#087df8";ctx.lineWidth=5*unit;ctx.stroke();
      const point=AnimationMath.pointOnPath(route,progress);
      ctx.beginPath();ctx.arc(point.x,point.y,15*unit,0,Math.PI*2);ctx.fillStyle="#087df833";ctx.fill();
      ctx.beginPath();ctx.arc(point.x,point.y,6.5*unit,0,Math.PI*2);ctx.fillStyle="#087df8";ctx.fill();ctx.strokeStyle="#fff";ctx.lineWidth=2*unit;ctx.stroke();
      ctx.restore();
    },
    transitionKey: 'map-flow',
  };
}

function renderNotificationScene(data: RenderStageData): StyleRenderResult {
  const index=data.currentLineIndex ?? 0;
  const cards=data.lines.slice(Math.max(0,index-3),index+1).reverse();
  const entrance=cards[0]?nativeEntry(data,cards[0].start,.46):1;
  const width=nativeWidth(data);
  const unit=nativeDensity(data);
  const stackGap=Math.min(27*unit,data.size.height*.075);
  const htmlCards=cards.map((ln,depth)=>{
    const isTop=depth===0;
    const p=isTop?entrance:1;
    const animatedDepth=isTop?0:depth-1+entrance;
    const retiringFade=depth===3?1-entrance:1;
    const age=Math.max(0,Math.floor(data.position-ln.start));
    const when=isTop?"now":age<60?age+"s ago":Math.floor(age/60)+"m ago";
    return '<div data-key="native-notification:'+ln.index+'" style="box-sizing:border-box;position:absolute;left:50%;top:50%;width:min(88%,'+width+'px);padding:calc(12 * var(--native-unit)) calc(14 * var(--native-unit));border-radius:calc(19 * var(--native-unit));background:#25272b;color:#fff;border:1px solid #ffffff19;transform:translate(-50%,-50%) translateY('+(animatedDepth*stackGap-17*unit+(1-p)*34*unit).toFixed(2)+'px) scale('+(1-animatedDepth*.045).toFixed(3)+');opacity:'+(p*(1-animatedDepth*.19)*retiringFade).toFixed(3)+';z-index:'+(10-depth)+';box-shadow:0 9px 25px #0003">' +
      '<div style="display:flex;align-items:center;gap:calc(7 * var(--native-unit));font:500 max(9px,calc(10 * var(--native-unit))) system-ui;color:#ced0d3;margin-bottom:calc(8 * var(--native-unit))"><span aria-hidden="true" style="display:grid;place-items:center;background:#087df8;color:white;border-radius:calc(6 * var(--native-unit));width:calc(19 * var(--native-unit));height:calc(19 * var(--native-unit));font-size:calc(12 * var(--native-unit))">♪</span><span>Lyrics</span><span style="margin-left:auto;color:#a4a6ad">'+when+'</span></div><div style="font-family:'+TeluguTypography.fontFamily(data.fontName,ln.text)+';font-size:'+nativeLineFont(data,ln.text,1,.49).toFixed(2)+'px;font-weight:550;line-height:'+TeluguTypography.lineHeight(ln.text)+';color:#fff;overflow-wrap:anywhere">'+nativeInk(data,ln,isTop,depth===1&&entrance<1)+'</div></div>';
  }).join("");
  return {html:'<div style="position:relative;width:100%;height:100%;--native-unit:'+unit.toFixed(3)+'px">'+htmlCards+'</div>',transitionKey:'notif-scene'};
}
