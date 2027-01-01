import assert from "node:assert/strict";
import test from "node:test";
import { ArtworkPaletteController, deriveArtworkPalette, paletteContrast, type ArtworkPalette } from "../src/renderers/artworkPalette";

type Color = readonly [number, number, number, number];
function pixels(...groups: Array<readonly [number, Color]>): Uint8ClampedArray {
  return new Uint8ClampedArray(groups.flatMap(([n,c]) => Array.from({length:n},()=>c).flat()));
}
function rgb(hex: string): number[] {
  return [parseInt(hex.slice(1,3),16),parseInt(hex.slice(3,5),16),parseInt(hex.slice(5,7),16)];
}
function assertReadable(p: ArtworkPalette): void {
  for(const bg of [p.canvas,p.ambient,p.surface]){
    for(const fg of [p.ink,p.muted,p.accent,p.secondary])
      assert(paletteContrast(fg,bg)>=4.5, fg+" on "+bg);
    assert(paletteContrast(p.border,bg)>=3, "border contrast");
  }
  assert(paletteContrast(p.buttonInk,p.accent)>=4.5);
  for(const stage of ["#0b0d10","#303036"])
    for(const fg of [p.stageText,p.stageAccent,p.stageSecondary])assert(paletteContrast(fg,stage)>=4.5);
  for(const value of Object.values(p))assert.match(value,/^#[\da-f]{6}$/);
}

test("dominant chromatic population survives neutral surroundings and tiny neon flecks",()=>{
  const p=deriveArtworkPalette(pixels([800,[18,19,20,255]],[180,[38,110,217,255]],[20,[244,12,22,255]]))!;
  assert(p);
  for(const hex of [p.dominant,p.accent,p.canvas,p.ambient,p.stageAccent]){
    const [r,g,b]=rgb(hex);
    assert(b>r && b>=g, "dominant blue hue: "+hex);
  }
  const whiteOrange=deriveArtworkPalette(pixels([880,[243,243,243,255]],[144,[210,107,40,255]]))!;
  const [r,g,b]=rgb(whiteOrange.accent);
  assert(r>g && g>b, "meaningful orange highlight");
  assertReadable(p);assertReadable(whiteOrange);
});

test("palette follows red blue green violet and soft pastel albums in dark and light chrome",()=>{
  const samples:Color[]=[[200,40,53,255],[22,96,225,255],[50,172,75,255],[155,70,190,255],[221,160,135,255],[95,170,174,255]];
  const accents=new Set<string>();
  for(const sample of samples){
    const input=pixels([1024,sample]);
    const dark=deriveArtworkPalette(input,true)!;
    const light=deriveArtworkPalette(input,false)!;
    assert.equal(dark.dominant,light.dominant);
    assert.notEqual(dark.canvas,light.canvas);
    assert.notEqual(dark.accent,light.accent);
    assert.equal(dark.stageAccent,light.stageAccent,"stage palette should stay on dark art stage");
    assertReadable(dark);assertReadable(light);
    assert.deepEqual(deriveArtworkPalette(input,true),dark,"deterministic repeat");
    accents.add(dark.accent);
  }
  assert.equal(accents.size,samples.length);
});

test("monochrome and neutral artworks are not arbitrarily peach; transparent pixels are ignored",()=>{
  const data=pixels([800,[15,15,15,255]],[200,[219,219,219,255]],[8,[255,0,0,255]],[20,[0,250,0,0]]);
  for(const dark of [true,false]){
    const p=deriveArtworkPalette(data,dark)!;
    for(const hex of [p.dominant,p.accent,p.secondary,p.canvas,p.ambient]){
      const [r,g,b]=rgb(hex);
      assert(Math.max(r,g,b)-Math.min(r,g,b)<=1,"neutral "+hex);
    }
    assertReadable(p);
  }
  assert.equal(deriveArtworkPalette(pixels([25,[255,0,0,0]])),null);
  assert.equal(deriveArtworkPalette(new Uint8ClampedArray()),null);
});

test("dark or white albums, low-chroma pastel and high-chroma edges retain WCAG contrast",()=>{
  const colors:Color[]=[[0,0,0,255],[255,255,255,255],[2,8,18,255],[250,235,226,255],[255,255,0,255],[0,255,255,255],[255,0,255,255],[255,0,0,255],[0,255,0,255],[0,0,255,255]];
  for(const color of colors)for(const dark of [true,false])assertReadable(deriveArtworkPalette(pixels([64,color]),dark)!);
  assertReadable(deriveArtworkPalette(pixels([1,[255,110,50,255]]))!);
});

test("analysis is bounded for a larger input and deterministic with split neighbouring hues",()=>{
  const big=pixels([32000,[180,39,77,255]],[8000,[196,52,41,255]]);
  const p=deriveArtworkPalette(big)!;
  assert.deepEqual(deriveArtworkPalette(big),p);
  const [r,g,b]=rgb(p.dominant);
  assert(r>g && r>b);
  assertReadable(p);
});

const A="data:image/png;base64,art-a", B="data:image/png;base64,art-b", C="data:image/png;base64,art-c";
const settle=async()=>{await Promise.resolve();await Promise.resolve();await Promise.resolve();await Promise.resolve();await Promise.resolve();};
test("controller rejects stale artwork, dedupes metadata ticks and reuses sample for theme flip",async()=>{
  const pending=new Map<string,(pixels:ArrayLike<number>|null)=>void>();
  let loads=0;
  const controller=new ArtworkPaletteController(source=>{loads++;return new Promise(resolve=>pending.set(source,resolve));});
  const seen:Array<ArtworkPalette|null>=[];
  const cb=(p:ArtworkPalette|null)=>seen.push(p);
  controller.update(A,true,cb);
  controller.update(A,true,cb);
  await settle();
  assert.equal(loads,1);
  controller.update(B,true,cb);
  await settle();
  assert.equal(loads,2);
  pending.get(B)!(pixels([64,[20,80,230,255]]));
  await settle();
  const blue=seen.at(-1)!;assert(blue);
  const before=seen.length;
  pending.get(A)!(pixels([64,[210,30,30,255]]));
  await settle();
  assert.equal(seen.length,before,"stale A completion must be ignored");
  controller.update(B,true,cb);
  assert.equal(seen.length,before);
  controller.update(B,false,cb);
  assert.equal(loads,2);
  const lighter=seen.at(-1)!;
  assert.equal(lighter.dominant,blue.dominant);
  assert.notEqual(lighter.canvas,blue.canvas);
  controller.dispose();
});

test("controller clears previous palette on source change, rejects URLs/SVG and handles failure/disposal",async()=>{
  let resolveLate:(pixels:ArrayLike<number>|null)=>void=()=>{};
  let n=0;
  const ctl=new ArtworkPaletteController(async source=>{
    n++;
    if(source===A)return pixels([64,[220,80,40,255]]);
    if(source===B)throw Error("broken image");
    return new Promise(resolve=>resolveLate=resolve);
  });
  const seen:Array<ArtworkPalette|null>=[];
  const cb=(p:ArtworkPalette|null)=>seen.push(p);
  ctl.update(A,true,cb);await settle();assert(seen.at(-1));
  ctl.update(B,true,cb);assert.equal(seen.at(-1),null);await settle();assert.equal(seen.at(-1),null);
  const beforeLoad=n;
  ctl.update("https://example.invalid/cover.png",true,cb);
  ctl.update("data:image/svg+xml;base64,invalid",true,cb);
  await settle();assert.equal(n,beforeLoad);assert.equal(seen.at(-1),null);
  ctl.update(C,true,cb);await settle();
  ctl.update(null,true,cb);const beforeClear=seen.length;
  resolveLate(pixels([64,[200,0,200,255]]));await settle();
  assert.equal(seen.length,beforeClear,"disabled/removed art ignores late completion");
  ctl.update(C,true,cb);await settle();
  ctl.dispose();const beforeDispose=seen.length;
  resolveLate(pixels([64,[0,200,200,255]]));await settle();
  assert.equal(seen.length,beforeDispose);
});
