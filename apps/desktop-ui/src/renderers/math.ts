// Exact port of MotionEasing, AnimationMath, MotionPhaseTimeline, MotionCameraRig,
// MotionMaterialID, ArtDirectionProfile palettes, and TeluguTypography helpers.

import type { LyricWord } from "../types";

export const MotionEasing = {
  clamp01(x: number): number {
    return Math.min(Math.max(x, 0), 1);
  },
  clamp(x: number, min = 0, max = 1): number {
    return Math.min(Math.max(x, min), max);
  },
  easeOutQuad(t: number): number {
    const x = this.clamp01(t);
    return 1 - (1 - x) * (1 - x);
  },
  easeOutCubic(t: number): number {
    const x = this.clamp01(t);
    const inv = 1 - x;
    return 1 - inv * inv * inv;
  },
  easeOutQuart(t: number): number {
    const x = this.clamp01(t);
    const inv = 1 - x;
    return 1 - inv * inv * inv * inv;
  },
  easeOutQuint(t: number): number {
    const x = this.clamp01(t);
    const inv = 1 - x;
    return 1 - inv * inv * inv * inv * inv;
  },
  easeOutExpo(t: number): number {
    const x = this.clamp01(t);
    return x >= 0.999 ? 1 : 1 - Math.pow(2, -10 * x);
  },
  easeOutCirc(t: number): number {
    const x = this.clamp01(t);
    const m = x - 1;
    return Math.sqrt(Math.max(0, 1 - m * m));
  },
  easeInQuad(t: number): number {
    const x = this.clamp01(t);
    return x * x;
  },
  easeInCubic(t: number): number {
    const x = this.clamp01(t);
    return x * x * x;
  },
  easeInQuart(t: number): number {
    const x = this.clamp01(t);
    return x * x * x * x;
  },
  easeInExpo(t: number): number {
    const x = this.clamp01(t);
    return x <= 0.001 ? 0 : Math.pow(2, 10 * x - 10);
  },
  easeInOutCubic(t: number): number {
    const x = this.clamp01(t);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  },
  easeInOutQuart(t: number): number {
    const x = this.clamp01(t);
    return x < 0.5 ? 8 * x * x * x * x : 1 - Math.pow(-2 * x + 2, 4) / 2;
  },
  easeOutBack(t: number, overshoot = 1.56): number {
    const x = this.clamp01(t);
    const c1 = overshoot;
    const c3 = c1 + 1;
    const m = x - 1;
    return 1 + c3 * m * m * m + c1 * m * m;
  },
  easeInBack(t: number, anticipation = 1.35): number {
    const x = this.clamp01(t);
    const c1 = anticipation;
    const c3 = c1 + 1;
    return c3 * x * x * x - c1 * x * x;
  },
  anticipateAndLaunch(t: number, dipFraction = 0.18, dipAmount = 0.09): number {
    const x = this.clamp01(t);
    if (x <= dipFraction) {
      const u = x / Math.max(0.01, dipFraction);
      return -Math.sin(u * Math.PI) * dipAmount;
    }
    const u = (x - dipFraction) / Math.max(0.01, 1 - dipFraction);
    return this.easeOutExpo(u);
  },
  springSettle(age: number, stiffness = 18.0, damping = 0.16): number {
    if (age <= 0) return 0;
    return 1 - Math.exp(-age / Math.max(0.04, damping)) * Math.cos(age * stiffness);
  },
  dampedImpact(age: number, decay = 0.14, freq = 42.0): number {
    if (age <= 0) return 0;
    return Math.exp(-age / Math.max(0.04, decay)) * Math.sin(age * freq);
  },
  smoothstep(t: number): number {
    const x = this.clamp01(t);
    return x * x * (3 - 2 * x);
  },
};

export const AnimationMath = {
  seeded(seed: number, salt: number): number {
    const x = Math.sin(seed * 127.1 + salt * 311.7) * 43758.5453123;
    return x - Math.floor(x);
  },
  stableSeed(str: string): number {
    let h = 2166136261;
    for (let i = 0; i < str.length; i++) {
      h ^= str.charCodeAt(i);
      h = Math.imul(h, 16777619);
    }
    return Math.abs(h % 100000);
  },
  landingKick(age: number): number {
    if (age <= 0) return 0;
    return Math.exp(-age / 0.18) * Math.sin(age * 19.0);
  },
  constellationKick(age: number): number {
    if (age <= 0) return 0;
    return Math.exp(-age / 0.22) * Math.cos(age * 15.0);
  },
  pointOnPath(pts: Array<{ x: number; y: number }>, t: number): { x: number; y: number } {
    if (pts.length === 0) return { x: 0, y: 0 };
    if (pts.length === 1) return pts[0];
    const u = MotionEasing.clamp01(t) * (pts.length - 1);
    const i = Math.min(pts.length - 2, Math.floor(u));
    const f = u - i;
    return {
      x: pts[i].x + (pts[i + 1].x - pts[i].x) * f,
      y: pts[i].y + (pts[i + 1].y - pts[i].y) * f,
    };
  },
  tracePartialPath(
    ctx: CanvasRenderingContext2D,
    pts: Array<{ x: number; y: number }>,
    from: number,
    to: number,
  ): void {
    if (pts.length < 2 || to <= from) return;
    const f = MotionEasing.clamp01(from);
    const t = MotionEasing.clamp01(to);
    const startIdx = f * (pts.length - 1);
    const endIdx = t * (pts.length - 1);
    const p0 = this.pointOnPath(pts, f);
    ctx.beginPath();
    ctx.moveTo(p0.x, p0.y);
    for (let i = Math.ceil(startIdx); i <= Math.floor(endIdx); i++) {
      ctx.lineTo(pts[i].x, pts[i].y);
    }
    const p1 = this.pointOnPath(pts, t);
    ctx.lineTo(p1.x, p1.y);
  },
  traceStarPath(ctx: CanvasRenderingContext2D, cx: number, cy: number, radius: number): void {
    ctx.beginPath();
    const spikes = 4;
    for (let i = 0; i < spikes * 2; i++) {
      const r = i % 2 === 0 ? radius : radius * 0.34;
      const a = (i * Math.PI) / spikes - Math.PI / 2;
      const x = cx + Math.cos(a) * r;
      const y = cy + Math.sin(a) * r;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.closePath();
  },
  readableOn(hexOrCss: string): string {
    const rgb = parseColorToRgb(hexOrCss);
    const lum = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    return lum > 0.52 ? "#0d0f12" : "#ffffff";
  },
  rgba(color: string, alpha: number): string {
    const [r, g, b] = parseColorToRgb(color);
    return `rgba(${Math.round(r * 255)}, ${Math.round(g * 255)}, ${Math.round(b * 255)}, ${MotionEasing.clamp01(alpha).toFixed(3)})`;
  },
  msFmod(x: number, y: number): number {
    return x - y * Math.trunc(x / y);
  },
};

export function parseColorToRgb(input: string): [number, number, number] {
  const s = input.trim();
  if (s.startsWith("#")) {
    const h = s.slice(1);
    if (h.length === 3) {
      return [
        parseInt(h[0] + h[0], 16) / 255,
        parseInt(h[1] + h[1], 16) / 255,
        parseInt(h[2] + h[2], 16) / 255,
      ];
    }
    if (h.length >= 6) {
      return [
        parseInt(h.slice(0, 2), 16) / 255,
        parseInt(h.slice(2, 4), 16) / 255,
        parseInt(h.slice(4, 6), 16) / 255,
      ];
    }
  }
  const m = s.match(/rgba?\(([^)]+)\)/i);
  if (m) {
    const parts = m[1].split(",").map((p) => parseFloat(p.trim()));
    if (parts.length >= 3 && parts.every(Number.isFinite)) {
      return [parts[0] / 255, parts[1] / 255, parts[2] / 255];
    }
  }
  return [0.73, 0.95, 0.42];
}

export interface ArtPalette {
  bg: string;
  primary: string;
  accent: string;
  secondary: string;
}

export function resolveArtDirectionPalette(
  profile: string | undefined,
  fallback: ArtPalette,
): ArtPalette {
  switch (profile) {
    case "Rock":
      return { bg: "rgb(18,17,17)", primary: "rgb(240,235,222)", accent: "rgb(209,64,46)", secondary: "rgb(143,138,128)" };
    case "Romantic":
      return { bg: "rgb(23,17,18)", primary: "rgb(245,232,224)", accent: "rgb(217,140,128)", secondary: "rgb(168,143,138)" };
    case "Electronic":
      return { bg: "rgb(11,14,18)", primary: "rgb(235,242,247)", accent: "rgb(92,184,224)", secondary: "rgb(122,148,173)" };
    case "Hip-Hop":
      return { bg: "rgb(17,16,15)", primary: "rgb(245,237,214)", accent: "rgb(224,166,56)", secondary: "rgb(153,143,122)" };
    case "Classical":
      return { bg: "rgb(19,18,17)", primary: "rgb(242,237,227)", accent: "rgb(194,173,133)", secondary: "rgb(148,143,133)" };
    case "Ambient":
      return { bg: "rgb(14,19,21)", primary: "rgb(227,237,235)", accent: "rgb(117,184,168)", secondary: "rgb(133,158,158)" };
    case "Metal":
      return { bg: "rgb(10,10,11)", primary: "rgb(237,237,232)", accent: "rgb(194,41,41)", secondary: "rgb(133,133,133)" };
    case "Indie":
      return { bg: "rgb(22,21,19)", primary: "rgb(242,237,219)", accent: "rgb(199,158,97)", secondary: "rgb(153,148,133)" };
    default:
      return fallback;
  }
}

export class MotionPhaseTimeline {
  readonly lineSpan: number;
  readonly rawProgress: number;
  readonly enterLinear: number;
  readonly enterEased: number;
  readonly enterBack: number;
  readonly exitLinear: number;
  readonly exitEased: number;
  readonly exitExpo: number;
  readonly presenceOpacity: number;

  constructor(
    readonly position: number,
    readonly lineStart: number,
    readonly lineEnd: number,
    readonly enterDuration: number,
    readonly exitDuration: number,
    readonly isPlain: boolean,
  ) {
    this.lineSpan = Math.max(0.35, lineEnd - lineStart);
    this.rawProgress = isPlain ? 0.5 : MotionEasing.clamp01((position - lineStart) / this.lineSpan);
    const safeEnter = Math.min(enterDuration, this.lineSpan * 0.55);
    this.enterLinear = isPlain
      ? 1
      : MotionEasing.clamp01((position - lineStart) / Math.max(0.12, safeEnter));
    this.enterEased = MotionEasing.easeOutExpo(this.enterLinear);
    this.enterBack = MotionEasing.easeOutBack(this.enterLinear, 1.45);
    const safeExit = Math.min(exitDuration, this.lineSpan * 0.35);
    const remaining = lineEnd - position;
    this.exitLinear = isPlain
      ? 0
      : MotionEasing.clamp01(1 - remaining / Math.max(0.12, safeExit));
    this.exitEased = MotionEasing.easeInCubic(this.exitLinear);
    this.exitExpo = MotionEasing.easeInExpo(this.exitLinear);
    this.presenceOpacity = isPlain
      ? 1
      : MotionEasing.clamp01(
          MotionEasing.easeOutQuad(this.enterLinear / 0.45) * (1 - this.exitEased),
        );
  }

  staggerEnter(index: number, count: number, maxTotal = 0.55, perItem = 0.32): number {
    if (this.isPlain) return 1;
    const step = count <= 1 ? 0 : Math.min(0.075, maxTotal / Math.max(1, count - 1));
    const delay = index * step;
    return MotionEasing.clamp01(
      (this.position - (this.lineStart + delay)) / Math.max(0.14, perItem),
    );
  }

  staggerExit(index: number, count: number, maxTotal = 0.25): number {
    if (this.isPlain || this.exitLinear <= 0) return 0;
    const step = count <= 1 ? 0 : Math.min(0.04, maxTotal / Math.max(1, count - 1));
    const delay = index * step;
    const remaining = this.lineEnd - this.position;
    return MotionEasing.clamp01(1 - (remaining - delay) / Math.max(0.12, this.exitDuration));
  }

  wordAge(word: LyricWord): number {
    return this.isPlain ? 0.8 : Math.max(0, this.position - word.start);
  }

  isWordActive(word: LyricWord): boolean {
    if (this.isPlain) return false;
    const end = word.end > word.start ? word.end : word.start + 0.45;
    return this.position >= word.start && this.position < end + 0.06;
  }
}

export interface CameraRigTransform {
  panX: number;
  panY: number;
  zoom: number;
  yaw: number;
  pitch: number;
  roll: number;
  cssTransform: string;
}

export function computeCameraRig(
  mode: string,
  clock: number,
  lineProgress: number,
  enterProgress: number,
  exitProgress: number,
  depth: number,
  energy: number,
  seed: number,
): CameraRigTransform {
  const d = depth;
  let panX = 0;
  let panY = 0;
  let zoom = 1;
  let yaw = 0;
  let pitch = 0;
  let roll = 0;

  switch (mode) {
    case "Locked":
      break;
    case "Dolly In":
      panX = Math.sin(clock * 0.16) * 6 * d;
      panY = (0.5 - lineProgress) * 10 * d;
      zoom = 0.95 + lineProgress * 0.11 * d + exitProgress * 0.08 * d;
      yaw = Math.sin(clock * 0.14) * 2.2 * d;
      pitch = (1 - enterProgress) * 4 * d;
      break;
    case "3D Orbit":
      panX = Math.sin(clock * 0.34 + seed) * 18 * d;
      panY = Math.cos(clock * 0.27 + seed) * 10 * d;
      zoom = 0.97 + 0.05 * Math.cos(clock * 0.22) * d;
      yaw = Math.sin(clock * 0.36 + seed) * 12 * d;
      pitch = Math.cos(clock * 0.28 + seed) * 7.5 * d;
      roll = Math.sin(clock * 0.21) * 1.6 * d;
      break;
    case "Tracking":
      panX = (lineProgress - 0.5) * -32 * d;
      panY = Math.sin(lineProgress * Math.PI) * -8 * d;
      zoom = 0.99 + 0.04 * energy * d;
      yaw = (lineProgress - 0.5) * 6.5 * d;
      pitch = Math.sin(clock * 0.3) * 1.8 * d;
      break;
    case "Handheld":
      panX = (Math.sin(clock * 2.1) * 4.5 + Math.cos(clock * 3.7) * 2.5) * (0.6 + energy * 0.7) * d;
      panY = (Math.cos(clock * 2.4) * 3.5 + Math.sin(clock * 4.3) * 1.8) * (0.6 + energy * 0.7) * d;
      zoom = 1 + energy * 0.03 * d;
      yaw = Math.sin(clock * 1.7) * 2.8 * d;
      pitch = Math.cos(clock * 2.2) * 2.2 * d;
      roll = Math.sin(clock * 1.4) * 1.1 * d;
      break;
    default: // Auto / Slow Drift
      panX = Math.sin(clock * 0.24 + seed) * 12 * d;
      panY = Math.cos(clock * 0.19 + seed) * 8 * d;
      zoom = 1 + 0.025 * Math.sin(clock * 0.18) * d;
      yaw = Math.sin(clock * 0.22 + seed) * 3.8 * d;
      pitch = Math.cos(clock * 0.18 + seed) * 2.2 * d;
      break;
  }

  return {
    panX,
    panY,
    zoom,
    yaw,
    pitch,
    roll,
    cssTransform: `perspective(900px) translate3d(${panX.toFixed(1)}px, ${panY.toFixed(1)}px, 0) scale(${zoom.toFixed(3)}) rotateY(${yaw.toFixed(2)}deg) rotateX(${pitch.toFixed(2)}deg) rotateZ(${roll.toFixed(2)}deg)`,
  };
}

export function materialTextCss(
  material: string,
  primary: string,
  accent: string,
  secondary: string,
  clock: number,
  active: boolean,
): { style: string; shadow: string } {
  const hueShift = Math.round(((clock * 22) % 360 + 360) % 360);
  switch (material) {
    case "Matte":
      return {
        style: `color:${AnimationMath.rgba(primary, active ? 0.96 : 0.80)}`,
        shadow: "0 4px 10px rgba(0,0,0,0.45)",
      };
    case "Liquid Glass":
      return {
        style: `background:linear-gradient(135deg, rgba(255,255,255,0.96), ${AnimationMath.rgba(primary, 0.84)}, ${AnimationMath.rgba(accent, 0.78)}, rgba(255,255,255,0.9));-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: `0 6px 16px ${AnimationMath.rgba(accent, 0.28)}`,
      };
    case "Chrome":
      return {
        style: `background:linear-gradient(165deg, #fff 0%, #949494 36%, #2d2d2d 48%, ${accent} 54%, #f5f5f5 72%, #757575 100%);-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: "0 8px 18px rgba(0,0,0,0.72)",
      };
    case "Holographic":
      return {
        style: `background:linear-gradient(125deg, hsl(${(194 + hueShift) % 360},65%,78%), hsl(${(295 + hueShift) % 360},60%,80%), hsl(${(115 + hueShift) % 360},55%,78%), hsl(${(210 + hueShift) % 360},65%,78%));-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: `0 4px 18px ${AnimationMath.rgba(accent, 0.34)}`,
      };
    case "Metallic":
      return {
        style: `background:linear-gradient(135deg, rgba(255,255,255,0.95), ${accent} 35%, ${AnimationMath.rgba(primary, 0.55)} 55%, ${accent});-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: "0 7px 14px rgba(0,0,0,0.62)",
      };
    case "Neon":
      return {
        style: `background:linear-gradient(180deg, #fff, ${accent});-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: `0 0 20px ${AnimationMath.rgba(accent, 0.65)}, 0 0 6px ${AnimationMath.rgba(accent, 0.45)}`,
      };
    case "Frosted Glass":
      return {
        style: `background:linear-gradient(180deg, rgba(255,255,255,0.94), rgba(255,255,255,0.68), ${AnimationMath.rgba(secondary, 0.75)});-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: "0 5px 14px rgba(0,0,0,0.36)",
      };
    case "Iridescent":
      return {
        style: `background:linear-gradient(135deg, ${primary}, hsl(${(260 + hueShift * 0.6) % 360},48%,78%), ${accent}, hsl(${(30 + hueShift * 0.6) % 360},52%,80%));-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: `0 4px 16px ${AnimationMath.rgba(accent, 0.30)}`,
      };
    case "Emissive":
      return {
        style: `background:linear-gradient(180deg, #fff, ${accent}, ${primary});-webkit-background-clip:text;background-clip:text;color:transparent`,
        shadow: `0 0 24px ${AnimationMath.rgba(accent, 0.55)}`,
      };
    default: // Auto
      return {
        style: active
          ? `color:${accent}`
          : `color:${AnimationMath.rgba(primary, 0.88)}`,
        shadow: active
          ? `0 0 18px ${AnimationMath.rgba(accent, 0.34)}, 0 4px 10px rgba(0,0,0,0.45)`
          : "0 4px 10px rgba(0,0,0,0.45)",
      };
  }
}

export const TeluguTypography = {
  // Matches Telugu, Devanagari, Tamil, Kannada, Malayalam, Bengali, Gurmukhi, Gujarati, Odia.
  needsClusterSafeAnimation(text: string): boolean {
    return /[\u0900-\u0D7F]/.test(text);
  },
  isTelugu(text: string): boolean {
    return /[\u0C00-\u0C7F]/.test(text);
  },
  displayCased(text: string, upper: boolean): string {
    if (!upper || this.needsClusterSafeAnimation(text)) return text;
    return text.toUpperCase();
  },
  safeTracking(amountPx: number, text: string): number {
    return this.needsClusterSafeAnimation(text) ? 0 : amountPx;
  },
  safeItalic(flag: boolean, text: string): boolean {
    return this.needsClusterSafeAnimation(text) ? false : flag;
  },
  fontFamily(baseFamily: string, text: string): string {
    const indicStack = `'Noto Sans Telugu', 'Nirmala UI', 'Gautami', 'Vani', 'Kohinoor Telugu', 'Telugu Sangam MN'`;
    if (this.needsClusterSafeAnimation(text)) {
      return `${indicStack}, 'Segoe UI', system-ui, sans-serif`;
    }
    switch (baseFamily) {
      case "New York":
      case "Didot":
        return `'Georgia', 'Times New Roman', ${indicStack}, serif`;
      case "Helvetica Neue":
        return `'Segoe UI', 'Helvetica Neue', Arial, ${indicStack}, sans-serif`;
      case "Avenir Next":
      case "Futura":
        return `'Segoe UI Variable Display', 'Avenir Next', 'Trebuchet MS', ${indicStack}, sans-serif`;
      case "SF Pro":
        return `'Segoe UI Variable Text', 'Segoe UI', system-ui, ${indicStack}, sans-serif`;
      case "Kohinoor Telugu":
      case "Telugu Sangam MN":
        return `${indicStack}, 'Segoe UI', system-ui, sans-serif`;
      default:
        return `'Segoe UI Variable Display', 'Segoe UI', 'Inter', system-ui, ${indicStack}, sans-serif`;
    }
  },
  monoFamily(text: string): string {
    if (this.needsClusterSafeAnimation(text)) return this.fontFamily("Kohinoor Telugu", text);
    return `'Cascadia Mono', 'Consolas', 'SFMono-Regular', ui-monospace, monospace`;
  },
  lineHeight(text: string): number {
    return this.needsClusterSafeAnimation(text) ? 1.48 : 1.18;
  },
};

// RenderLine word arrays are immutable once built; layout dimensions and font
// are stable between clock ticks. Bound memoization during resize/settings changes.
const rowCache=new WeakMap<LyricWord[],Map<string,LyricWord[][]>>();
const fontSizeCache=new WeakMap<LyricWord[],Map<string,number>>();
const complexWordsCache=new WeakMap<LyricWord[],boolean>();
function complexWords(words:LyricWord[]):boolean{
  let result=complexWordsCache.get(words);
  if(result===undefined){result=words.some(w=>TeluguTypography.needsClusterSafeAnimation(w.text));complexWordsCache.set(words,result);}
  return result;
}
function safeLayoutValue(value:number,fallback:number,min:number,max:number):number{
  return Number.isFinite(value)?Math.min(max,Math.max(min,value)):fallback;
}
export function measuredRows(
  words: LyricWord[],
  maxWidth: number,
  fontSize: number,
  widthFactor = 0.56,
): LyricWord[][] {
  if(words.length===0)return [];
  const w=safeLayoutValue(maxWidth,640,1,32768);
  const fs=safeLayoutValue(fontSize,16,1,512);
  const width=safeLayoutValue(widthFactor,.56,.1,2);
  const factor=complexWords(words)?Math.max(width,.90):width;
  const approxChars=Math.max(6,Math.floor(w/Math.max(8,fs*factor)));
  let cache=rowCache.get(words);if(!cache){cache=new Map();rowCache.set(words,cache);}
  // The actual row algorithm depends only on this integer capacity.
  const key=String(approxChars);const cached=cache.get(key);if(cached)return cached;
  const rows:LyricWord[][]=[];let current:LyricWord[]=[];let used=0;
  for(const word of words){
    const add=word.text.length+(current.length===0?0:1);
    if(current.length>0&&used+add>approxChars){rows.push(current);current=[word];used=word.text.length;}
    else{current.push(word);used+=add;}
  }
  if(current.length>0)rows.push(current);
  if(cache.size>=24)cache.clear();cache.set(key,rows);return rows;
}
export function fitFontSize(
 base:number, words:LyricWord[], maxW:number, maxH:number,
 widthFactor=.58,lineFactor=1.28,
):number{
  const target=safeLayoutValue(base,16,16,512);
  if(words.length===0)return target;
  const w=safeLayoutValue(maxW,640,1,32768),h=safeLayoutValue(maxH,360,1,32768);
  const factor=safeLayoutValue(widthFactor,.58,.1,2),line=safeLayoutValue(lineFactor,1.28,.5,4);
  const lf=complexWords(words)?Math.max(line,1.56):line;
  let cache=fontSizeCache.get(words);if(!cache){cache=new Map();fontSizeCache.set(words,cache);}
  const key=`${target}:${w}:${h}:${factor}:${lf}`;
  const found=cache.get(key);if(found!==undefined)return found;
  let sz=target;
  // Explicit finite upper bound: Infinity or malformed persisted settings can
  // never trap the UI thread. At ordinary sizes this is the original 0.9 fit.
  for(let i=0;i<48&&sz>16;i++){
    if(measuredRows(words,w,sz,factor).length*sz*lf<=h)break;
    sz*=.9;
  }
  const value=Math.max(16,sz);
  if(cache.size>=16)cache.clear();cache.set(key,value);return value;
}

const WORD_ICON_SVG: Array<[RegExp, string]> = [
  [/\b(star|stars|sky|night|moon|glow|light|sun|shine)\b/i, `<path d="M12 2l2.6 6.4L21 11l-6.4 2.6L12 20l-2.6-6.4L3 11l6.4-2.6L12 2z" fill="currentColor"/>`],
  [/\b(heart|love|kiss|hold|feel|soul)\b/i, `<path d="M12 20s-7-4.5-7-10a4 4 0 0 1 7-2.6A4 4 0 0 1 19 10c0 5.5-7 10-7 10z" fill="currentColor"/>`],
  [/\b(fire|burn|flame|heat|wild|spark)\b/i, `<path d="M12 2c1 4-1 5 2 8 2 2 3 4 2 7a5 5 0 0 1-10 0c0-3 2-5 3-7 0 2 1 3 2 3-1-4 0-7 1-11z" fill="currentColor"/>`],
  [/\b(rain|glass|tear|drop|water|ocean|wave|sea)\b/i, `<path d="M12 2C9 7 6 10.5 6 14a6 6 0 0 0 12 0c0-3.5-3-7-6-12z" fill="currentColor"/>`],
  [/\b(music|song|beat|echo|sound|voice|sing)\b/i, `<path d="M9 18V6l11-2v12M9 18a3 3 0 1 1-2-2.8M20 16a3 3 0 1 1-2-2.8" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round"/>`],
  [/\b(time|clock|midnight|hour|wait|forever)\b/i, `<circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="2" fill="none"/><path d="M12 7v5l3 2" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round"/>`],
  [/\b(eye|eyes|look|see|watch|dream)\b/i, `<path d="M2 12s4-6 10-6 10 6 10 6-4 6-10 6S2 12 2 12z" stroke="currentColor" stroke-width="2" fill="none"/><circle cx="12" cy="12" r="3" fill="currentColor"/>`],
  [/\b(fly|wind|air|drift|cloud|fade|fall)\b/i, `<path d="M4 15h12a3 3 0 1 0 0-6 4 4 0 0 0-7.7-1A3.5 3.5 0 0 0 4 15z" fill="currentColor"/>`],
  [/\b(home|door|lamp|window|city|road|map|harbor)\b/i, `<path d="M12 2a7 7 0 0 0-7 7c0 5 7 13 7 13s7-8 7-13a7 7 0 0 0-7-7zm0 9.5a2.5 2.5 0 1 1 0-5 2.5 2.5 0 0 1 0 5z" fill="currentColor"/>`],
];

const wordIconPathCache=new Map<string,string|null>();
export function wordIconSvg(word: string, size: number, color: string, age: number): string | null {
  let path=wordIconPathCache.get(word);
  if(path===undefined){
    path=WORD_ICON_SVG.find(([re])=>re.test(word))?.[1]??null;
    wordIconPathCache.set(word,path);
    if(wordIconPathCache.size>768)wordIconPathCache.delete(wordIconPathCache.keys().next().value!);
  }
  if(path===null)return null;
  const spring = Math.max(0.2, 1 - Math.exp(-Math.max(0, age) / 0.14) * Math.cos(14 * Math.max(0, age)));
  return `<svg viewBox="0 0 24 24" width="${Math.round(size)}" height="${Math.round(size)}" style="display:inline-block;flex-shrink:0;color:${color};transform:scale(${spring.toFixed(3)}) rotate(${(-10 * Math.exp(-Math.max(0, age) / 0.16)).toFixed(1)}deg)">${path}</svg>`;
}

export function fontWeightNum(weight: string): number {
  switch (weight) {
    case "Regular": return 400;
    case "Medium": return 500;
    case "Semibold": return 600;
    case "Heavy": return 800;
    case "Black": return 900;
    default: return 700;
  }
}
