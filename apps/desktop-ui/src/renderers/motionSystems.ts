// Faithful port of all 30 MotionSystemID renderers from MotionGraphicsSystems.swift.
// Reuses the 10 WebGL2 GLSL ES 3.00 GPU shaders via shaderModeForMotionSystem().

import { shaderModeForMotionSystem } from "../shaders/metalShaders";
import {
  AnimationMath,
  computeCameraRig,
  fitFontSize,
  materialTextCss,
  measuredRows,
  MotionEasing,
  MotionPhaseTimeline,
  resolveArtDirectionPalette,
  TeluguTypography,
} from "./math";
import { drawMotionParticles } from "./particles";
import { escapeHtml, type RenderStageData, type StyleRenderResult } from "./types";

export const ALL_MOTION_SYSTEM_IDS = [
  "Liquid Typography",
  "Elastic Typography",
  "Typography Morph",
  "3D Perspective Typography",
  "Wave Typography",
  "Cinematic Reveal",
  "Shutter Typography",
  "Depth Explosion",
  "Volumetric Light Sweep",
  "Film Grain Typography",
  "Shatter Typography",
  "Digital Glitch",
  "Particle Dissolve",
  "Pixel Sorting",
  "Typography Explosion",
  "Particle Constellation",
  "Fluid Simulation",
  "Procedural Geometry Tunnel",
  "Recursive Typography",
  "3D Waveform Architecture",
  "Swiss Grid Typography",
  "Brutalist Typography",
  "Split-Screen Typography",
  "Typography Collage",
  "Newspaper Motion",
  "Anamorphic Typography",
  "Slit-Scan Typography",
  "Holographic Typography",
  "Infinite Typography",
  "Liquid Chrome",
] as const;

function defaultMaterialForSystem(systemId: string): string {
  switch (systemId) {
    case "Liquid Chrome": return "Chrome";
    case "Holographic Typography": return "Holographic";
    case "Liquid Typography": return "Liquid Glass";
    case "Digital Glitch":
    case "Slit-Scan Typography": return "Neon";
    case "Volumetric Light Sweep":
    case "Anamorphic Typography": return "Emissive";
    case "Shatter Typography":
    case "Fluid Simulation": return "Iridescent";
    case "Swiss Grid Typography":
    case "Newspaper Motion":
    case "Brutalist Typography": return "Matte";
    case "Shutter Typography":
    case "3D Waveform Architecture": return "Metallic";
    case "Cinematic Reveal":
    case "Film Grain Typography": return "Frosted Glass";
    default: return "Auto";
  }
}

export function renderMotionSystemScene(systemId: string, data: RenderStageData): StyleRenderResult {
  const line = data.currentLine ?? data.lines[0];
  if (!line) return { html: "", transitionKey: `ms-${systemId}-empty` };

  const speed = Math.max(0.25, data.settings.motionSpeed ?? 1.0);
  const depth = Math.max(0.2, data.settings.motionDepth ?? 1.0);
  const complexity = Math.max(0.2, data.settings.motionComplexity ?? 1.0);
  const particleDensity = Math.max(0.2, data.settings.motionParticleDensity ?? 1.0);
  const effClock = data.clock * speed;
  const beatBoost = data.audio.isLiveSignal ? 1 + data.audio.beatIntensity * 0.42 : 1;
  const effIntensity = MotionEasing.clamp((data.settings.presetIntensity ?? 1.0) * (data.motionDirectorIntensity ?? 1) * beatBoost, 0.25, 2.0);
  const isHigh = data.meta.section === "Chorus" || data.meta.section === "Pre-Chorus";

  const bass = data.audio.isLiveSignal && !data.audio.isSilent ? data.audio.bass : isHigh ? 0.4 + 0.22 * Math.abs(Math.sin(effClock * 2)) : 0.16 + 0.08 * Math.abs(Math.sin(effClock * 1.1));
  const mid = data.audio.isLiveSignal && !data.audio.isSilent ? data.audio.mid : 0.24 + 0.18 * Math.abs(Math.cos(effClock * 1.35));
  const beat = data.audio.isLiveSignal && !data.audio.isSilent ? data.audio.beatIntensity : isHigh ? Math.pow(Math.abs(Math.sin(effClock * 2.1)), 6) * 0.45 : 0;
  const particleBudget = Math.round(MotionEasing.clamp(42 * particleDensity * (0.65 + complexity * 0.45), 14, 140));

  const pal = resolveArtDirectionPalette(data.settings.artDirectionProfile, {
    bg: data.backgroundColor,
    primary: data.textColor,
    accent: data.accentColor,
    secondary: data.secondaryColor,
  });

  const userMat = data.settings.motionMaterial ?? "Auto";
  const material = userMat === "Auto" ? defaultMaterialForSystem(systemId) : userMat;
  const camMode = data.settings.motionCameraMode ?? "Auto";
  const ph = new MotionPhaseTimeline(data.position, line.start, line.end, 0.5 / speed, 0.34 / speed, data.isPlain);
  const isComplex = TeluguTypography.needsClusterSafeAnimation(line.text);
  const baseFs = Math.max(20, Math.min(data.size.width * (data.fullscreen ? 0.076 : 0.068), data.fullscreen ? 112 : 54)) * (Number.isFinite(data.textScale)?MotionEasing.clamp(data.textScale,.2,4):1);
  const font = TeluguTypography.fontFamily(data.fontName, line.text);
  const serifFont = TeluguTypography.fontFamily("New York", line.text);
  const monoFont = TeluguTypography.monoFamily(line.text);
  const shaderModeId = shaderModeForMotionSystem(systemId);

  const compAnchor = (() => {
    switch (data.settings.compositionMode) {
      case "Spatial": return { x: Math.sin(effClock * 0.24 + line.index) * 18 * depth, y: Math.cos(effClock * 0.19 + line.index) * 14 * depth };
      case "Editorial": return { x: -data.size.width * 0.032, y: line.index % 2 === 0 ? -data.size.height * 0.025 : data.size.height * 0.025 };
      case "Atmospheric": return { x: (AnimationMath.seeded(line.index + 3, 1) - 0.5) * 32, y: (AnimationMath.seeded(line.index + 3, 2) - 0.5) * 22 };
      case "Experimental": return { x: (AnimationMath.seeded(line.index + 11, 3) - 0.5) * 48, y: (AnimationMath.seeded(line.index + 11, 4) - 0.5) * 32 };
      default: return { x: 0, y: 0 };
    }
  })();

  const mkRows = (fs: number, maxW = 0.78, wFactor = isComplex ? 0.9 : 0.56) => {
    const fitted = fitFontSize(fs, line.words, data.size.width * maxW, data.size.height * 0.54, wFactor);
    const rows = measuredRows(line.words, data.size.width * maxW, fitted, wFactor);
    return { fitted, rows };
  };

  const activeCss=materialTextCss(material,pal.primary,pal.accent,pal.secondary,effClock,true);
  const idleCss=materialTextCss(material,pal.primary,pal.accent,pal.secondary,effClock,false);
  const wordCss=(active:boolean)=>active?activeCss:idleCss;
  const wrap = (inner: string, transform = "") =>
    `<div style="max-width:92%;transform:translate(${compAnchor.x.toFixed(1)}px, ${compAnchor.y.toFixed(1)}px) ${transform}">${inner}</div>`;

  const stdRowsHtml = (fitted: number, rows: typeof line.words[], useFont = font, weight = 900, gap = 0.24, tracking = 0) =>
    `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.16).toFixed(1)}px">${rows
      .map((row) => `<div style="display:flex;justify-content:center;gap:${(fitted * gap).toFixed(1)}px">${row
        .map((w) => {
          const st = wordCss(ph.isWordActive(w));
          return `<span style="font-family:${useFont};font-size:${fitted.toFixed(1)}px;font-weight:${weight};letter-spacing:${TeluguTypography.safeTracking(tracking, line.text)}px;${st.style};text-shadow:${st.shadow};white-space:nowrap">${escapeHtml(w.text)}</span>`;
        })
        .join("")}</div>`)
      .join("")}</div>`;

  const rigFor = (defMode: string) =>
    computeCameraRig(camMode === "Auto" ? defMode : camMode, effClock, ph.rawProgress, ph.enterEased, ph.exitEased, depth, bass * 0.6 + mid * 0.4, line.index + 3);

  let result: StyleRenderResult;

  switch (systemId) {
    case "Liquid Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.96);
      const rig = rigFor("Slow Drift");
      const swell = 0.04 + 0.055 * mid * effIntensity;
      const body = rows.map((row, ri) => `<div style="display:flex;justify-content:center;gap:${(fitted * (0.28 + Math.sin(effClock * 0.9 + ri * 1.3) * 0.05)).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const we = MotionEasing.easeOutQuart(ph.staggerEnter(wi, line.words.length, 0.48, 0.36));
        const wx = MotionEasing.easeInCubic(ph.staggerExit(wi, line.words.length));
        const wave = Math.sin(effClock * 1.7 + wi * 0.9);
        const sx = 1 + wave * swell;
        const sy = 1 / Math.max(0.84, sx);
        const st = wordCss(ph.isWordActive(w));
        return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:${ph.isWordActive(w) ? 800 : 600};${st.style};text-shadow:${st.shadow};transform:translateY(${((1 - we) * 26 + wave * 6 * effIntensity - wx * 18).toFixed(1)}px) scale(${(sx * (0.94 + 0.06 * we)).toFixed(3)}, ${(sy * (0.86 + 0.14 * we) * (1 - 0.12 * wx)).toFixed(3)});filter:blur(${((1 - we) * 5 + wx * 6).toFixed(1)}px);opacity:${(we * (1 - wx)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.18).toFixed(1)}px">${body}</div>`, rig.cssTransform),
        drawCanvas(ctx, w, h) {
          const cx = w * 0.5; const cy = h * 0.5;
          const baseR = Math.min(w, h) * 0.2 * (0.65 + 0.35 * ph.enterEased + ph.exitEased * 0.25);
          for (let layer = 0; layer < 4; layer++) {
            const r = baseR * (0.85 + layer * 0.3 + bass * 0.14);
            ctx.beginPath();
            for (let s = 0; s <= 72; s++) {
              const a = (s / 72) * Math.PI * 2;
              const wob = 1 + (Math.sin(a * 3 + effClock * (0.7 + layer * 0.18)) * 0.16 + Math.cos(a * 5 - effClock * 0.45 + layer) * 0.07) * (0.7 + mid * 0.6);
              const px = cx + Math.cos(a) * r * wob * 1.48;
              const py = cy + Math.sin(a) * r * wob * 0.76;
              if (s === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
            }
            ctx.closePath();
            ctx.strokeStyle = AnimationMath.rgba(layer % 2 === 0 ? pal.accent : pal.primary, (0.36 - layer * 0.06) * ph.presenceOpacity);
            ctx.lineWidth = layer === 0 ? 1.5 : 0.9;
            ctx.stroke();
          }
          drawMotionParticles(ctx, w, h, { clock: effClock * 0.6, lineIndex: line.index, progress: ph.rawProgress, exitProgress: ph.exitEased, accent: pal.accent, primary: pal.primary, count: Math.max(14, Math.floor(particleBudget / 2)), energy: mid, behavior: "turbulence", opacity: 0.4 * ph.presenceOpacity });
        },
        transitionKey: `ms-liquid-${line.index}`,
      };
      break;
    }

    case "Elastic Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.96, 0.8);
      const rig = rigFor("Locked");
      const body = rows.map((row, ri) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.28).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const age = Math.max(0, ph.position - (line.start + wi * 0.055));
        const sp = data.isPlain ? 1 : MotionEasing.springSettle(age, 17.5, 0.19);
        const stretchY = 1 + (1 - sp) * 0.42 + (ph.isWordActive(w) ? 0.1 * effIntensity : 0);
        const squashX = 1 / Math.max(0.72, stretchY);
        const st = wordCss(ph.isWordActive(w));
        return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};text-shadow:${st.shadow};transform-origin:bottom center;transform:translateY(${((1 - sp) * -42 * (ri % 2 === 0 ? 1 : -1)).toFixed(1)}px) scale(${squashX.toFixed(3)}, ${stretchY.toFixed(3)});opacity:${(MotionEasing.clamp01(sp * 1.4) * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.2).toFixed(1)}px">${body}</div>`, rig.cssTransform),
        drawCanvas(ctx, w, h) {
          const baseY = h * 0.78;
          const sag = Math.sin(effClock * 3.8) * 16 * (1 - ph.enterEased * 0.72) * effIntensity;
          ctx.strokeStyle = AnimationMath.rgba(pal.accent, 0.42 * ph.presenceOpacity);
          ctx.lineWidth = 1.5;
          ctx.beginPath(); ctx.moveTo(w * 0.08, baseY); ctx.quadraticCurveTo(w * 0.5, baseY + sag, w * 0.92, baseY); ctx.stroke();
        },
        transitionKey: `ms-elastic-${line.index}`,
      };
      break;
    }

    case "Typography Morph": {
      const { fitted, rows } = mkRows(baseFs * 0.94);
      const rig = rigFor("Slow Drift");
      const body = rows.map((row, ri) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.28).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const we = MotionEasing.easeOutQuart(ph.staggerEnter(wi, line.words.length, 0.45, 0.34));
        const active = ph.isWordActive(w);
        const useSerif = active || (wi + ri) % 2 === 0;
        const st = wordCss(active);
        return `<span style="display:inline-block;font-family:${useSerif ? serifFont : font};font-size:${fitted.toFixed(1)}px;font-weight:${active ? 700 : useSerif ? 400 : 300};${st.style};text-shadow:${st.shadow};transform:scale(${(0.84 + 0.16 * we + (active ? 0.05 : 0)).toFixed(3)}) perspective(700px) rotateX(${((1 - we) * 32).toFixed(1)}deg);opacity:${(we * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.22).toFixed(1)}px">${body}</div>`, rig.cssTransform),
        drawCanvas(ctx, w, h) {
          const cx = w * 0.5; const cy = h * 0.5;
          const sides = 3 + 3 * (0.5 + 0.5 * Math.sin(effClock * 0.65));
          const morphR = Math.min(w, h) * 0.32 * (0.75 + 0.25 * ph.presenceOpacity);
          for (let ring = 0; ring < 3; ring++) {
            const r = morphR * (0.72 + ring * 0.26);
            ctx.beginPath();
            for (let i = 0; i <= 60; i++) {
              const t = (i / 60) * Math.PI * 2;
              const mod = 1 + 0.14 * Math.cos(t * sides + effClock * 0.55 + ring * 0.8);
              const px = cx + Math.cos(t) * r * mod * 1.25;
              const py = cy + Math.sin(t) * r * mod;
              if (i === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
            }
            ctx.closePath();
            ctx.strokeStyle = AnimationMath.rgba(ring === 0 ? pal.accent : pal.secondary, (0.36 - ring * 0.08) * ph.presenceOpacity);
            ctx.lineWidth = ring === 0 ? 1.5 : 0.9;
            ctx.stroke();
          }
        },
        transitionKey: `ms-morph-${line.index}`,
      };
      break;
    }

    case "3D Perspective Typography": {
      const { fitted, rows } = mkRows(baseFs);
      const rig = rigFor("3D Orbit");
      const yaw = rig.yaw + (1 - ph.enterEased) * 26 - ph.exitEased * 22;
      const pitch = rig.pitch + (1 - ph.enterEased) * -18 + ph.exitEased * 14;
      const planes = [3, 2, 1].map((z) =>
        `<div style="grid-area:1/1;transform:translate(${(yaw * z * 1.15).toFixed(1)}px, ${(z * 18 * depth + pitch * z * 0.8).toFixed(1)}px) perspective(600px) rotateY(${yaw.toFixed(1)}deg) rotateX(${pitch.toFixed(1)}deg) scale(${(1 - z * 0.08).toFixed(3)});opacity:${(ph.presenceOpacity * (1 - z * 0.18)).toFixed(3)};pointer-events:none">${rows.map((r) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.24).toFixed(1)}px">${r.map((w) => `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;color:${AnimationMath.rgba(pal.accent, 0.16 / z)};white-space:nowrap">${escapeHtml(w.text)}</span>`).join("")}</div>`).join("")}</div>`,
      ).join("");
      result = {
        html: wrap(`<div style="display:grid;place-items:center">${planes}<div style="grid-area:1/1;transform:perspective(600px) rotateY(${yaw.toFixed(1)}deg) rotateX(${pitch.toFixed(1)}deg) scale(${(0.82 + 0.18 * ph.enterEased + ph.exitEased * 0.22).toFixed(3)});opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows)}</div></div>`),
        drawCanvas(ctx, w, h) {
          const vpX = w * 0.5 + rig.panX * 1.4;
          const vpY = h * 0.36;
          ctx.strokeStyle = AnimationMath.rgba(pal.accent, 0.14 * ph.presenceOpacity);
          ctx.lineWidth = 0.9;
          for (let i = -6; i <= 6; i++) {
            ctx.beginPath(); ctx.moveTo(vpX, vpY); ctx.lineTo(w * 0.5 + i * w * 0.18, h); ctx.stroke();
          }
          for (let row = 0; row < 7; row++) {
            const t = Math.pow((row + 1) / 7, 1.9);
            const y = vpY + (h - vpY) * t;
            ctx.strokeStyle = AnimationMath.rgba(pal.secondary, 0.13 * t * ph.presenceOpacity);
            ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(w, y); ctx.stroke();
          }
        },
        transitionKey: `ms-3d-${line.index}`,
      };
      break;
    }

    case "Wave Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.94, 0.8);
      const rig = rigFor("Slow Drift");
      const amp = (10 + 18 * mid) * effIntensity;
      const body = rows.map((row, ri) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.28).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const st = wordCss(ph.isWordActive(w));
        if (isComplex) {
          const p = effClock * 2.4 + wi * 0.85 + ri * 0.5;
          return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:translateY(${(Math.sin(p) * amp * 0.72).toFixed(1)}px) rotate(${(Math.cos(p) * 3.8).toFixed(1)}deg);white-space:nowrap">${escapeHtml(w.text)}</span>`;
        }
        return `<span style="display:inline-flex">${Array.from(w.text).map((ch, ci) => {
          const p = effClock * 2.8 + (wi * 5 + ci) * 0.42;
          return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:translateY(${(Math.sin(p) * amp).toFixed(1)}px) rotate(${(Math.cos(p) * 7.5).toFixed(1)}deg)">${escapeHtml(ch)}</span>`;
        }).join("")}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.22).toFixed(1)}px;opacity:${ph.presenceOpacity.toFixed(3)}">${body}</div>`, rig.cssTransform),
        drawCanvas(ctx, w, h) {
          for (let band = 0; band < 4; band++) {
            ctx.beginPath();
            const baseY = h * (0.28 + band * 0.15);
            for (let s = 0; s <= 80; s++) {
              const u = s / 80;
              const y = baseY + Math.sin(u * Math.PI * (2.2 + band * 0.55) + effClock * (1.6 + band * 0.35) + band) * (12 + 10 * bass) * ph.presenceOpacity;
              if (s === 0) ctx.moveTo(u * w, y); else ctx.lineTo(u * w, y);
            }
            ctx.strokeStyle = AnimationMath.rgba(band % 2 === 0 ? pal.accent : pal.secondary, (0.28 - band * 0.04) * ph.presenceOpacity);
            ctx.lineWidth = band === 0 ? 1.5 : 0.9;
            ctx.stroke();
          }
        },
        transitionKey: `ms-wave-${line.index}`,
      };
      break;
    }

    case "Cinematic Reveal": {
      const { fitted, rows } = mkRows(baseFs * 0.9);
      const rig = rigFor("Dolly In");
      const maskP = MotionEasing.easeOutExpo(ph.enterLinear) * (1 - ph.exitEased);
      const barPct = ((0.085 + (1 - ph.enterEased) * 0.09 + ph.exitEased * 0.14) * 100).toFixed(2);
      result = {
        html: `<div style="position:relative;width:100%;height:100%;display:grid;place-items:center">
          <div style="position:absolute;top:0;left:0;right:0;height:${barPct}%;background:rgba(0,0,0,0.76)"></div>
          <div style="position:absolute;bottom:0;left:0;right:0;height:${barPct}%;background:rgba(0,0,0,0.76)"></div>
          <div style="clip-path:inset(0 ${((1 - Math.max(0.01, maskP)) * 50).toFixed(2)}% 0 ${((1 - Math.max(0.01, maskP)) * 50).toFixed(2)}%);display:flex;flex-direction:column;align-items:center;gap:${(fitted * 0.18).toFixed(1)}px;transform:${rig.cssTransform} scale(${(1.06 - 0.06 * ph.enterEased + ph.exitEased * 0.08).toFixed(3)})">
            <div style="font-family:${monoFont};font-size:${Math.max(9, fitted * 0.16).toFixed(1)}px;font-weight:600;letter-spacing:4.5px;color:${AnimationMath.rgba(pal.accent, 0.85 * ph.presenceOpacity)}">${escapeHtml(data.meta.section.toUpperCase())}</div>
            ${stdRowsHtml(fitted, rows, serifFont, 600, 0.26, 1.8)}
            <div style="width:${Math.max(36, data.size.width * 0.18 * maskP).toFixed(0)}px;height:1.2px;background:${AnimationMath.rgba(pal.accent, 0.65 * ph.presenceOpacity)}"></div>
          </div>
        </div>`,
        transitionKey: `ms-cine-${line.index}`,
      };
      break;
    }

    case "Shutter Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.96);
      const open = MotionEasing.easeOutCubic(ph.enterLinear) * (1 - MotionEasing.easeInCubic(ph.exitLinear));
      const slices = [0, 1, 2, 3, 4, 5].map((i) => {
        const dir = i % 2 === 0 ? -1 : 1;
        return `<div style="flex:1;background:${AnimationMath.rgba(pal.bg, 0.94)};transform:translateX(${(dir * open * 98).toFixed(1)}%);border-${i % 2 === 0 ? "right" : "left"}:2.5px solid ${AnimationMath.rgba(pal.accent, 0.65 * (1 - open * 0.7))}"></div>`;
      }).join("");
      result = {
        html: `<div style="position:relative;width:100%;height:100%;display:grid;place-items:center;overflow:hidden">
          <div style="transform:scale(${(1 + (1 - open) * 0.08).toFixed(3)})">${stdRowsHtml(fitted, rows, font, 900, 0.24, 1.2)}</div>
          <div style="position:absolute;inset:0;display:flex;flex-direction:column;pointer-events:none">${slices}</div>
        </div>`,
        transitionKey: `ms-shutter-${line.index}`,
      };
      break;
    }

    case "Depth Explosion": {
      const { fitted, rows } = mkRows(baseFs * 0.98);
      const burst = 0.08 + ph.rawProgress * 0.22 + ph.exitEased * 1.1 + beat * 0.16;
      const echoes = [4, 3, 2, 1].map((l) => `<div style="grid-area:1/1;transform:scale(${(1 + l * 0.14 * burst * depth).toFixed(3)});filter:blur(${(l * 1.8 * burst).toFixed(1)}px);opacity:${((0.34 - l * 0.065) * ph.presenceOpacity).toFixed(3)};pointer-events:none">${rows.map((r) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.26).toFixed(1)}px">${r.map((w) => `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;color:${l % 2 === 0 ? pal.accent : pal.primary};white-space:nowrap">${escapeHtml(w.text)}</span>`).join("")}</div>`).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:grid;place-items:center">${echoes}<div style="grid-area:1/1;transform:scale(${(0.76 + 0.24 * ph.enterBack + ph.exitEased * 0.34).toFixed(3)});opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows)}</div></div>`),
        drawCanvas(ctx, w, h) {
          drawMotionParticles(ctx, w, h, { clock: effClock, lineIndex: line.index, progress: ph.rawProgress, exitProgress: ph.exitEased, accent: pal.accent, primary: pal.primary, count: particleBudget, energy: bass + 0.35, behavior: "repulsion", opacity: 0.68 * ph.presenceOpacity });
        },
        transitionKey: `ms-depth-exp-${line.index}`,
      };
      break;
    }

    case "Volumetric Light Sweep": {
      const { fitted, rows } = mkRows(baseFs * 0.96, 0.8);
      const beamX = -0.2 + AnimationMath.msFmod(effClock * 0.28 + ph.rawProgress * 0.4, 1.4);
      const body = rows.map((row) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.26).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const norm = line.words.length <= 1 ? 0.5 : wi / (line.words.length - 1);
        const lit = Math.max(0, 1 - Math.abs(norm - beamX) * 2.6);
        return `<span style="font-family:${serifFont};font-size:${fitted.toFixed(1)}px;font-weight:700;letter-spacing:${TeluguTypography.safeTracking(1.6, line.text)}px;color:${lit > 0.35 || ph.isWordActive(w) ? "#fff" : AnimationMath.rgba(pal.primary, 0.72)};text-shadow:0 4px ${(10 + lit * 18).toFixed(0)}px ${AnimationMath.rgba(pal.accent, 0.28 + lit * 0.45)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.16).toFixed(1)}px;opacity:${ph.presenceOpacity.toFixed(3)}">${body}</div>`),
        drawCanvas(ctx, w, h) {
          const sx = w * (-0.35 + AnimationMath.msFmod(effClock * 0.26, 1.7));
          ctx.beginPath(); ctx.moveTo(sx, -h * 0.08); ctx.lineTo(sx + w * 0.42, h * 1.1); ctx.lineTo(sx - w * 0.18, h * 1.1); ctx.closePath();
          const g = ctx.createLinearGradient(sx, 0, sx + w * 0.12, h);
          g.addColorStop(0, "rgba(255,255,255,0.22)"); g.addColorStop(0.5, AnimationMath.rgba(pal.accent, 0.14)); g.addColorStop(1, "rgba(0,0,0,0)");
          ctx.fillStyle = g; ctx.fill();
        },
        transitionKey: `ms-vol-${line.index}`,
      };
      break;
    }

    case "Film Grain Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.88, 0.72);
      const rig = rigFor("Handheld");
      const flicker = 0.94 + 0.06 * Math.sin(effClock * 23);
      const recSecs = Math.max(0, Math.floor(data.position));
      result = {
        html: `<div style="position:relative;width:88%;height:82%;border:1px solid ${AnimationMath.rgba(pal.primary, 0.22)};border-radius:4px;display:grid;place-items:center;padding:24px;opacity:${(ph.presenceOpacity * flicker).toFixed(3)}">
          <div style="position:absolute;top:12px;right:16px;font-family:${monoFont};font-size:9px;letter-spacing:2px;color:${pal.accent}">REC 00:${Math.floor(recSecs / 60).toString().padStart(2, "0")}:${(recSecs % 60).toString().padStart(2, "0")}</div>
          <div style="position:absolute;bottom:12px;left:16px;font-family:${monoFont};font-size:8.5px;letter-spacing:2.2px;color:${pal.secondary}">35MM · 24FPS · AFTERGLOW</div>
          <div style="transform:${rig.cssTransform}">${stdRowsHtml(fitted, rows, serifFont, 500, 0.26, 1.0)}</div>
        </div>`,
        transitionKey: `ms-film-${line.index}`,
      };
      break;
    }

    case "Shatter Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.96);
      const scatter = Math.max(0, (1 - ph.enterEased) * 0.85 + ph.exitEased * 1.45 + beat * 0.14);
      const body = rows.map((row) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.34).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const sx = (AnimationMath.seeded(line.index * 19 + wi, 1) - 0.5) * 68 * scatter;
        const sy = (AnimationMath.seeded(line.index * 19 + wi, 2) - 0.5) * 86 * scatter;
        const rot = (AnimationMath.seeded(line.index * 19 + wi, 3) - 0.5) * 24 * scatter;
        const st = wordCss(ph.isWordActive(w));
        return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};text-shadow:${st.shadow};transform:translate(${sx.toFixed(1)}px, ${sy.toFixed(1)}px) rotate(${rot.toFixed(1)}deg);white-space:nowrap">${escapeHtml(w.text)}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.18).toFixed(1)}px;opacity:${ph.presenceOpacity.toFixed(3)}">${body}</div>`),
        drawCanvas(ctx, w, h) {
          const cx = w * 0.5; const cy = h * 0.5;
          for (let i = 0; i < 22; i++) {
            const s1 = AnimationMath.seeded(line.index * 31 + i, 1);
            const s2 = AnimationMath.seeded(line.index * 31 + i, 2);
            const s3 = AnimationMath.seeded(line.index * 31 + i, 3);
            const ang = s1 * Math.PI * 2;
            const dist = (0.14 + 0.38 * s2) * Math.min(w, h) * (0.65 + scatter * 0.95);
            const ox = cx + Math.cos(ang) * dist * 1.4;
            const oy = cy + Math.sin(ang) * dist * 0.85;
            const sz = 10 + s3 * 22;
            const rot = ang + scatter * (s1 - 0.5) * 4.5 + effClock * (s2 - 0.5) * 0.4;
            ctx.beginPath();
            ctx.moveTo(ox + Math.cos(rot) * sz, oy + Math.sin(rot) * sz);
            ctx.lineTo(ox + Math.cos(rot + 2.2) * sz * 0.75, oy + Math.sin(rot + 2.2) * sz * 0.75);
            ctx.lineTo(ox + Math.cos(rot + 4.3) * sz * 0.9, oy + Math.sin(rot + 4.3) * sz * 0.9);
            ctx.closePath();
            ctx.fillStyle = AnimationMath.rgba(i % 3 === 0 ? pal.accent : pal.primary, 0.08 + 0.1 * scatter);
            ctx.fill();
            ctx.strokeStyle = AnimationMath.rgba("#ffffff", 0.25 * ph.presenceOpacity);
            ctx.lineWidth = 0.9;
            ctx.stroke();
          }
        },
        transitionKey: `ms-shatter-${line.index}`,
      };
      break;
    }

    case "Digital Glitch": {
      const { fitted, rows } = mkRows(baseFs * 0.96);
      const step = Math.floor(effClock * 12);
      const burst = AnimationMath.seeded(step + line.index * 17, 1) > 0.58 || ph.enterLinear < 0.35 || ph.exitLinear > 0.65;
      const split = (burst ? 6.5 : 1.8) * effIntensity;
      const ghost = (color: string, dx: number) => `<div style="grid-area:1/1;transform:translateX(${dx.toFixed(1)}px);opacity:0.7;pointer-events:none">${rows.map((r) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.24).toFixed(1)}px">${r.map((w) => `<span style="font-family:${monoFont};font-size:${(fitted * 0.92).toFixed(1)}px;font-weight:900;color:${color};white-space:nowrap">${escapeHtml(w.text)}</span>`).join("")}</div>`).join("")}</div>`;
      result = {
        html: wrap(`<div style="display:grid;place-items:center;opacity:${ph.presenceOpacity.toFixed(3)}">${ghost("rgb(250,56,77)", -split)}${ghost("rgb(41,224,250)", split)}<div style="grid-area:1/1">${stdRowsHtml(fitted * 0.92, rows, monoFont, 900, 0.24)}</div></div>`),
        drawCanvas(ctx, w, h) {
          for (let i = 0; i < 18; i++) {
            if (AnimationMath.seeded(step + i * 7, 2) > 0.72) {
              const bw = w * (0.18 + 0.36 * AnimationMath.seeded(step + i, 3));
              const bx = w * AnimationMath.seeded(step + i, 4) * 0.65;
              ctx.fillStyle = AnimationMath.rgba(pal.accent, 0.26 * ph.presenceOpacity);
              ctx.fillRect(bx, (h * i) / 18, bw, 2);
            }
          }
        },
        transitionKey: `ms-glitch-${line.index}`,
      };
      break;
    }

    case "Particle Dissolve": {
      const { fitted, rows } = mkRows(baseFs * 0.94);
      const dissolveAmt = Math.max(1 - ph.enterEased, ph.exitEased);
      const body = rows.map((row) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.26).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const we = MotionEasing.easeOutQuart(ph.staggerEnter(wi, line.words.length, 0.5, 0.36));
        const wx = MotionEasing.easeInCubic(ph.staggerExit(wi, line.words.length, 0.28));
        const st = wordCss(ph.isWordActive(w));
        return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:700;${st.style};text-shadow:${st.shadow};transform:translateY(${((1 - we) * 18 - wx * 34).toFixed(1)}px);filter:blur(${((1 - we) * 8 + wx * 10).toFixed(1)}px);opacity:${(we * (1 - wx)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.18).toFixed(1)}px">${body}</div>`),
        drawCanvas(ctx, w, h) {
          drawMotionParticles(ctx, w, h, { clock: effClock, lineIndex: line.index, progress: ph.rawProgress, exitProgress: ph.exitEased, accent: pal.accent, primary: pal.primary, count: Math.max(36, particleBudget), energy: mid + dissolveAmt, behavior: "dissolve", opacity: 0.42 + dissolveAmt * 0.58 });
        },
        transitionKey: `ms-dissolve-${line.index}`,
      };
      break;
    }

    case "Pixel Sorting": {
      const { fitted, rows } = mkRows(baseFs * 0.96);
      result = {
        html: wrap(`<div style="transform:translateY(${((1 - ph.enterEased) * 44 - ph.exitEased * 44).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows)}</div>`),
        drawCanvas(ctx, w, h) {
          const cols = 44;
          const colW = w / cols;
          for (let i = 0; i < cols; i++) {
            const s = AnimationMath.seeded(line.index * 53 + i, 1);
            const wave = 0.45 + 0.55 * Math.abs(Math.sin(effClock * (0.9 + s) + i * 0.25));
            const bh = h * (0.18 + 0.52 * s) * wave * (0.4 + 0.6 * ph.presenceOpacity);
            const by = h * 0.5 - bh * 0.42;
            ctx.fillStyle = AnimationMath.rgba(i % 3 === 0 ? pal.accent : pal.secondary, 0.22 * s * ph.presenceOpacity);
            ctx.fillRect(i * colW, by, Math.max(1, colW - 1.5), bh);
            ctx.fillStyle = AnimationMath.rgba("#ffffff", 0.3 * s * ph.presenceOpacity);
            ctx.fillRect(i * colW, by, Math.max(1, colW - 1.5), 2);
          }
        },
        transitionKey: `ms-pixelsort-${line.index}`,
      };
      break;
    }

    case "Typography Explosion": {
      const { fitted, rows } = mkRows(baseFs * 0.96, 0.8);
      const blast = Math.max(1 - ph.enterEased, ph.exitExpo * 1.4) + beat * 0.14;
      const body = rows.map((row) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.26).toFixed(1)}px">${row.map((w) => {
        const wi = line.words.indexOf(w);
        const st = wordCss(ph.isWordActive(w));
        if (isComplex) {
          const ang = AnimationMath.seeded(line.index * 29 + wi, 1) * Math.PI * 2;
          return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};transform:translate(${(Math.cos(ang) * blast * 90).toFixed(1)}px, ${(Math.sin(ang) * blast * 65).toFixed(1)}px) rotate(${((AnimationMath.seeded(wi, 3) - 0.5) * 32 * blast).toFixed(1)}deg);opacity:${ph.presenceOpacity.toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
        }
        return `<span style="display:inline-flex">${Array.from(w.text).map((ch, ci) => {
          const ang = AnimationMath.seeded(line.index * 47 + wi * 13 + ci, 1) * Math.PI * 2;
          const sp = 42 + 78 * AnimationMath.seeded(wi * 13 + ci, 2);
          return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;${st.style};transform:translate(${(Math.cos(ang) * sp * blast).toFixed(1)}px, ${(Math.sin(ang) * sp * blast * 0.85).toFixed(1)}px) rotate(${((AnimationMath.seeded(ci, 4) - 0.5) * 65 * blast).toFixed(1)}deg)">${escapeHtml(ch)}</span>`;
        }).join("")}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.18).toFixed(1)}px;opacity:${ph.presenceOpacity.toFixed(3)}">${body}</div>`),
        drawCanvas(ctx, w, h) {
          const r = Math.min(w, h) * (0.16 + ph.enterEased * 0.42 + ph.exitEased * 0.25);
          ctx.strokeStyle = AnimationMath.rgba(pal.accent, 0.42 * Math.max(0.1, 1 - ph.rawProgress * 0.7));
          ctx.lineWidth = Math.max(0.8, 3.6 * (1 - ph.enterEased));
          ctx.beginPath(); ctx.arc(w / 2, h / 2, r, 0, Math.PI * 2); ctx.stroke();
          drawMotionParticles(ctx, w, h, { clock: effClock, lineIndex: line.index, progress: ph.rawProgress, exitProgress: ph.exitEased, accent: pal.accent, primary: "#fff", count: Math.max(28, particleBudget), energy: bass + 0.5, behavior: "repulsion", opacity: 0.6 * ph.presenceOpacity });
        },
        transitionKey: `ms-explode-${line.index}`,
      };
      break;
    }

    case "Particle Constellation": {
      const { fitted, rows } = mkRows(baseFs * 0.92);
      const rig = rigFor("3D Orbit");
      result = {
        html: wrap(stdRowsHtml(fitted, rows, font, 600, 0.28, 1.4), rig.cssTransform),
        drawCanvas(ctx, w, h) {
          const count = Math.max(18, Math.min(34, Math.floor(particleBudget / 2)));
          const pts: Array<{ x: number; y: number }> = [];
          for (let i = 0; i < count; i++) {
            const s1 = AnimationMath.seeded(line.index * 41 + i, 1);
            const s2 = AnimationMath.seeded(line.index * 41 + i, 2);
            pts.push({ x: w * (0.08 + 0.84 * s1) + Math.sin(effClock * (0.35 + s2 * 0.3) + i) * 22, y: h * (0.12 + 0.76 * s2) + Math.cos(effClock * (0.28 + s1 * 0.3) + i) * 18 });
          }
          const maxD = Math.min(w, h) * 0.34;
          for (let i = 0; i < pts.length; i++) {
            for (let j = i + 1; j < pts.length; j++) {
              const d = Math.hypot(pts[i].x - pts[j].x, pts[i].y - pts[j].y);
              if (d < maxD) {
                ctx.strokeStyle = AnimationMath.rgba(pal.accent, (1 - d / maxD) * 0.34 * ph.presenceOpacity);
                ctx.lineWidth = 0.85;
                ctx.beginPath(); ctx.moveTo(pts[i].x, pts[i].y); ctx.lineTo(pts[j].x, pts[j].y); ctx.stroke();
              }
            }
            ctx.fillStyle = AnimationMath.rgba(i % 3 === 0 ? "#fff" : pal.accent, 0.72 * ph.presenceOpacity);
            ctx.beginPath(); ctx.arc(pts[i].x, pts[i].y, 2.3, 0, Math.PI * 2); ctx.fill();
          }
        },
        transitionKey: `ms-pconst-${line.index}`,
      };
      break;
    }

    case "Fluid Simulation": {
      const { fitted, rows } = mkRows(baseFs * 0.94);
      const rig = rigFor("Slow Drift");
      result = {
        html: wrap(`<div style="opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows, serifFont, 700, 0.28)}</div>`, rig.cssTransform),
        drawCanvas(ctx, w, h) {
          for (let rb = 0; rb < 5; rb++) {
            const y0 = h * (0.16 + rb * 0.17);
            ctx.beginPath(); ctx.moveTo(-20, y0);
            ctx.bezierCurveTo(w * 0.34, y0 + Math.sin(effClock * 0.55 + rb * 1.4) * 58, w * 0.68, y0 + Math.cos(effClock * 0.48 + rb * 1.1) * -58, w + 20, y0 + Math.sin(effClock * 0.4 + rb) * 28);
            ctx.strokeStyle = AnimationMath.rgba(pal.accent, (0.24 - rb * 0.03) * ph.presenceOpacity);
            ctx.lineWidth = Math.max(2, 12 - rb * 2);
            ctx.stroke();
          }
        },
        transitionKey: `ms-fluid-${line.index}`,
      };
      break;
    }

    case "Procedural Geometry Tunnel": {
      const { fitted, rows } = mkRows(baseFs * 0.96, 0.76);
      const rig = rigFor("Dolly In");
      result = {
        html: wrap(`<div style="transform:scale(${(0.56 + 0.44 * ph.enterEased + ph.exitEased * 0.48).toFixed(3)});opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows)}</div>`, rig.cssTransform),
        transitionKey: `ms-tunnel-${line.index}`,
      };
      break;
    }

    case "Recursive Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.92, 0.76);
      const rig = rigFor("3D Orbit");
      const echoes = [5, 4, 3, 2, 1].map((d) => `<div style="grid-area:1/1;transform:scale(${((1 + d * 0.18 + Math.sin(effClock * 0.9 + d * 0.6) * 0.03) * (0.85 + 0.15 * ph.enterEased)).toFixed(3)}) rotate(${(Math.sin(effClock * 0.38) * d * 1.4).toFixed(2)}deg);opacity:${ph.presenceOpacity.toFixed(3)};pointer-events:none">${rows.map((r) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.24).toFixed(1)}px">${r.map((w) => `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;color:${AnimationMath.rgba(d % 2 === 0 ? pal.accent : pal.primary, 0.24 / (d * 0.75))};white-space:nowrap">${escapeHtml(w.text)}</span>`).join("")}</div>`).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:grid;place-items:center">${echoes}<div style="grid-area:1/1;transform:scale(${(0.84 + 0.16 * ph.enterBack).toFixed(3)});opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows)}</div></div>`, rig.cssTransform),
        transitionKey: `ms-recurse-${line.index}`,
      };
      break;
    }

    case "3D Waveform Architecture": {
      const { fitted, rows } = mkRows(baseFs * 0.92);
      const rig = rigFor("Slow Drift");
      result = {
        html: wrap(`<div style="transform:translateY(${(-data.size.height * 0.14 + (1 - ph.enterEased) * 24).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows)}</div>`, rig.cssTransform),
        drawCanvas(ctx, w, h) {
          const bars = 32;
          const usableW = w * 0.86;
          const startX = w * 0.07;
          const step = usableW / bars;
          const baseY = h * 0.88;
          for (let i = 0; i < bars; i++) {
            const specIdx = Math.min(data.audio.spectrum.length - 1, Math.floor((i / (bars - 1)) * Math.max(1, data.audio.spectrum.length - 1)));
            const live = data.audio.isLiveSignal && !data.audio.isSilent ? (data.audio.spectrum[specIdx] ?? 0) : 0.22 + 0.68 * Math.abs(Math.sin(effClock * 2.1 + i * 0.42)) * (0.45 + bass);
            const bh = h * (0.035 + live * 0.17 * ph.presenceOpacity);
            const bx = startX + i * step;
            const bw = Math.max(3, step * 0.62);
            const g = ctx.createLinearGradient(bx, baseY - bh, bx, baseY);
            g.addColorStop(0, AnimationMath.rgba(pal.accent, 0.78));
            g.addColorStop(1, AnimationMath.rgba(pal.secondary, 0.2));
            ctx.fillStyle = g;
            ctx.fillRect(bx, baseY - bh, bw, bh);
            ctx.fillStyle = AnimationMath.rgba("#fff", 0.72 * ph.presenceOpacity);
            ctx.fillRect(bx, baseY - bh - 2, bw, 2.2);
          }
        },
        transitionKey: `ms-wave3d-${line.index}`,
      };
      break;
    }

    case "Swiss Grid Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.9, 0.72);
      result = {
        html: wrap(`<div style="width:78%;text-align:left;display:flex;flex-direction:column;gap:${(fitted * 0.22).toFixed(1)}px">
          <div style="display:flex;align-items:center;gap:10px"><span style="width:24px;height:4px;background:${pal.accent}"></span><span style="font-family:${monoFont};font-size:${Math.max(9, fitted * 0.17).toFixed(1)}px;font-weight:700;letter-spacing:2.6px;color:${pal.accent}">${(line.index + 1).toString().padStart(2, "0")} / ${escapeHtml(data.meta.section.toUpperCase())}</span></div>
          ${rows.map((r, ri) => {
            const re = MotionEasing.easeOutExpo(ph.staggerEnter(ri, rows.length, 0.24, 0.28));
            return `<div style="display:flex;gap:${(fitted * 0.22).toFixed(1)}px;transform:translateX(${((1 - re) * -36 - ph.exitEased * 28).toFixed(1)}px);opacity:${(re * (1 - ph.exitEased)).toFixed(3)}">${r.map((w) => {
              const st = wordCss(ph.isWordActive(w));
              return `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:${ph.isWordActive(w) ? 900 : 500};${st.style};white-space:nowrap">${escapeHtml(w.text)}</span>`;
            }).join("")}</div>`;
          }).join("")}
        </div>`),
        drawCanvas(ctx, w, h) {
          ctx.strokeStyle = AnimationMath.rgba(pal.primary, 0.11 * ph.presenceOpacity);
          ctx.lineWidth = 0.8;
          for (let i = 0; i <= 4; i++) { const x = w * (0.08 + (0.84 * i) / 4); ctx.beginPath(); ctx.moveTo(x, h * 0.1); ctx.lineTo(x, h * 0.9); ctx.stroke(); }
          for (const r of [0.18, 0.5, 0.82]) { ctx.beginPath(); ctx.moveTo(w * 0.06, h * r); ctx.lineTo(w * 0.94, h * r); ctx.stroke(); }
        },
        transitionKey: `ms-swiss-${line.index}`,
      };
      break;
    }

    case "Brutalist Typography": {
      const { fitted, rows } = mkRows(baseFs * 1.12, 0.8, isComplex ? 0.9 : 0.66);
      const slam = MotionEasing.easeOutExpo(ph.enterLinear);
      result = {
        html: wrap(`<div style="display:flex;align-items:center;gap:20px;opacity:${ph.presenceOpacity.toFixed(3)}">
          <div style="width:${Math.max(8, data.size.width * 0.022).toFixed(0)}px;height:${(data.size.height * 0.52 * slam).toFixed(0)}px;background:${pal.accent};flex-shrink:0"></div>
          <div style="display:flex;flex-direction:column;gap:2px">${rows.map((r, ri) => `<div style="display:flex;gap:${(fitted * 0.18).toFixed(1)}px;transform:translateX(${((ri % 2 === 0 ? -1 : 1) * (1 - slam) * 48).toFixed(1)}px)">${r.map((w) => {
            const active = ph.isWordActive(w);
            return `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;color:${active ? pal.bg : pal.primary};${active ? `background:${pal.accent};padding:2px 10px;` : ""}white-space:nowrap">${escapeHtml(TeluguTypography.displayCased(w.text, true))}</span>`;
          }).join("")}</div>`).join("")}</div>
        </div>`),
        transitionKey: `ms-brutal-${line.index}`,
      };
      break;
    }

    case "Split-Screen Typography": {
      const half = Math.max(1, Math.ceil(line.words.length / 2));
      const left = line.words.slice(0, half);
      const right = line.words.slice(half);
      const { fitted } = mkRows(baseFs * 0.84, 0.4);
      const slide = 1 - ph.enterEased + ph.exitEased;
      result = {
        html: `<div style="width:86%;height:68%;display:flex;border-radius:6px;overflow:hidden;border:1px solid ${AnimationMath.rgba(pal.primary, 0.16)};opacity:${ph.presenceOpacity.toFixed(3)}">
          <div style="flex:1;background:${AnimationMath.rgba(pal.accent, 0.16)};display:flex;flex-direction:column;justify-content:center;align-items:flex-end;padding:24px;gap:8px;transform:translateX(${(-slide * 56).toFixed(1)}px)">${left.map((w) => `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;color:${ph.isWordActive(w) ? pal.accent : pal.primary}">${escapeHtml(w.text)}</span>`).join("")}</div>
          <div style="width:2px;background:${pal.accent}"></div>
          <div style="flex:1;background:${AnimationMath.rgba(pal.secondary, 0.12)};display:flex;flex-direction:column;justify-content:center;align-items:flex-start;padding:24px;gap:8px;transform:translateX(${(slide * 56).toFixed(1)}px)">${(right.length ? right : left).map((w) => `<span style="font-family:${serifFont};font-size:${fitted.toFixed(1)}px;font-weight:600;color:${ph.isWordActive(w) ? pal.accent : pal.primary}">${escapeHtml(w.text)}</span>`).join("")}</div>
        </div>`,
        transitionKey: `ms-split-${line.index}`,
      };
      break;
    }

    case "Typography Collage": {
      const { fitted, rows } = mkRows(baseFs * 0.8, 0.72);
      const rig = rigFor("Slow Drift");
      const body = rows.map((r, ri) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.28).toFixed(1)}px">${r.map((w) => {
        const wi = line.words.indexOf(w);
        const we = MotionEasing.easeOutBack(ph.staggerEnter(wi, line.words.length, 0.45, 0.32), 1.25);
        const tilt = (AnimationMath.seeded(line.index * 11 + wi, 1) - 0.5) * 9 + (ri - 1) * 1.2;
        const active = ph.isWordActive(w);
        return `<span style="display:inline-block;padding:6px 12px;border-radius:4px;font-family:${wi % 2 === 0 ? serifFont : monoFont};font-size:${(fitted * (wi % 2 === 0 ? 1 : 0.86)).toFixed(1)}px;font-weight:700;color:${active ? pal.bg : pal.primary};background:${active ? pal.accent : AnimationMath.rgba(pal.bg, 0.92)};border:${active ? "none" : "1px solid " + AnimationMath.rgba(pal.primary, 0.28)};box-shadow:0 5px 12px rgba(0,0,0,0.45);transform:rotate(${(tilt + (1 - we) * 12).toFixed(1)}deg) scale(${(0.75 + 0.25 * we).toFixed(3)});opacity:${(MotionEasing.clamp01(we) * (1 - ph.exitEased)).toFixed(3)};white-space:nowrap">${escapeHtml(w.text)}</span>`;
      }).join("")}</div>`).join("");
      result = {
        html: wrap(`<div style="display:flex;flex-direction:column;gap:${(fitted * 0.3).toFixed(1)}px">${body}</div>`, rig.cssTransform),
        transitionKey: `ms-collage-${line.index}`,
      };
      break;
    }

    case "Newspaper Motion": {
      const { fitted, rows } = mkRows(baseFs * 0.9, 0.72);
      result = {
        html: wrap(`<div style="width:min(78%,680px);padding:18px 24px;border-radius:4px;background:rgba(0,0,0,0.32);transform:scale(${(0.95 + 0.05 * ph.enterEased).toFixed(3)});opacity:${ph.presenceOpacity.toFixed(3)}">
          <div style="border-top:2px solid ${AnimationMath.rgba(pal.primary, 0.65)};border-bottom:1px solid ${AnimationMath.rgba(pal.primary, 0.35)};padding:4px 0;display:flex;justify-content:space-between;font-family:${monoFont};font-size:8.5px;letter-spacing:2px;color:${pal.secondary};margin-bottom:14px"><span>THE AFTERGLOW EDITION</span><span>NO. ${line.index + 1} · ${escapeHtml(data.meta.section.toUpperCase())}</span></div>
          <div style="padding:8px 0">${stdRowsHtml(fitted, rows, serifFont, 800, 0.24)}</div>
          <div style="border-top:1px solid ${AnimationMath.rgba(pal.primary, 0.45)};margin-top:12px"></div>
        </div>`),
        transitionKey: `ms-news-${line.index}`,
      };
      break;
    }

    case "Anamorphic Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.94);
      const stretch = 1 + (1 - ph.enterEased) * 0.55 + ph.exitEased * 0.38;
      result = {
        html: wrap(`<div style="position:relative;display:grid;place-items:center">
          <div style="grid-area:1/1;width:96%;height:4px;border-radius:999px;background:linear-gradient(90deg, transparent, rgba(61,204,255,0.6), #fff, ${pal.accent}, transparent);filter:blur(2px);opacity:${(ph.presenceOpacity * (0.82 + beat * 0.18)).toFixed(3)}"></div>
          <div style="grid-area:1/1;transform:scale(${stretch.toFixed(3)}, ${(1 / Math.max(0.85, stretch * 0.92)).toFixed(3)});filter:blur(${((1 - ph.enterEased) * 4.5 + ph.exitEased * 5).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows, font, 700, 0.28, 2.6)}</div>
        </div>`),
        transitionKey: `ms-ana-${line.index}`,
      };
      break;
    }

    case "Slit-Scan Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.94);
      const rig = rigFor("Tracking");
      const echoes = [-3, -2, -1, 1, 2, 3].map((e) => {
        const wave = Math.sin(effClock * 3.1 + e * 0.85) * (10 + Math.abs(e) * 5) * effIntensity;
        const c = AnimationMath.rgba(e > 0 ? pal.accent : pal.secondary, (0.18 / Math.abs(e)) * 1.4);
        return `<div style="grid-area:1/1;transform:translate(${wave.toFixed(1)}px, ${(e * 7.5).toFixed(1)}px);opacity:${ph.presenceOpacity.toFixed(3)};pointer-events:none">${rows.map((r) => `<div style="display:flex;justify-content:center;gap:${(fitted * 0.24).toFixed(1)}px">${r.map((w) => `<span style="font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:900;color:${c};white-space:nowrap">${escapeHtml(w.text)}</span>`).join("")}</div>`).join("")}</div>`;
      }).join("");
      result = {
        html: wrap(`<div style="display:grid;place-items:center">${echoes}<div style="grid-area:1/1;opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows)}</div></div>`, rig.cssTransform),
        transitionKey: `ms-slit-${line.index}`,
      };
      break;
    }

    case "Holographic Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.94);
      const scanY = (((effClock * 0.45) % 1) + 1) % 1;
      result = {
        html: wrap(`<div style="position:relative;padding:28px 36px;border-radius:8px;border:1.2px solid rgba(115,235,255,0.42);box-shadow:0 0 24px ${AnimationMath.rgba(pal.accent, 0.22)};overflow:hidden;opacity:${ph.presenceOpacity.toFixed(3)}">
          <div style="position:absolute;left:0;right:0;top:${(scanY * 100).toFixed(1)}%;height:22px;background:linear-gradient(180deg, transparent, rgba(255,255,255,0.18), transparent);pointer-events:none"></div>
          ${stdRowsHtml(fitted, rows, font, 700, 0.26, 1.4)}
        </div>`),
        transitionKey: `ms-holo-${line.index}`,
      };
      break;
    }

    case "Infinite Typography": {
      const { fitted, rows } = mkRows(baseFs * 0.94, 0.78);
      const marquee = [line.text, line.text, line.text].join("   ·   ");
      const shift = (((effClock * 52) % 360) + 360) % 360;
      result = {
        html: `<div style="position:relative;width:100%;height:82%;display:flex;flex-direction:column;justify-content:space-between;align-items:center;overflow:hidden;opacity:${ph.presenceOpacity.toFixed(3)}">
          <div style="font-family:${monoFont};font-size:${Math.max(11, fitted * 0.28).toFixed(1)}px;color:${AnimationMath.rgba(pal.accent, 0.28)};white-space:nowrap;transform:translateX(-${shift.toFixed(0)}px)">${escapeHtml(marquee)}</div>
          ${wrap(`<div style="transform:scale(${(0.9 + 0.1 * ph.enterEased).toFixed(3)})">${stdRowsHtml(fitted, rows)}</div>`)}
          <div style="font-family:${monoFont};font-size:${Math.max(11, fitted * 0.28).toFixed(1)}px;color:${AnimationMath.rgba(pal.secondary, 0.26)};white-space:nowrap;transform:translateX(${(shift - 180).toFixed(0)}px)">${escapeHtml(marquee)}</div>
        </div>`,
        transitionKey: `ms-inf-${line.index}`,
      };
      break;
    }

    default: {
      // Liquid Chrome
      const { fitted, rows } = mkRows(baseFs * 0.98, 0.8);
      const rig = rigFor("3D Orbit");
      result = {
        html: wrap(`<div style="transform:scale(${(0.88 + 0.12 * ph.enterEased).toFixed(3)});opacity:${ph.presenceOpacity.toFixed(3)}">${stdRowsHtml(fitted, rows, font, 900, 0.26)}</div>`, rig.cssTransform),
        transitionKey: `ms-chrome-${line.index}`,
      };
      break;
    }
  }

  return {
    ...result,
    shaderModeId,
    overlayOpacity: shaderModeId !== null ? 0.55 : 0,
  };
}
