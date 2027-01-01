// Original particle-field implementation inspired by the public visual descriptions of
// Verci's magnetic styles. Only the already-available lyric text and timing are used.
import type { RenderStageData, RenderLine, StyleRenderResult } from "./types";
import { escapeHtml } from "./types";
import { AnimationMath, TeluguTypography } from "./math";

export interface MagneticPoint { x:number; y:number }
export interface MagneticCue { text:string; progress:number; strength:number; index:number }
const clamp=(value:number)=>Math.min(1,Math.max(0,value));
const smooth=(value:number)=>{const t=clamp(value);return t*t*(3-2*t);};

/** Word-clock boundaries are authoritative. Line-timed documents morph the entire line instead. */
export function magneticCue(line:RenderLine|null,position:number,isPlain:boolean):MagneticCue|null {
  if(!line||isPlain)return null;
  if(line.isWordSynced){
    const index=line.words.findIndex(w=>position>=w.start&&position<w.end);
    if(index<0)return null;
    const word=line.words[index];const progress=clamp((position-word.start)/Math.max(0.06,word.end-word.start));
    return {text:word.text,index,progress,strength:smooth(progress/0.22)*(1-smooth((progress-0.80)/0.20))};
  }
  if(position<line.start||position>=line.end)return null;
  const progress=clamp((position-line.start)/Math.max(0.2,line.end-line.start));
  return {text:line.text,index:-1,progress,strength:smooth(progress/0.22)*(1-smooth((progress-0.8)/0.2))};
}

/** Pointer force never changes timing and never captures clicks. */
export function repelParticle(point:MagneticPoint,pointer:MagneticPoint|null|undefined,radius:number):MagneticPoint {
  if(!pointer||radius<=0)return point;
  const dx=point.x-pointer.x,dy=point.y-pointer.y,d=Math.hypot(dx,dy);
  if(d>=radius)return point;
  const force=(1-d/radius)**2*radius*0.52;
  const inv=d>0.001?1/d:0;
  return d>0.001?{x:point.x+dx*inv*force,y:point.y+dy*inv*force}:{x:point.x+force,y:point.y};
}

/** Keep arrived words in place for the whole phrase rather than dissolving each word. */
export function magneticWordStrength(line:RenderLine,index:number,position:number,isPlain:boolean):number {
  if(isPlain)return 1;
  const word=line.words[index];
  const start=line.isWordSynced?word?.start:line.start;
  if(start===undefined||position<start)return 0;
  const end=line.isWordSynced?(word?.end??line.end):line.end;
  const attack=Math.min(0.23,Math.max(0.075,(end-start)*0.45));
  // Give the last word a brief hold; then return to the sculpture in long gaps.
  const release=1-smooth((position-line.end-0.32)/0.55);
  return smooth((position-start)/attack)*release;
}
interface GlyphPoint extends MagneticPoint {wordIndex:number}
interface GlyphLayout {points:GlyphPoint[];wordCount:number;halfW:number;halfH:number}
interface SculpturePoint extends MagneticPoint {alpha:number;phase:number}
interface PreparedSculpturePoint extends SculpturePoint {phaseX:number;phaseY:number;sway:number}
const glyphCache=new Map<string,GlyphLayout>();
const PARTICLES=3200;
const AMBIENT=650;
const TAU=Math.PI*2;
const GOLDEN_ANGLE=2.399963229728653;
/** Cache compact phrase masks. Raster sampling uses exact arrived-word indices. */
function glyphLayout(line:RenderLine,fontName:string,w:number,h:number,scale:number):GlyphLayout {
  const width=Math.max(48,Math.min(480,Math.round(Math.min(w*.46,h*.44))));
  const height=Math.max(36,Math.min(320,Math.round(h*.39)));
  const words=line.words.length?line.words.map(word=>word.text):[line.text];
  const key=JSON.stringify([words,fontName,width,height,scale]);
  const cached=glyphCache.get(key);if(cached)return cached;
  const canvas=document.createElement("canvas");canvas.width=width;canvas.height=height;
  const ctx=canvas.getContext("2d",{willReadFrequently:true});
  if(!ctx)return {points:[],wordCount:0,halfW:0,halfH:0};
  const family=TeluguTypography.fontFamily(fontName,line.text);
  let size=Math.min(width*.19,height*.23,42)*Math.max(.65,Math.min(1.55,scale));
  let rows:Array<Array<{text:string;index:number;width:number}>>=[];
  const layout=()=>{
    ctx.font=`bold ${size}px ${family}`;
    rows=[[]];let rowWidth=0;const gap=size*.24;
    words.forEach((text,index)=>{
      const measured=Math.min(width*.95,ctx.measureText(text).width);
      if(rows.at(-1)!.length&&rowWidth+gap+measured>width*.95){rows.push([]);rowWidth=0;}
      rows.at(-1)!.push({text,index,width:measured});
      rowWidth+=(rowWidth?gap:0)+measured;
    });
  };
  layout();
  while(rows.length*size*1.14>height*.96&&size>7){size*=.87;layout();}
  ctx.textBaseline="middle";ctx.textAlign="left";ctx.fillStyle="#fff";
  const points:GlyphPoint[][]=words.map(()=>[]);
  const step=height<125?1:Math.max(2,Math.round(height/130));
  const gap=size*.24,spacing=size*1.14;
  let halfW=0;
  rows.forEach((row,ri)=>{
    const rowWidth=row.reduce((a,b)=>a+b.width,0)+Math.max(0,row.length-1)*gap;
    halfW=Math.max(halfW,rowWidth/2);
    let x=(width-rowWidth)/2;
    const y=height/2+(ri-(rows.length-1)/2)*spacing;
    row.forEach(word=>{
      ctx.clearRect(0,0,width,height);ctx.fillText(word.text,x,y,Math.max(1,word.width));
      const x0=Math.max(0,Math.floor(x-2)),x1=Math.min(width,Math.ceil(x+word.width+2));
      const y0=Math.max(0,Math.floor(y-size*.7)),y1=Math.min(height,Math.ceil(y+size*.7));
      if(x1>x0&&y1>y0){
        const stride=x1-x0,pixels=ctx.getImageData(x0,y0,stride,y1-y0).data;
        for(let py=y0;py<y1;py+=step)for(let px=x0;px<x1;px+=step)
          if(pixels[((py-y0)*stride+px-x0)*4+3]>145)
            points[word.index].push({x:px-width/2,y:py-height/2,wordIndex:word.index});
      }
      x+=word.width+gap;
    });
  });
  const all=points.flat(),count=PARTICLES-AMBIENT;
  // Deterministic stratified jitter avoids vertical stripes when dense glyph masks are downsampled.
  const out=all.length>count?Array.from({length:count},(_,i)=>all[Math.floor((i+AnimationMath.seeded(i+3,29))*all.length/count)]):all;
  const result={points:out,wordCount:words.length,halfW,halfH:rows.length*spacing/2};
  glyphCache.set(key,result);
  if(glyphCache.size>32)glyphCache.delete(glyphCache.keys().next().value!);
  return result;
}

/** Fixed deterministic point cloud: animation only transforms cached coordinates. */
function recordSculpture():SculpturePoint[] {
  return Array.from({length:PARTICLES},(_,i)=>{
    const u=(i+.5)/PARTICLES,ring=Math.min(35,Math.floor(36*Math.sqrt(u)));
    const radius=.10+.90*ring/35+(AnimationMath.seeded(i+1,21)-.5)*.008;
    const angle=i*GOLDEN_ANGLE+ring*.13;
    return {x:Math.cos(angle)*radius,y:Math.sin(angle)*radius,alpha:.38+.5*AnimationMath.seeded(i+8,7),phase:AnimationMath.seeded(i+2,12)*TAU};
  });
}

/** Original layered petal surfaces; tapered curl ribbons, cupped spiral and leaf veins.
 * Reserve stem/leaf points first so those structures never dissolve into letters. */
function roseSculpture():SculpturePoint[] {
  return Array.from({length:PARTICLES},(_,i)=>{
    const a=AnimationMath.seeded(i+1,5),b=AnimationMath.seeded(i+7,11),c=AnimationMath.seeded(i+23,17);
    if(i<190){
      const u=i/189,x=.035*Math.sin(u*2.8)+.055*u*u;
      return {x:x+(a-.5)*.022,y:-.04+u*1.02,alpha:.55+.36*b,phase:c*TAU};
    }
    if(i<650){
      const side=i<420?-1:1;
      const u=a,axis=.34*u,wing=(b-.5)*2*Math.sin(Math.PI*u)*.086;
      const stemY=side<0?.42:.60;
      const x=.028+side*(.025+axis)+wing*.42;
      const y=stemY-u*.26+wing;
      const vein=Math.abs(wing)<.009||Math.abs(u-.5)<.012;
      return {x,y,alpha:vein?.84:.40+.46*c,phase:c*TAU};
    }
    // Two outer rings of broad curling petals, then successively tighter rolled petals.
    const j=i-650,layer=Math.min(5,Math.floor(j/425));
    const counts=[7,7,6,5,4,3],petal=j%counts[layer];
    const ring=1-layer*.14;
    const theta=petal*TAU/counts[layer]+layer*.68+.2;
    const u=j%4===0?.65+.35*a:a;
    const v=j%5===0?(b<.5?-1:1)*(.82+.18*c):(b-.5)*2;
    const radial=ring*(.12+.59*u);
    const width=ring*.31*Math.pow(Math.sin(Math.PI*u),.57);
    const tangent=v*width;
    const turn=theta+.42*u-.16*v;
    const px=Math.cos(turn)*radial-Math.sin(turn)*tangent;
    const py=Math.sin(turn)*radial+Math.cos(turn)*tangent;
    // Foreshortened ellipse, lifted rim; close petals illuminate their facing edges.
    const lip=.15*ring*Math.pow(u,3)*(1-v*v);
    const x=px*.94;
    const y=-.25+py*.69-lip;
    const facing=.34+.25*Math.sin(turn+.72),edge=Math.pow(Math.abs(v),2)*.34+.24*Math.pow(u,3);
    return {x,y,alpha:clamp(facing+edge+c*.22+layer*.025),phase:c*TAU};
  });
}
const prepareSculpture=(points:SculpturePoint[]):PreparedSculpturePoint[]=>points.map(p=>({
  ...p,phaseX:Math.cos(p.phase),phaseY:Math.sin(p.phase),sway:1-clamp(p.y),
}));
const recordPoints=prepareSculpture(recordSculpture()),rosePoints=prepareSculpture(roseSculpture());
// Draws are synchronous; reuse fixed buffers across stages rather than allocating thousands
// of coordinates and recomputing per-word easing every animation frame.
const buffers=Array.from({length:8},()=>new Float64Array(PARTICLES*2));
const used=new Uint16Array(8);
const fills=Array.from({length:8},(_,i)=>`rgba(242,246,255,${.09+.90*i/7})`);
const EMPTY_LAYOUT:GlyphLayout={points:[],wordCount:0,halfW:0,halfH:0};

export function renderMagneticField(kind:"record"|"rose",data:RenderStageData,_fallback:StyleRenderResult):StyleRenderResult {
  const line=data.currentLine;
  const caption=line?.text??"";
  return {
    html:caption?`<span style="position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%)">${escapeHtml(caption)}</span>`:"",
    drawCanvas(ctx,w,h){
      const min=Math.min(w,h),cx=w/2,cy=h*(kind==="rose"?.43:.50);
      const radius=min*(kind==="rose"?.35:.25);
      const layout=line?glyphLayout(line,data.fontName,w,h,data.textScale):EMPTY_LAYOUT;
      const targets=layout.points;
      const blends=new Float64Array(layout.wordCount);
      const arcs=new Float64Array(layout.wordCount);
      let reveal=0;
      for(let i=0;line&&i<layout.wordCount;i++){
        const strength=magneticWordStrength(line,i,data.position,data.isPlain);
        reveal=Math.max(reveal,strength);
        const blend=clamp(strength+Math.sin(strength*Math.PI*4)*Math.sin(strength*Math.PI)*.055);
        blends[i]=blend;arcs[i]=blend*(1-blend)*radius*.15;
      }
      // Preserve the sculpture in gaps, but dim the central area during text formation.
      const repelRadius=Math.max(19,Math.min(74,min*.12));
      const dot=Math.max(.48,Math.min(1.12,.43+min*.00078));
      const sculpture=kind==="rose"?rosePoints:recordPoints;
      const spin=data.clock*.135,cos=Math.cos(spin),sin=Math.sin(spin);
      const roseSway=Math.sin(data.clock*.65)*radius*.023;
      const textY=kind==="rose"?cy-radius*.22:cy;
      used.fill(0);
      const pointer=data.pointer,repelSquared=repelRadius*repelRadius;
      const centralW=layout.halfW+dot*7,centralH=layout.halfH+dot*7;
      if(kind==="record"){
        ctx.save();
        ctx.strokeStyle=`rgba(235,239,255,${.08*(1-reveal*.74)})`;
        ctx.lineWidth=Math.max(.4,min*.00065);
        for(let i=4;i<=20;i++){
          ctx.beginPath();ctx.arc(cx,cy,radius*i/20,0,TAU);ctx.stroke();
        }
        ctx.restore();
      }
      for(let i=0;i<PARTICLES;i++){
        const base=sculpture[i];
        const bx=kind==="record"?(base.x*cos-base.y*sin)*radius:base.x*radius+roseSway*base.sway;
        const by=kind==="record"?(base.x*sin+base.y*cos)*radius:base.y*radius;
        const target=i>=AMBIENT?targets[i-AMBIENT]:undefined;
        // Stable small phase offsets make the curl flow rather than jump; timing still follows the exact word clock.
        const blend=target?blends[target.wordIndex]??0:0;
        const arc=target?arcs[target.wordIndex]??0:0;
        let x=cx+bx*(1-blend)+(target?.x??bx)*blend+arc*base.phaseX;
        let y=(cy+by)*(1-blend)+(textY+(target?.y??by))*blend+arc*base.phaseY;
        if(pointer){
          const dx=x-pointer.x,dy=y-pointer.y,d2=dx*dx+dy*dy;
          if(d2<repelSquared){
            const d=Math.sqrt(d2),force=(1-d/repelRadius)**2*repelRadius*.52;
            if(d>.001){x+=dx/d*force;y+=dy/d*force;}else{x+=force;}
          }
        }
        const central=Math.abs(x-cx)<centralW&&Math.abs(y-textY)<centralH;
        const restAlpha=base.alpha*(kind==="rose"&&i<650?1:1-reveal*(central?.84:.44));
        const alpha=restAlpha*(1-blend)+(.88+.12*blend)*blend;
        const bucket=Math.max(0,Math.min(7,Math.round(alpha*7)));
        const buffer=buffers[bucket],offset=used[bucket];
        buffer[offset]=x;buffer[offset+1]=y;used[bucket]=offset+2;
      }
      // All particles remain cool-white/silver. Batching by depth/brightness keeps the CPU renderer bounded.
      for(let bucket=0;bucket<8;bucket++){
        const count=used[bucket];if(!count)continue;
        const points=buffers[bucket];
        const r=dot*(.77+.29*bucket/7);
        // Tiny pixel-sized marks read as round specks at display scale; fillRect
        // avoids repeatedly tessellating thousands of subpixel circular paths.
        ctx.fillStyle=fills[bucket];
        for(let i=0;i<count;i+=2){ctx.fillRect(points[i]-r,points[i+1]-r,r*2,r*2);}
      }
      if(caption&&!targets.length&&reveal>0){
        ctx.save();ctx.globalAlpha=reveal;ctx.font=`bold ${Math.max(12,min*.06)}px ${TeluguTypography.fontFamily(data.fontName,caption)}`;
        ctx.fillStyle="#f2f6ff";ctx.textAlign="center";ctx.textBaseline="middle";ctx.fillText(caption,cx,textY,w*.46);ctx.restore();
      }
    },
    transitionKey:`magnetic-${kind}-${line?.index??-1}`,
  };
}
