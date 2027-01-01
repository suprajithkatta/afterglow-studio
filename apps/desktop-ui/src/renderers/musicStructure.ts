// Mirrors MusicAwareDirector.swift, staying conservative when section evidence is absent.
import type { LyricDocument } from "../types";
import type { AnalyzedLineMeta } from "./types";

const sections = ["Intro", "Verse", "Pre-Chorus", "Chorus", "Post-Chorus", "Bridge", "Outro", "Standard"] as const;
export type Section = typeof sections[number];
const energy: Record<Section, number> = {
  Intro: 0.36, Verse: 0.50, "Pre-Chorus": 0.70, Chorus: 0.96, "Post-Chorus": 0.80, Bridge: 0.62, Outro: 0.34, Standard: 0.55,
};
export interface SectionAnalysis {
  lines: AnalyzedLineMeta[];
  hasConfidentSections: boolean;
  estimatedBeatInterval: number;
}
const clamp = (x: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, x));
const words = (text: string) => text.trim().split(/\s+/).filter(Boolean);
function normalize(text: string): string {
  return text.normalize("NFC").toLowerCase().replace(/[^\p{L}\p{N}\p{M}\u0900-\u0dff]+/gu, " ").trim();
}
function tag(text: string): Section | null {
  const match = /^\s*[\[(]?\s*(intro|verse|pre[-\s]?chorus|post[-\s]?chorus|chorus|hook|refrain|bridge|outro)\b/i.exec(text);
  if (!match) return null;
  const value = match[1].toLowerCase();
  if (value.startsWith("pre")) return "Pre-Chorus";
  if (value.startsWith("post")) return "Post-Chorus";
  if (value === "chorus" || value === "hook" || value === "refrain") return "Chorus";
  return (sections.find(s => s.toLowerCase() === value) ?? "Standard");
}
export function analyzeMusicStructure(doc: LyricDocument): SectionAnalysis {
  const lines = doc.lines;
  if (!lines.length) return { lines: [], hasConfidentSections: false, estimatedBeatInterval: 0.55 };
  if (doc.timing === "plain") return {
    lines: lines.map((_, index) => ({index,section:"Standard",intensity:0.5,hasExplicitTag:false,wordDensity:1.5,isRepeated:false})),
    hasConfidentSections:false,estimatedBeatInterval:0.60,
  };
  const normalized = lines.map(l => normalize(l.text));
  const counts = new Map<string,number>();
  for (const text of normalized) if (words(text).length >= 3) counts.set(text, (counts.get(text) ?? 0) + 1);
  const repeated = normalized.map(text => (counts.get(text) ?? 0) >= 2);
  const tags = lines.map(l => tag(l.text));
  const confident = tags.some(Boolean) || repeated.filter(Boolean).length >= Math.max(3, Math.floor(lines.length/8));
  const onsets: number[] = [];
  const densities = lines.map((line, idx) => {
    const nextStart = lines[idx+1]?.start ?? line.start+3.5;
    const span = clamp(nextStart-line.start, 0.6, 8.0);
    if (line.words.length) {
      for (let i=1;i<line.words.length;i++) {
        const delta=line.words[i].start-line.words[i-1].start;
        if(delta>=0.22 && delta<=1.25) onsets.push(delta);
      }
    } else if(idx>0) {
      const gap=line.start-lines[idx-1].start;
      if(gap>=0.45 && gap<=4.0) onsets.push(gap/4);
    }
    return Math.max(1,line.words.length || words(line.text).length)/span;
  });
  const average = densities.reduce((a,b)=>a+b,0)/Math.max(1,densities.length);
  onsets.sort((a,b)=>a-b);
  let currentTag:Section|null=null;
  const analyzed=lines.map((line,index):AnalyzedLineMeta=>{
    currentTag=tags[index]??currentTag;
    const ratio=index/Math.max(1,lines.length-1);
    const isRepeated=repeated[index];
    let section:Section;
    if(currentTag) section=currentTag;
    else if(!confident) section="Standard";
    else if(isRepeated) section="Chorus";
    else if(index<=1 || (index===0&&line.start>6)) section="Intro";
    else if(repeated[index+1]&&!isRepeated) section="Pre-Chorus";
    else if(repeated[index-1]&&!isRepeated&&ratio<0.85) section="Post-Chorus";
    else if(ratio>=0.9) section="Outro";
    else if(ratio>=0.62&&ratio<0.82&&!isRepeated) section="Bridge";
    else section="Verse";
    const densityFactor=clamp(densities[index]/Math.max(0.8,average*1.45),0.15,1);
    return {index,section,intensity:clamp(energy[section]*0.68+densityFactor*0.32,0.25,1),hasExplicitTag:tags[index]!==null,wordDensity:densities[index],isRepeated};
  });
  return {lines:analyzed,hasConfidentSections:confident,estimatedBeatInterval:onsets.length?clamp(onsets[Math.floor(onsets.length/2)],0.32,0.85):0.54};
}
export function beatPulseAt(time:number, interval:number, playing:boolean):number {
  if(!playing||interval<=0.1) return 0;
  const phase=((time/interval)%1+1)%1;
  return Math.exp(-phase*5.2);
}
/** Swift uses a signed 64-bit DJB2 hash over UTF-8 bytes. Keep it separate from renderer-specific seeds. */
function swiftSeed(text:string):bigint {
  let hash=5381n;
  for(const byte of new TextEncoder().encode(text)) hash=BigInt.asIntN(64,hash*33n+BigInt(byte));
  return hash;
}
export function chooseAutomaticPreset(meta:AnalyzedLineMeta, trackKey:string, fallback:string, enabled:boolean, confident:boolean):string {
  if(!enabled||!confident) return fallback;
  const seed=swiftSeed(trackKey);
  const pick=(pool:string[],offset=0n)=>{const v=BigInt.asIntN(64,seed+offset);return pool[Number((v<0n?-v:v)%BigInt(pool.length))];};
  switch(meta.section) {
    case "Intro":return seed%2n===0n?"Blur Reveal":"Spotlight Reveal";
    case "Verse":return pick(["Depth Parallax","Typewriter Reveal","Blur Reveal","Letter Cascade"]);
    case "Pre-Chorus":return meta.intensity>0.72?"Vertical Shutter":"Letter Squeeze";
    case "Chorus":return pick(["Word Slam","Radial Burst","Particle Formation","Elastic Pop","Kinetic Stack"],1n);
    case "Post-Chorus":return meta.intensity>0.78?"Neon Flicker":"Wave Typography";
    case "Bridge":return pick(["Liquid Morph","Smoke & Embers","Echo Trail","Scramble Decode"],2n);
    case "Outro":return "Cinematic Zoom";
    default:return fallback;
  }
}
