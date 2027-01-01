// Primary system routing ported from SemanticMotionEngine.swift.
// Secondary compositing is intentionally kept separate from existing renderer implementations.
import type { RenderStageData } from "./types";
type MotionDecision = {system:string; intensity:number; reason:string};
const motionGroups: string[][] = [
  [
    "Liquid Typography",
    "Elastic Typography",
    "Typography Morph",
    "3D Perspective Typography",
    "Wave Typography"
  ],
  [
    "Cinematic Reveal",
    "Shutter Typography",
    "Depth Explosion",
    "Volumetric Light Sweep",
    "Film Grain Typography"
  ],
  [
    "Shatter Typography",
    "Digital Glitch",
    "Particle Dissolve",
    "Pixel Sorting",
    "Typography Explosion"
  ],
  [
    "Particle Constellation",
    "Fluid Simulation",
    "Procedural Geometry Tunnel",
    "Recursive Typography",
    "3D Waveform Architecture"
  ],
  [
    "Swiss Grid Typography",
    "Brutalist Typography",
    "Split-Screen Typography",
    "Typography Collage",
    "Newspaper Motion"
  ],
  [
    "Anamorphic Typography",
    "Slit-Scan Typography",
    "Holographic Typography",
    "Infinite Typography",
    "Liquid Chrome"
  ]
];
const profiles: Record<string,Record<string,string>> = {
  "Rock": {
    "Intro": "Cinematic Reveal",
    "Verse": "Swiss Grid Typography",
    "Pre-Chorus": "Shutter Typography",
    "Chorus": "Shatter Typography",
    "Post-Chorus": "Brutalist Typography",
    "Bridge": "Film Grain Typography",
    "Outro": "Cinematic Reveal"
  },
  "Romantic": {
    "Intro": "Cinematic Reveal",
    "Verse": "Liquid Typography",
    "Pre-Chorus": "Volumetric Light Sweep",
    "Chorus": "Typography Morph",
    "Post-Chorus": "Wave Typography",
    "Bridge": "Fluid Simulation",
    "Outro": "Cinematic Reveal"
  },
  "Electronic": {
    "Intro": "Volumetric Light Sweep",
    "Verse": "Particle Constellation",
    "Pre-Chorus": "3D Waveform Architecture",
    "Chorus": "Procedural Geometry Tunnel",
    "Post-Chorus": "Digital Glitch",
    "Bridge": "Holographic Typography",
    "Outro": "Slit-Scan Typography"
  },
  "Hip-Hop": {
    "Intro": "Newspaper Motion",
    "Verse": "Swiss Grid Typography",
    "Pre-Chorus": "Split-Screen Typography",
    "Chorus": "Brutalist Typography",
    "Post-Chorus": "Recursive Typography",
    "Bridge": "Typography Collage",
    "Outro": "Film Grain Typography"
  },
  "Classical": {
    "Intro": "Cinematic Reveal",
    "Verse": "Anamorphic Typography",
    "Pre-Chorus": "Volumetric Light Sweep",
    "Chorus": "3D Perspective Typography",
    "Post-Chorus": "Wave Typography",
    "Bridge": "Infinite Typography",
    "Outro": "Cinematic Reveal"
  },
  "Ambient": {
    "Intro": "Fluid Simulation",
    "Verse": "Liquid Typography",
    "Pre-Chorus": "Volumetric Light Sweep",
    "Chorus": "Liquid Chrome",
    "Post-Chorus": "Particle Constellation",
    "Bridge": "Fluid Simulation",
    "Outro": "Cinematic Reveal"
  },
  "Metal": {
    "Intro": "Pixel Sorting",
    "Verse": "Brutalist Typography",
    "Pre-Chorus": "Shutter Typography",
    "Chorus": "Typography Explosion",
    "Post-Chorus": "Shatter Typography",
    "Bridge": "Digital Glitch",
    "Outro": "Particle Dissolve"
  },
  "Indie": {
    "Intro": "Film Grain Typography",
    "Verse": "Newspaper Motion",
    "Pre-Chorus": "Elastic Typography",
    "Chorus": "Typography Collage",
    "Post-Chorus": "Wave Typography",
    "Bridge": "Liquid Chrome",
    "Outro": "Cinematic Reveal"
  }
};
const cueSystem: Record<string,string> = {
  "falling": "Elastic Typography",
  "broken": "Shatter Typography",
  "fire": "Volumetric Light Sweep",
  "fly": "3D Perspective Typography",
  "drowning": "Liquid Typography",
  "running": "Slit-Scan Typography",
  "forever": "Infinite Typography",
  "explosion": "Typography Explosion",
  "love": "Typography Morph",
  "darkness": "Cinematic Reveal"
};
const lexicon: {cue:string;words:string[]}[] = [
  {
    "cue": "falling",
    "words": [
      "fall",
      "falling",
      "fallen",
      "drop",
      "dropping",
      "sink",
      "sinking",
      "gravity",
      "down"
    ]
  },
  {
    "cue": "broken",
    "words": [
      "broken",
      "break",
      "shatter",
      "shattered",
      "cracked",
      "torn",
      "apart",
      "pieces",
      "glass",
      "collapse"
    ]
  },
  {
    "cue": "fire",
    "words": [
      "fire",
      "burn",
      "burning",
      "flame",
      "flames",
      "ashes",
      "ember",
      "embers",
      "smoke",
      "heat",
      "ignite",
      "blaze"
    ]
  },
  {
    "cue": "fly",
    "words": [
      "fly",
      "flying",
      "float",
      "floating",
      "soar",
      "sky",
      "wings",
      "clouds",
      "rise",
      "rising",
      "air",
      "lift"
    ]
  },
  {
    "cue": "drowning",
    "words": [
      "drown",
      "drowning",
      "water",
      "ocean",
      "waves",
      "tide",
      "underwater",
      "submerged",
      "rain",
      "flood"
    ]
  },
  {
    "cue": "running",
    "words": [
      "run",
      "running",
      "race",
      "racing",
      "fast",
      "speed",
      "rush",
      "chase",
      "sprint",
      "escape",
      "pulse"
    ]
  },
  {
    "cue": "forever",
    "words": [
      "forever",
      "eternal",
      "endless",
      "infinite",
      "always",
      "neverending",
      "timeless",
      "echo",
      "infinity"
    ]
  },
  {
    "cue": "explosion",
    "words": [
      "explode",
      "explosion",
      "boom",
      "burst",
      "blast",
      "crash",
      "thunder",
      "detonate",
      "collide",
      "shockwave"
    ]
  },
  {
    "cue": "love",
    "words": [
      "love",
      "heart",
      "hold",
      "kiss",
      "touch",
      "darling",
      "beloved",
      "tender",
      "warm",
      "sweet",
      "prema"
    ]
  },
  {
    "cue": "darkness",
    "words": [
      "dark",
      "darkness",
      "night",
      "shadow",
      "shadows",
      "midnight",
      "black",
      "blind",
      "fade",
      "void",
      "silence"
    ]
  }
];
const phrases: {phrase:string;cue:string}[] = [
  {
    "phrase": "falling in love",
    "cue": "love"
  },
  {
    "phrase": "fall in love",
    "cue": "love"
  },
  {
    "phrase": "breaking apart",
    "cue": "broken"
  },
  {
    "phrase": "falling apart",
    "cue": "broken"
  },
  {
    "phrase": "on fire",
    "cue": "fire"
  },
  {
    "phrase": "fade away",
    "cue": "darkness"
  },
  {
    "phrase": "let go",
    "cue": "darkness"
  },
  {
    "phrase": "rise up",
    "cue": "fly"
  },
  {
    "phrase": "flying high",
    "cue": "fly"
  },
  {
    "phrase": "run away",
    "cue": "running"
  },
  {
    "phrase": "hold me",
    "cue": "love"
  }
];
const sequences: Record<string,Record<string,{system:string;intensity:number}>> = {
  "Editorial Arc": {
    "Intro": {
      "system": "Cinematic Reveal",
      "intensity": 0.72
    },
    "Verse": {
      "system": "Swiss Grid Typography",
      "intensity": 0.85
    },
    "Pre-Chorus": {
      "system": "Elastic Typography",
      "intensity": 1.0
    },
    "Chorus": {
      "system": "3D Perspective Typography",
      "intensity": 1.25
    },
    "Post-Chorus": {
      "system": "Wave Typography",
      "intensity": 1.05
    },
    "Bridge": {
      "system": "Fluid Simulation",
      "intensity": 0.92
    },
    "Outro": {
      "system": "Film Grain Typography",
      "intensity": 0.7
    }
  },
  "Kinetic Arc": {
    "Intro": {
      "system": "Volumetric Light Sweep",
      "intensity": 0.8
    },
    "Verse": {
      "system": "Shutter Typography",
      "intensity": 0.95
    },
    "Pre-Chorus": {
      "system": "Digital Glitch",
      "intensity": 1.05
    },
    "Chorus": {
      "system": "Typography Explosion",
      "intensity": 1.35
    },
    "Post-Chorus": {
      "system": "Pixel Sorting",
      "intensity": 1.15
    },
    "Bridge": {
      "system": "Liquid Chrome",
      "intensity": 0.95
    },
    "Outro": {
      "system": "Particle Dissolve",
      "intensity": 0.78
    }
  }
};

const negators=new Set(["not","never","dont","don't","cant","can't","wont","won't","no"]);
const tokenize=(s:string)=>s.toLowerCase().replace(/’/g,"'").match(/[\p{L}\p{N}]+(?:'[\p{L}\p{N}]+)*/gu)??[];
export function classifyMotionCue(text:string):{cue:string;negated:boolean} {
  const lower=tokenize(text).join(" ");
  for(const rule of phrases) {
    const pos=lower.indexOf(rule.phrase);
    if(pos>=0) return {cue:rule.cue,negated:tokenize(lower.slice(0,pos)).slice(-2).some(t=>negators.has(t))};
  }
  const tokens=tokenize(text);
  for(let i=0;i<tokens.length;i++) {
    const hit=lexicon.find(rule=>rule.words.includes(tokens[i]));
    if(hit) return {cue:hit.cue,negated:tokens.slice(Math.max(0,i-2),i).some(t=>negators.has(t))};
  }
  return {cue:"neutral",negated:false};
}
export function inferMotionProfile(genre:string|undefined):string {
  const g=genre?.toLowerCase()??"";
  const choices:[string,string[]][]=[
    ["Metal",["metal","thrash","hardcore"]],["Rock",["rock","punk","grunge"]],
    ["Hip-Hop",["hip","rap","trap"]],["Electronic",["electronic","house","techno","synth","edm"]],
    ["Classical",["classical","orchestra","piano","baroque"]],["Ambient",["ambient","drone","chill"]],
    ["Romantic",["r&b","soul","romance","ballad"]],
  ];
  return choices.find(([,tokens])=>tokens.some(t=>g.includes(t)))?.[0]??"Indie";
}
function alternate(system:string,seed:number,recent:string[]):string {
  if(!recent.includes(system))return system;
  const group=motionGroups.find(g=>g.includes(system))??[];
  const other=group.filter(s=>s!==system);
  const fresh=other.filter(s=>!recent.includes(s));
  const choices=fresh.length?fresh:other;
  return choices.length?choices[Math.abs(seed)%choices.length]:system;
}
export function decideMotion(data:RenderStageData,recent:string[]=[]):MotionDecision {
  const settings=data.settings;
  const line=data.currentLine??data.lines[0];
  const manual=settings.selectedMotionSystem??"3D Perspective Typography";
  if(!line||data.isPlain)return {system:manual,intensity:1,reason:"Manual selection"};
  const meta=data.meta;
  const finalChorus=meta.section==="Chorus"&&data.lines.length>=6&&line.index/Math.max(1,data.lines.length-1)>=0.72;
  if(settings.autoMotionDirector===false)return {system:manual,intensity:finalChorus?1.2:1,reason:"Manual selection"};
  const energy=data.audio.isLiveSignal&&!data.audio.isSilent?data.audio.rms:meta.intensity;
  const boost=0.88+Math.min(0.32,Math.max(0,energy)*0.32);
  const semantic=settings.semanticMotionEnabled===false?{cue:"neutral",negated:false}:classifyMotionCue(line.text);
  const semanticSystem=cueSystem[semantic.cue];
  if(semanticSystem&&!semantic.negated) {
    const chosen=recent.length>=2&&recent.at(-1)===semanticSystem?alternate(semanticSystem,line.index,recent.slice(-2)):semanticSystem;
    return {system:chosen,intensity:Math.min(1.5,meta.intensity*(finalChorus?1.22:1)*boost+0.12),reason:"Semantic cue: "+semantic.cue};
  }
  const step=settings.activeSequenceName?sequences[settings.activeSequenceName]?.[meta.section]:undefined;
  if(step&&data.hasConfidentSections) {
    const system=recent.length>=2&&recent.slice(-2).every(x=>x===step.system)?alternate(step.system,line.index,recent.slice(-2)):step.system;
    return {system,intensity:step.intensity*(finalChorus?1.2:1),reason:"Sequence: "+settings.activeSequenceName};
  }
  const profile=!settings.artDirectionProfile||settings.artDirectionProfile==="Auto"?inferMotionProfile(data.trackGenre):settings.artDirectionProfile;
  const mapped=profiles[profile]?.[meta.section];
  if(mapped&&data.hasConfidentSections) {
    const system=recent.length>=2&&recent.slice(-2).every(x=>x===mapped)?alternate(mapped,line.index,recent.slice(-2)):mapped;
    return {system,intensity:Math.min(1.5,meta.intensity*(finalChorus?1.25:1)*boost),reason:profile+" · "+meta.section};
  }
  return {system:manual,intensity:0.9*boost,reason:"Conservative fallback"};
}
