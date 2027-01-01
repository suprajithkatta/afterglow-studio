// Faithful port of all 22 AnimationPresetID renderers from PresetLibrary.swift.

import {
  AnimationMath,
  computeCameraRig,
  fitFontSize,
  materialTextCss,
  measuredRows,
  MotionEasing,
  MotionPhaseTimeline,
  TeluguTypography,
} from "./math";
import { drawMotionParticles } from "./particles";
import { escapeHtml, type RenderStageData, type StyleRenderResult } from "./types";

interface PresetDescriptor {
  entryDuration: number;
  exitDuration: number;
  baseEnergy: number;
  usesCanvas: boolean;
}

export const PRESET_DESCRIPTORS: Record<string, PresetDescriptor> = {
  "Word Slam": { entryDuration: 0.28, exitDuration: 0.26, baseEnergy: 1.0, usesCanvas: true },
  "Elastic Pop": { entryDuration: 0.42, exitDuration: 0.26, baseEnergy: 0.88, usesCanvas: true },
  "Letter Cascade": { entryDuration: 0.36, exitDuration: 0.26, baseEnergy: 0.72, usesCanvas: false },
  "3D Flip": { entryDuration: 0.44, exitDuration: 0.30, baseEnergy: 0.82, usesCanvas: false },
  "Kinetic Stack": { entryDuration: 0.34, exitDuration: 0.30, baseEnergy: 0.90, usesCanvas: false },
  "Gravity Drop": { entryDuration: 0.50, exitDuration: 0.28, baseEnergy: 0.86, usesCanvas: true },
  "Cinematic Zoom": { entryDuration: 0.58, exitDuration: 0.44, baseEnergy: 0.65, usesCanvas: false },
  "Blur Reveal": { entryDuration: 0.52, exitDuration: 0.38, baseEnergy: 0.52, usesCanvas: false },
  "Depth Parallax": { entryDuration: 0.46, exitDuration: 0.36, baseEnergy: 0.60, usesCanvas: false },
  "Spotlight Reveal": { entryDuration: 0.44, exitDuration: 0.34, baseEnergy: 0.76, usesCanvas: true },
  "Vertical Shutter": { entryDuration: 0.40, exitDuration: 0.32, baseEnergy: 0.78, usesCanvas: false },
  "Particle Formation": { entryDuration: 0.54, exitDuration: 0.38, baseEnergy: 0.92, usesCanvas: true },
  "Liquid Morph": { entryDuration: 0.48, exitDuration: 0.36, baseEnergy: 0.68, usesCanvas: true },
  "Glitch Distortion": { entryDuration: 0.28, exitDuration: 0.22, baseEnergy: 0.95, usesCanvas: true },
  "Neon Flicker": { entryDuration: 0.42, exitDuration: 0.30, baseEnergy: 0.84, usesCanvas: false },
  "Smoke & Embers": { entryDuration: 0.56, exitDuration: 0.44, baseEnergy: 0.74, usesCanvas: true },
  "Scramble Decode": { entryDuration: 0.46, exitDuration: 0.26, baseEnergy: 0.76, usesCanvas: false },
  "Wave Typography": { entryDuration: 0.40, exitDuration: 0.30, baseEnergy: 0.74, usesCanvas: true },
  "Radial Burst": { entryDuration: 0.36, exitDuration: 0.30, baseEnergy: 0.96, usesCanvas: true },
  "Typewriter Reveal": { entryDuration: 0.48, exitDuration: 0.24, baseEnergy: 0.60, usesCanvas: false },
  "Letter Squeeze": { entryDuration: 0.44, exitDuration: 0.30, baseEnergy: 0.72, usesCanvas: false },
  "Echo Trail": { entryDuration: 0.42, exitDuration: 0.34, baseEnergy: 0.78, usesCanvas: false },
};

const SCRAMBLE_GLYPHS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#$%&*";
// Same liquid lobes as before, but the spatial trig is invariant. Only four
// phase terms vary per frame, and stable word identities permit DOM reuse.
const LIQUID_SAMPLES=Array.from({length:65},(_,i)=>{
  const a=i/64*Math.PI*2;
  return [Math.cos(a),Math.sin(a),Math.sin(3*a),Math.cos(3*a),Math.cos(5*a),Math.sin(5*a)] as const;
});
const presetWordIndices=new WeakMap<RenderStageData["lines"][number]["words"],Map<RenderStageData["lines"][number]["words"][number],number>>();
function wordIndices(words:RenderStageData["lines"][number]["words"]){
  let result=presetWordIndices.get(words);
  if(!result){result=new Map(words.map((word,i)=>[word,i]));presetWordIndices.set(words,result);}
  return result;
}
function boundedNumber(v:number|undefined,fallback:number,min:number,max:number):number{
  return v!==undefined&&Number.isFinite(v)?MotionEasing.clamp(v,min,max):fallback;
}

export function renderPresetScene(presetId: string, data: RenderStageData): StyleRenderResult {
  const line = data.currentLine ?? data.lines[0];
  if (!line) return { html: "", transitionKey: `preset-${presetId}-empty` };

  const desc = PRESET_DESCRIPTORS[presetId] ?? PRESET_DESCRIPTORS["Word Slam"];
  const durScale=boundedNumber(data.settings.presetDuration,1,.4,2.2);
  const rawIntensity=boundedNumber(data.settings.presetIntensity,1,.25,1.9);
  const liveBoost = data.audio.isLiveSignal && !data.audio.isSilent ? 1+boundedNumber(data.audio.beatIntensity,0,0,1)*.35 :1;
  const effIntensity = MotionEasing.clamp(rawIntensity * (0.68 + boundedNumber(data.meta.intensity,.5,0,1)*0.52) * liveBoost, 0.25, 1.9);
  const ph = new MotionPhaseTimeline(
    data.position,
    line.start,
    line.end,
    Math.max(0.16, desc.entryDuration * durScale),
    Math.max(0.16, desc.exitDuration * durScale),
    data.isPlain,
  );
  const sectionBoost = data.meta.section === "Chorus" ? 1.1 : data.meta.section === "Intro" || data.meta.section === "Outro" ? 0.92 : 1.0;
  const baseFs = Math.max(22, Math.min(data.size.width * (data.fullscreen ? 0.084 : 0.07), data.fullscreen ? 124 : 56)) * boundedNumber(data.textScale,1,.2,4)*sectionBoost;
  const isComplex = TeluguTypography.needsClusterSafeAnimation(line.text);
  const material = data.settings.motionMaterial ?? "Auto";
  const camMode = data.settings.motionCameraMode ?? "Auto";
  const energy = data.audio.isLiveSignal && !data.audio.isSilent ? data.audio.bass * 0.6 + data.audio.mid * 0.4 : data.meta.intensity * 0.6;
  const font = TeluguTypography.fontFamily(data.fontName, line.text);
  const monoFont = TeluguTypography.monoFamily(line.text);

  // Active/idle material recipes are identical across words; compute twice
  // per frame, not once per glyph or repeated echo.
  const activeStyle=materialTextCss(material,data.textColor,data.accentColor,data.secondaryColor,data.clock,true);
  const idleStyle=materialTextCss(material,data.textColor,data.accentColor,data.secondaryColor,data.clock,false);
  const wordStyle=(active:boolean)=>active?activeStyle:idleStyle;
  const indices=wordIndices(line.words);
  const useWholeWordEffects=isComplex||line.text.length>96||line.words.length>30;

  const makeRows = (fs: number, maxWFactor = 0.8, gapFactor = 0.26, wFactor = isComplex ? 0.9 : 0.58) => {
    const fitted = fitFontSize(fs, line.words, data.size.width * maxWFactor, data.size.height * 0.54, wFactor);
    const rows = measuredRows(line.words, data.size.width * maxWFactor, fitted, wFactor);
    return { fitted, rows, gap: fitted * gapFactor };
  };

  switch (presetId) {
    case "Word Slam": {
      const { fitted, rows, gap } = makeRows(baseFs * 1.04, 0.8, 0.24, isComplex ? 0.92 : 0.62);
      const rig = computeCameraRig(camMode === "Auto" ? "Locked" : camMode, data.clock, ph.rawProgress, ph.enterEased, ph.exitEased, 1, energy, line.index + 7);
      const slam = MotionEasing.anticipateAndLaunch(ph.enterLinear, 0.14, 0.08);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const wp = MotionEasing.easeOutExpo(ph.staggerEnter(wi, line.words.length, 0.34, 0.22));
            const impact = MotionEasing.dampedImpact(ph.wordAge(w), 0.14, 38);
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="display:inline-block;font-family:${font};font-size:${(fitted * 0.96).toFixed(1)}px;font-weight:900;${st.style};text-shadow:${st.shadow};transform-origin:bottom center;transform:translateY(${((1 - wp) * -72 - ph.exitEased * 42).toFixed(1)}px) scale(${(1 + impact * 0.12 * effIntensity).toFixed(3)}, ${(1.48 - 0.48 * wp - impact * 0.1 * effIntensity).toFixed(3)});opacity:${(MotionEasing.clamp01(wp * 1.6) * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(TeluguTypography.displayCased(w.text, true))}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.14).toFixed(1)}px;transform:${rig.cssTransform}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          const rw = w * (0.32 + 0.46 * Math.max(0, slam));
          const g = ctx.createLinearGradient(w / 2 - rw / 2, 0, w / 2 + rw / 2, 0);
          g.addColorStop(0, "rgba(0,0,0,0)");
          g.addColorStop(0.5, AnimationMath.rgba(data.accentColor, 0.75 * ph.presenceOpacity));
          g.addColorStop(1, "rgba(0,0,0,0)");
          ctx.fillStyle = g;
          ctx.fillRect(w / 2 - rw / 2, h * 0.9, rw, 3);
        },
        transitionKey: `preset-slam-${line.index}`,
      };
    }

    case "Elastic Pop": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.98, 0.8, 0.3);
      const rig = computeCameraRig(camMode, data.clock, ph.rawProgress, ph.enterEased, ph.exitEased, 1, energy, line.index + 7);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const age = Math.max(0, ph.position - (line.start + wi * 0.06));
            const sp = data.isPlain ? 1 : MotionEasing.springSettle(age, 18, 0.16);
            const active = ph.isWordActive(w);
            const sc = Math.max(0.05, sp + (active ? 0.09 * effIntensity : 0) - ph.exitEased * 0.35);
            const rot = (1 - sp) * (wi % 2 === 0 ? -14 : 14) + (wi % 2 === 0 ? -2.2 : 2.2);
            const st = wordStyle(active);
            return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:800;${st.style};text-shadow:${st.shadow};padding:2px 10px;border-radius:999px;background:${active?AnimationMath.rgba(data.accentColor,.16):"transparent"};transform:scale(${sc.toFixed(3)}) rotate(${rot.toFixed(2)}deg);opacity:${(MotionEasing.clamp01(sp * 2) * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.22).toFixed(1)}px;transform:${rig.cssTransform}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          const r = Math.min(w, h) * (0.2 + ph.enterEased * 0.28 + data.beatPulse * 0.06);
          ctx.strokeStyle = AnimationMath.rgba(data.accentColor, 0.34 * ph.presenceOpacity);
          ctx.lineWidth = 1.6;
          ctx.beginPath(); ctx.arc(w / 2, h / 2, r, 0, Math.PI * 2); ctx.stroke();
          ctx.strokeStyle = AnimationMath.rgba(data.accentColor, 0.18 * ph.presenceOpacity);
          ctx.lineWidth = 1;
          ctx.beginPath(); ctx.arc(w / 2, h / 2, r * 0.72, 0, Math.PI * 2); ctx.stroke();
        },
        transitionKey: `preset-elastic-${line.index}`,
      };
    }

    case "Letter Cascade": {
      const { fitted, rows, gap } = makeRows(baseFs * (isComplex ? 0.8 : 0.94), 0.8, 0.28);
      const htmlRows = rows
        .map((row, ri) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const active = ph.isWordActive(w);
            const st = wordStyle(active);
            if (useWholeWordEffects) {
              const wp = MotionEasing.easeOutQuart(ph.staggerEnter(wi, line.words.length, 0.45, 0.3));
              return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:translate(${((1 - wp) * -28).toFixed(1)}px, ${((1 - wp) * -32 + ph.exitEased * 34).toFixed(1)}px);opacity:${(wp * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
            }
            const chars = Array.from(w.text)
              .map((ch, ci) => {
                const cp = MotionEasing.easeOutQuart(ph.staggerEnter(ri * 12 + wi * 5 + ci, Math.max(12, line.text.length), 0.42, 0.26));
                return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:translate(${((1 - cp) * -18).toFixed(1)}px, ${((1 - cp) * -38 + ph.exitEased * 34 + wi * 2.2).toFixed(1)}px) rotate(${((1 - cp) * -12).toFixed(1)}deg);opacity:${(cp * (1 - ph.exitEased)).toFixed(3)}">${escapeHtml(ch)}</span>`;
              })
              .join("");
            return `<span style="display:inline-flex;white-space:nowrap">${chars}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.22).toFixed(1)}px">${htmlRows}<div style="width:${(data.size.width * 0.26 * ph.enterEased).toFixed(0)}px;height:2px;background:${AnimationMath.rgba(data.accentColor, 0.65 * ph.presenceOpacity)}"></div></div>`,
        transitionKey: `preset-cascade-${line.index}`,
      };
    }

    case "3D Flip": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.96, 0.8, 0.26);
      const rig = computeCameraRig(camMode === "Auto" ? "3D Orbit" : camMode, data.clock, ph.rawProgress, ph.enterEased, ph.exitEased, 1, energy, line.index + 7);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const wp = MotionEasing.easeOutQuart(ph.staggerEnter(wi, line.words.length, 0.42, 0.34));
            const we = MotionEasing.easeInCubic(ph.staggerExit(wi, line.words.length));
            const active = ph.isWordActive(w);
            const st = wordStyle(active);
            return `<span style="display:inline-block;padding:3px 9px;border-radius:6px;background:rgba(255,255,255,${active ? 0.08 : 0.03});font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};text-shadow:${st.shadow};transform:perspective(700px) rotateX(${((1 - wp) * -92 + we * 88).toFixed(1)}deg);opacity:${(MotionEasing.clamp01(wp * 1.8) * (1 - we)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.2).toFixed(1)}px;transform:${rig.cssTransform}">${htmlRows}</div>`,
        transitionKey: `preset-flip-${line.index}`,
      };
    }

    case "Kinetic Stack": {
      const { fitted, rows, gap } = makeRows(baseFs * 1.04, 0.66, 0.2);
      const htmlRows = rows
        .map((row, ri) => {
          const isEven = ri % 2 === 0;
          const dir = isEven ? -1 : 1;
          const rp = MotionEasing.easeOutExpo(ph.staggerEnter(ri, rows.length, 0.28, 0.28));
          const xOff = dir * (1 - rp) * 90 + dir * ph.exitEased * 70;
          const wordsHtml = row
            .map((w) => {
              const st = wordStyle(ph.isWordActive(w));
              return `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};text-shadow:${st.shadow};white-space:nowrap">${escapeHtml(w.text)}</span>`;
            })
            .join("");
          return `<div style="width:100%;display:flex;justify-content:${isEven ? "flex-start" : "flex-end"};gap:${gap.toFixed(1)}px;transform:translateX(${xOff.toFixed(1)}px);opacity:${(rp * (1 - ph.exitEased)).toFixed(3)}">${wordsHtml}</div>`;
        })
        .join("");
      return {
        html: `<div style="width:78%;display:flex;flex-direction:column;gap:2px">${htmlRows}</div>`,
        transitionKey: `preset-stack-${line.index}`,
      };
    }

    case "Gravity Drop": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.96, 0.8, 0.26);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const age = Math.max(0, ph.position - (line.start + wi * 0.055));
            const t = data.isPlain ? 1 : MotionEasing.clamp01(age / 0.48);
            const dropY = data.isPlain ? 0 : -110 * (1 - MotionEasing.easeOutQuart(t)) + MotionEasing.dampedImpact(Math.max(0, age - 0.14), 0.18, 26) * 26;
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:800;${st.style};text-shadow:${st.shadow};transform:translateY(${(dropY + ph.exitEased * 120).toFixed(1)}px) rotate(${((1 - t) * (wi % 2 === 0 ? 9 : -9)).toFixed(1)}deg);opacity:${(MotionEasing.clamp01(t * 2.5) * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.16).toFixed(1)}px">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          const g = ctx.createLinearGradient(w * 0.14, 0, w * 0.86, 0);
          g.addColorStop(0, "rgba(0,0,0,0)");
          g.addColorStop(0.5, AnimationMath.rgba(data.accentColor, 0.55 * ph.presenceOpacity));
          g.addColorStop(1, "rgba(0,0,0,0)");
          ctx.fillStyle = g;
          ctx.fillRect(w * 0.14, h * 0.88, w * 0.72, 2);
        },
        transitionKey: `preset-gravity-${line.index}`,
      };
    }

    case "Cinematic Zoom": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.78, 0.28);
      const rig = computeCameraRig(camMode === "Auto" ? "Dolly In" : camMode, data.clock, ph.rawProgress, ph.enterEased, ph.exitEased, 1, energy, line.index + 7);
      const zoom = 1.28 - 0.28 * ph.enterEased + ph.rawProgress * 0.06 + ph.exitEased * 0.42;
      const htmlRows = rows
        .map((row) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="font-family:${TeluguTypography.fontFamily("New York", line.text)};font-size:${fitted.toFixed(1)}px;font-weight:600;letter-spacing:${TeluguTypography.safeTracking(1.8, line.text)}px;${st.style};text-shadow:${st.shadow};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="position:relative;display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.18).toFixed(1)}px;transform:${rig.cssTransform} scale(${zoom.toFixed(3)});filter:blur(${((1 - ph.enterEased) * 4 + ph.exitEased * 8).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          ctx.strokeStyle = AnimationMath.rgba(data.accentColor, 0.18 * ph.presenceOpacity);
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.arc(w / 2, h / 2, Math.min(w, h) * 0.31 * zoom, 0, Math.PI * 2);
          ctx.stroke();
        },
        transitionKey: `preset-zoom-${line.index}`,
      };
    }

    case "Blur Reveal": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.78, 0.28);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const wp = MotionEasing.easeOutQuart(ph.staggerEnter(wi, line.words.length, 0.45, 0.36));
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="display:inline-block;font-family:${TeluguTypography.fontFamily("New York", line.text)};font-size:${fitted.toFixed(1)}px;font-weight:500;letter-spacing:${TeluguTypography.safeTracking((1 - wp) * 8 + 1, line.text).toFixed(1)}px;${st.style};text-shadow:${st.shadow};filter:blur(${((1 - wp) * 14 + ph.exitEased * 14).toFixed(1)}px);transform:scale(${(1.08 - 0.08 * wp).toFixed(3)});opacity:${(wp * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.2).toFixed(1)}px">${htmlRows}</div>`,
        transitionKey: `preset-blur-${line.index}`,
      };
    }

    case "Depth Parallax": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.78, 0.26);
      const parallax = Math.sin(data.clock * 0.75 + line.index) * 28 * effIntensity;
      const ghost = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => `<span style="font-family:${font};font-size:${(fitted * 1.48).toFixed(1)}px;font-weight:900;color:${AnimationMath.rgba(data.accentColor, 0.11 * ph.presenceOpacity)};white-space:nowrap">${escapeHtml(w.text)}</span>`)
          .join("")}</div>`)
        .join("");
      const hero = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="position:relative;width:100%;display:grid;place-items:center">
          <div style="grid-area:1/1;transform:translate(${(-parallax * 0.8).toFixed(1)}px, -12px);pointer-events:none">${ghost}</div>
          <div style="grid-area:1/1;transform:translateX(${(parallax * 0.35 + (1 - ph.enterEased) * 32 - ph.exitEased * 28).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)}">${hero}</div>
        </div>`,
        transitionKey: `preset-parallax-${line.index}`,
      };
    }

    case "Spotlight Reveal": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.96, 0.78, 0.26);
      const beamU = data.isPlain ? 0.5 : 0.12 + 0.76 * MotionEasing.easeInOutCubic(ph.rawProgress);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const norm = line.words.length <= 1 ? 0.5 : wi / (line.words.length - 1);
            const lit = Math.max(0, 1 - Math.abs(norm - beamU) * 2.2);
            return `<span style="font-family:${TeluguTypography.fontFamily("New York", line.text)};font-size:${fitted.toFixed(1)}px;font-weight:700;color:${lit > 0.3 ? data.accentColor : AnimationMath.rgba(data.textColor, 0.32 + 0.68 * lit)};text-shadow:0 4px ${(10 + 16 * lit).toFixed(0)}px ${AnimationMath.rgba(data.accentColor, 0.45 * lit)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.18).toFixed(1)}px;opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          const cx = w * beamU;
          const cy = h * 0.48;
          const r = Math.min(w, h) * 0.38;
          const g = ctx.createRadialGradient(cx, cy, 6, cx, cy, r);
          g.addColorStop(0, AnimationMath.rgba("#ffffff", 0.18 * ph.presenceOpacity));
          g.addColorStop(0.5, AnimationMath.rgba(data.accentColor, 0.14 * ph.presenceOpacity));
          g.addColorStop(1, "rgba(0,0,0,0)");
          ctx.fillStyle = g;
          ctx.beginPath(); ctx.arc(cx, cy, r, 0, Math.PI * 2); ctx.fill();
        },
        transitionKey: `preset-spot-${line.index}`,
      };
    }

    case "Vertical Shutter": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.96, 0.78, 0.24);
      const open = MotionEasing.easeOutCubic(ph.enterLinear) * (1 - MotionEasing.easeInCubic(ph.exitLinear));
      const clipPct = ((1 - open) * 50).toFixed(2);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;letter-spacing:${TeluguTypography.safeTracking(1.4, line.text)}px;${st.style};text-shadow:${st.shadow};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="position:relative;width:100%;display:grid;place-items:center">
          <div style="clip-path:inset(${clipPct}% 0 ${clipPct}% 0);opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>
          <div style="position:absolute;left:10%;right:10%;top:${clipPct}%;height:1.8px;background:${AnimationMath.rgba(data.accentColor, 0.65 * (1 - open * 0.5))}"></div>
          <div style="position:absolute;left:10%;right:10%;bottom:${clipPct}%;height:1.8px;background:${AnimationMath.rgba(data.accentColor, 0.65 * (1 - open * 0.5))}"></div>
        </div>`,
        transitionKey: `preset-shutter-${line.index}`,
      };
    }

    case "Particle Formation": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.78, 0.26);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const wp = MotionEasing.easeOutQuart(ph.staggerEnter(wi, line.words.length, 0.45, 0.34));
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:scale(${(0.76 + 0.24 * wp).toFixed(3)});filter:blur(${((1 - wp) * 9 + ph.exitEased * 8).toFixed(1)}px);opacity:${(wp * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.18).toFixed(1)}px">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          drawMotionParticles(ctx, w, h, {
            clock: data.clock, lineIndex: line.index, progress: ph.rawProgress, exitProgress: ph.exitEased,
            accent: data.accentColor, primary: data.textColor, count: 68, energy: effIntensity, behavior: "attraction",
            opacity: 0.85 * ph.presenceOpacity,
          });
        },
        transitionKey: `preset-particles-${line.index}`,
      };
    }

    case "Liquid Morph": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.96, 0.78, 0.28);
      const htmlRows = rows
        .map((row,ri) => `<div data-key="liquid-row:${line.index}:${ri}" style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const wave = Math.sin(data.clock * 1.9 + wi * 0.9) * 0.055 * effIntensity;
            const st = wordStyle(ph.isWordActive(w));
            return `<span data-key="liquid-word:${line.index}:${wi}" style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:800;${st.style};text-shadow:${st.shadow};transform:scale(${(1 + wave).toFixed(3)}, ${(1 - wave * 0.85).toFixed(3)}) translateY(${(Math.sin(data.clock * 1.6 + wi) * 6).toFixed(1)}px);white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          const cx = w / 2;
          const cy = h / 2;
          const r = Math.min(w, h) * 0.26;
          const sp3=Math.sin(data.clock*1.1),cp3=Math.cos(data.clock*1.1);
          const sp5=Math.sin(data.clock*.8),cp5=Math.cos(data.clock*.8);
          ctx.beginPath();
          for(let i=0;i<LIQUID_SAMPLES.length;i++){
            const [cos,sin,s3,c3,c5,s5]=LIQUID_SAMPLES[i];
            const mod=1+.16*(s3*cp3+c3*sp3)+.08*(c5*cp5+s5*sp5);
            const px=cx+cos*r*mod*1.48,py=cy+sin*r*mod*.74;
            if(i===0)ctx.moveTo(px,py);else ctx.lineTo(px,py);
          }
          ctx.closePath();
          ctx.fillStyle = AnimationMath.rgba(data.accentColor, 0.16 * ph.presenceOpacity);
          ctx.fill();
          ctx.strokeStyle = AnimationMath.rgba(data.accentColor, 0.36 * ph.presenceOpacity);
          ctx.lineWidth = 1.2;
          ctx.stroke();
        },
        transitionKey: `preset-liquid-${line.index}`,
      };
    }

    case "Glitch Distortion": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.78, 0.24);
      const tick = Math.floor(data.clock * 14);
      const split = (AnimationMath.seeded(tick + line.index * 5, 1) > 0.55 || ph.enterLinear < 0.35 ? 6 : 2) * effIntensity;
      const layer = (color: string, dx: number) =>
        rows
          .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
            .map((w) => `<span style="font-family:${monoFont};font-size:${(fitted * 0.92).toFixed(1)}px;font-weight:900;color:${color};white-space:nowrap">${escapeHtml(w.text)}</span>`)
            .join("")}</div>`)
          .join("")
          .replace(/^/, `<div style="grid-area:1/1;transform:translateX(${dx.toFixed(1)}px);opacity:0.68;pointer-events:none">`) + `</div>`;
      const hero = rows
        .map((row, ri) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px;transform:translateX(${((AnimationMath.seeded(tick + ri * 7, 2) - 0.5) * (ph.enterLinear < 0.4 ? 18 : 4)).toFixed(1)}px)">${row
          .map((w) => {
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="font-family:${monoFont};font-size:${(fitted * 0.92).toFixed(1)}px;font-weight:900;${st.style};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:grid;place-items:center;opacity:${ph.presenceOpacity.toFixed(3)}">${layer("rgb(250,56,77)", -split)}${layer("rgb(41,224,250)", split)}<div style="grid-area:1/1">${hero}</div></div>`,
        transitionKey: `preset-glitch-${line.index}`,
      };
    }

    case "Neon Flicker": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.76, 0.26);
      const flick = ph.enterLinear < 0.75 ? (AnimationMath.seeded(Math.floor(data.clock * 22) + line.index, 1) > 0.22 ? 1 : 0.35) : 0.94 + 0.06 * Math.sin(data.clock * 11);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;background:linear-gradient(180deg,#fff,${data.accentColor});-webkit-background-clip:text;background-clip:text;color:transparent;text-shadow:0 0 18px ${AnimationMath.rgba(data.accentColor, 0.8 * flick)};white-space:nowrap">${escapeHtml(w.text)}</span>`)
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="padding:18px 28px;border-radius:12px;border:1.6px solid ${AnimationMath.rgba(data.accentColor, 0.62 * flick)};box-shadow:0 0 16px ${AnimationMath.rgba(data.accentColor, 0.55 * flick)};opacity:${(ph.presenceOpacity * flick).toFixed(3)}">${htmlRows}</div>`,
        transitionKey: `preset-neon-${line.index}`,
      };
    }

    case "Smoke & Embers": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.96, 0.78, 0.26);
      const htmlRows = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const active = ph.isWordActive(w);
            return `<span style="font-family:${TeluguTypography.fontFamily("New York", line.text)};font-size:${fitted.toFixed(1)}px;font-weight:700;color:${active ? "#ffd28a" : AnimationMath.rgba(data.textColor, 0.88)};text-shadow:0 4px 16px rgba(255,117,46,0.45);white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="transform:translateY(${((1 - ph.enterEased) * 20 - ph.exitEased * 26).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          drawMotionParticles(ctx, w, h, {
            clock: data.clock * 0.85, lineIndex: line.index, progress: ph.rawProgress, exitProgress: ph.exitEased,
            accent: "#ff752e", primary: "#ffd175", count: 58, energy: effIntensity, behavior: "dissolve",
            opacity: 0.82 * ph.presenceOpacity,
          });
        },
        transitionKey: `preset-embers-${line.index}`,
      };
    }

    case "Scramble Decode": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.9, 0.78, 0.24);
      const tick = Math.floor(data.clock * 16);
      const htmlRows = rows
        .map((row, ri) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const wp = ph.staggerEnter(wi, line.words.length, 0.44, 0.28);
            let display = w.text;
            if (!isComplex && wp < 0.95) {
              const chars = Array.from(w.text);
              const lockCount = Math.floor(chars.length * wp);
              display = chars
                .map((ch, idx) => (idx < lockCount || /\s/.test(ch) ? ch : SCRAMBLE_GLYPHS[Math.floor(AnimationMath.seeded(tick + ri * 17 + wi * 11 + idx * 3, 1) * SCRAMBLE_GLYPHS.length) % SCRAMBLE_GLYPHS.length]))
                .join("");
            }
            const st = wordStyle(ph.isWordActive(w) || wp < 0.95);
            return `<span style="font-family:${monoFont};font-size:${(fitted * 0.92).toFixed(1)}px;font-weight:700;${st.style};opacity:${(isComplex ? wp * (1 - ph.exitEased) : 1 - ph.exitEased).toFixed(3)};white-space:nowrap">${escapeHtml(display)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:12px"><div style="font-family:${monoFont};font-size:10.5px;font-weight:700;letter-spacing:2.8px;color:${AnimationMath.rgba(data.accentColor, 0.92 * ph.presenceOpacity)}">DECODE · ${Math.round(ph.enterEased * 100).toString().padStart(3, "0")}%</div>${htmlRows}</div>`,
        transitionKey: `preset-decode-${line.index}`,
      };
    }

    case "Wave Typography": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.8, 0.28);
      const amp = (10 + data.beatPulse * 12) * effIntensity;
      const htmlRows = rows
        .map((row, ri) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const wi = indices.get(w)??0;
            const st = wordStyle(ph.isWordActive(w));
            if (useWholeWordEffects) {
              const p = data.clock * 2.8 + wi * 0.85;
              return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:translateY(${(Math.sin(p) * amp * 0.75).toFixed(1)}px) rotate(${(Math.cos(p) * 3.8).toFixed(1)}deg);white-space:nowrap">${escapeHtml(w.text)}</span>`;
            }
            const chars = Array.from(w.text)
              .map((ch, ci) => `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:translateY(${(Math.sin(data.clock * 3.1 + (ri * 7 + wi * 5 + ci) * 0.45) * amp).toFixed(1)}px)">${escapeHtml(ch)}</span>`)
              .join("");
            return `<span style="display:inline-flex;white-space:nowrap">${chars}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.22).toFixed(1)}px;opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          ctx.beginPath();
          for (let s = 0; s <= 64; s++) {
            const u = s / 64;
            const x = w * u;
            const y = h * 0.72 + Math.sin(u * Math.PI * 3 + data.clock * 2.8) * 10 * ph.presenceOpacity;
            if (s === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.strokeStyle = AnimationMath.rgba(data.accentColor, 0.42 * ph.presenceOpacity);
          ctx.lineWidth = 1.5;
          ctx.stroke();
        },
        transitionKey: `preset-wave-${line.index}`,
      };
    }

    case "Radial Burst": {
      const { fitted, rows, gap } = makeRows(baseFs * 0.96, 0.78, 0.26);
      const pulse = 0.75 + 0.25 * ph.enterEased + data.beatPulse * 0.18;
      const htmlRows = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};text-shadow:${st.shadow};white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="transform:scale(${(0.76 + 0.24 * ph.enterBack).toFixed(3)});opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>`,
        drawCanvas(ctx, w, h) {
          const cx = w / 2;
          const cy = h / 2;
          const inR = Math.min(w, h) * 0.14 * pulse;
          const outR = Math.min(w, h) * 0.48 * pulse;
          for (let i = 0; i < 20; i++) {
            const a = (i / 20) * Math.PI * 2 + data.clock * 0.18;
            ctx.strokeStyle = AnimationMath.rgba(data.accentColor, (i % 2 === 0 ? 0.36 : 0.18) * ph.presenceOpacity);
            ctx.lineWidth = i % 2 === 0 ? 2 : 1;
            ctx.beginPath();
            ctx.moveTo(cx + Math.cos(a) * inR, cy + Math.sin(a) * inR);
            ctx.lineTo(cx + Math.cos(a) * outR, cy + Math.sin(a) * outR);
            ctx.stroke();
          }
        },
        transitionKey: `preset-burst-${line.index}`,
      };
    }

    case "Typewriter Reveal": {
      const fs = fitFontSize(baseFs * 0.88, line.words, data.size.width * 0.78, data.size.height * 0.5);
      const cursorOn = Math.floor(data.clock * 2.5) % 2 === 0;
      let revealed = line.text;
      if (!data.isPlain && ph.enterLinear < 0.99) {
        if (isComplex) revealed = line.words.slice(0, Math.max(1, Math.ceil(line.words.length * ph.enterLinear))).map((w) => w.text).join(" ");
        else revealed = Array.from(line.text).slice(0, Math.max(1, Math.ceil(Array.from(line.text).length * ph.enterLinear))).join("");
      }
      const st = wordStyle(true);
      return {
        html: `<div style="max-width:80%;display:flex;align-items:center;justify-content:center;gap:5px;opacity:${ph.presenceOpacity.toFixed(3)}">
          <span style="font-family:${monoFont};font-size:${fs.toFixed(1)}px;font-weight:600;${st.style};text-align:center;line-height:${TeluguTypography.lineHeight(line.text)}">${escapeHtml(revealed)}</span>
          <span style="width:${Math.max(4, fs * 0.14).toFixed(1)}px;height:${(fs * 1.05).toFixed(1)}px;background:${data.accentColor};opacity:${cursorOn ? 0.92 : 0.15};flex-shrink:0"></span>
        </div>`,
        transitionKey: `preset-type-${line.index}`,
      };
    }

    case "Letter Squeeze": {
      const { fitted, rows } = makeRows(baseFs * 0.9, 0.78, 0.24);
      const tracking = isComplex ? 0 : (1 - ph.enterEased) * 32 + ph.exitEased * 32 + data.beatPulse * 6 + 2.5;
      const gap = isComplex ? fitted * 0.26 : fitted * (0.24 + (1 - ph.enterEased) * 0.35);
      const sx = isComplex ? 1.18 - 0.18 * ph.enterEased + ph.exitEased * 0.22 : 1;
      const htmlRows = rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row
          .map((w) => {
            const st = wordStyle(ph.isWordActive(w));
            return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;letter-spacing:${tracking.toFixed(1)}px;${st.style};text-shadow:${st.shadow};transform:scaleX(${sx.toFixed(3)});white-space:nowrap">${escapeHtml(w.text)}</span>`;
          })
          .join("")}</div>`)
        .join("");
      return {
        html: `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.22).toFixed(1)}px;opacity:${ph.presenceOpacity.toFixed(3)}">${htmlRows}</div>`,
        transitionKey: `preset-squeeze-${line.index}`,
      };
    }

    default: {
      // Echo Trail
      const { fitted, rows, gap } = makeRows(baseFs * 0.94, 0.78, 0.24);
      const rig = computeCameraRig(camMode, data.clock, ph.rawProgress, ph.enterEased, ph.exitEased, 1, energy, line.index + 7);
      const echoes = (line.words.length>30?[3,1]:[4,3,2,1])
        .map((step) => {
          const wave = Math.sin(data.clock * 2.2 - step * 0.45) * 14 * effIntensity;
          const color = AnimationMath.rgba(step % 2 === 0 ? data.accentColor : data.secondaryColor, 0.28 / step);
          return `<div style="grid-area:1/1;transform:translate(${(-step * 10 + wave * 0.35).toFixed(1)}px, ${(-step * 6).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)};pointer-events:none">${rows
            .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row.map((w) => `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;color:${color};white-space:nowrap">${escapeHtml(w.text)}</span>`).join("")}</div>`)
            .join("")}</div>`;
        })
        .join("");
      const hero = `<div style="grid-area:1/1;transform:${rig.cssTransform} translateX(${((1 - ph.enterEased) * 24 - ph.exitEased * 20).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)}">${rows
        .map((row) => `<div style="display:flex;justify-content:center;gap:${gap.toFixed(1)}px">${row.map((w) => {
          const st = wordStyle(ph.isWordActive(w));
          return `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};text-shadow:${st.shadow};white-space:nowrap">${escapeHtml(w.text)}</span>`;
        }).join("")}</div>`)
        .join("")}</div>`;
      return {
        html: `<div style="display:grid;place-items:center">${echoes}${hero}</div>`,
        transitionKey: `preset-echo-${line.index}`,
      };
    }
  }
}
