// Faithful port of all 20 KineticTypographyPresetID systems from KineticTypographyEngine.swift,
// including WordRevealEngine, CharacterAnimationEngine, BlurTransitionEngine,
// AudioReactiveTypographySignals, ChorusVisualProfile, and full user settings.

import type { KineticTypographySettings } from "../types";
import {
  AnimationMath,
  fitFontSize,
  fontWeightNum,
  measuredRows,
  MotionEasing,
  TeluguTypography,
} from "./math";
import { drawMotionParticles } from "./particles";
import { escapeHtml, type RenderLine, type RenderStageData, type StyleRenderResult } from "./types";

export const ALL_KINETIC_PRO_PRESETS = [
  "Cinematic Reveal",
  "Blur Emergence",
  "Kinetic Flow",
  "Word Explosion",
  "Liquid Typography",
  "Elastic Letters",
  "Neon Pulse",
  "Typewriter Pro",
  "Floating Words",
  "Particle Typography",
  "Wave Typography",
  "Glitch Reveal",
  "Magnetic Words",
  "Rotating Characters",
  "Depth Typography",
  "Smoke Reveal",
  "Light Sweep",
  "Chromatic Motion",
  "Frequency Typography",
  "Dynamic Chorus",
] as const;

interface WordRevealState {
  index: number;
  word: RenderLine["words"][number];
  revealProgress: number;
  isActive: boolean;
  isPast: boolean;
  age: number;
}

const DEFAULT_KT: KineticTypographySettings = {
  activePreset: "Blur Emergence",
  fontFamily: "SF Pro Rounded",
  fontSizeScale: 1.0,
  fontWeight: "Bold",
  letterSpacing: 0.0,
  wordSpacing: 0.28,
  animationSpeed: 1.0,
  blurIntensity: 1.0,
  glowIntensity: 0.75,
  animationDuration: 0.48,
  backgroundOpacity: 1.0,
  wordHighlightEnabled: true,
  audioReactivity: 0.85,
};

function computeWordStates(line: RenderLine, position: number, duration: number, speed: number, isPlain: boolean): WordRevealState[] {
  const count = line.words.length;
  if (count === 0) return [];
  const span = Math.max(0.35, line.end - line.start);
  const revealDur = Math.max(0.12, duration / Math.max(0.35, speed));
  const exact = line.isWordSynced && !isPlain;

  return line.words.map((w, idx) => {
    if (isPlain) return { index: idx, word: w, revealProgress: 1, isActive: false, isPast: false, age: 1 };
    const ws = exact ? w.start : line.start + span * (idx / count) * 0.82;
    const we = exact ? (w.end > ws ? w.end : idx + 1 < count ? line.words[idx + 1].start : line.end) : line.start + span * ((idx + 1) / count) * 0.88;
    const rawP = MotionEasing.clamp01((position - ws) / revealDur);
    return {
      index: idx,
      word: w,
      revealProgress: MotionEasing.easeOutQuart(rawP),
      isActive: position >= ws - 0.02 && position < we + 0.05,
      isPast: position >= we + 0.05,
      age: Math.max(0, position - ws),
    };
  });
}

function focusBlur(progress: number, exitProgress: number, intensity: number, maxR = 14): number {
  return Math.max(0, (1 - MotionEasing.easeOutQuart(progress)) * maxR * intensity + MotionEasing.easeInCubic(exitProgress) * maxR * 0.9 * intensity);
}

export function renderKineticProScene(data: RenderStageData): StyleRenderResult {
  const line = data.currentLine ?? data.lines[0];
  if (!line) return { html: "", transitionKey: "kt-empty" };

  const kt: KineticTypographySettings = { ...DEFAULT_KT, ...(data.settings.kineticTypography ?? {}) };
  const speed = MotionEasing.clamp(kt.animationSpeed, 0.35, 2.2);
  const dur = MotionEasing.clamp(kt.animationDuration, 0.16, 1.4);
  const blurInt = MotionEasing.clamp(kt.blurIntensity, 0, 2.5);
  const glowInt = MotionEasing.clamp(kt.glowIntensity, 0, 2.0);
  const audioReact = MotionEasing.clamp(kt.audioReactivity, 0, 2.0);
  const preset = kt.activePreset || "Blur Emergence";

  const isLive = data.audio.isLiveSignal && !data.audio.isSilent;
  const sig = isLive
    ? {
        scaleBoost: (data.audio.bass * 0.09 + data.audio.beatIntensity * 0.06) * audioReact,
        glowBoost: (data.audio.rms * 0.65 + data.audio.beatIntensity * 0.55) * audioReact,
        displacement: (data.audio.mid * 9 + data.audio.transient * 7) * audioReact,
        particleEnergy: (0.45 + data.audio.bass * 0.8 + data.audio.high * 0.45) * audioReact,
        distortion: (data.audio.high * 0.65 + data.audio.beatIntensity * 0.5) * audioReact,
        bands: data.audio.spectrum.length ? data.audio.spectrum : new Array(16).fill(0.2),
      }
    : {
        scaleBoost: data.beatPulse * 0.045 * audioReact,
        glowBoost: (0.18 + data.beatPulse * 0.42) * audioReact,
        displacement: (Math.abs(Math.sin(data.clock * 2.2)) * 2.5 + data.beatPulse * 5) * audioReact,
        particleEnergy: (0.35 + data.beatPulse * 0.45) * audioReact,
        distortion: data.beatPulse * 0.28 * audioReact,
        bands: Array.from({ length: 16 }, (_, i) => 0.18 + 0.52 * Math.abs(Math.sin(data.clock * 1.9 + i * 0.52)) * (0.55 + data.beatPulse * 0.45)),
      };

  const isChorus = data.hasConfidentSections && data.meta.section === "Chorus";
  const chorus = isChorus
    ? { scale: 1.14, spread: 1.06, motion: 1.28, glow: 1.38 }
    : data.hasConfidentSections && data.meta.section === "Pre-Chorus"
      ? { scale: 1.05, spread: 1, motion: 1.05, glow: 1.05 }
      : { scale: 1, spread: 1, motion: 1, glow: 1 };

  const exitDur = Math.max(0.18, 0.3 / speed);
  const exitP = data.isPlain ? 0 : MotionEasing.clamp01(1 - (line.end - data.position) / exitDur);
  const enterP = data.isPlain ? 1 : MotionEasing.clamp01((data.position - line.start) / Math.max(0.16, dur / speed));
  const lineOp = data.isPlain ? 1 : MotionEasing.clamp01(MotionEasing.easeOutQuad(enterP / 0.35) * (1 - MotionEasing.easeInCubic(exitP)));

  const ratio = data.fullscreen ? 0.08 : 0.07;
  const maxCap = data.fullscreen ? 118 : 58;
  const baseFs = Math.max(20, Math.min(data.size.width * ratio, maxCap)) * data.textScale * kt.fontSizeScale * chorus.scale;
  const fs = fitFontSize(baseFs, line.words, data.size.width * 0.84, data.size.height * 0.56, 0.56);
  const rows = measuredRows(line.words, data.size.width * 0.82, fs, 0.56);
  const wordGap = fs * kt.wordSpacing;
  const states = computeWordStates(line, data.position, dur, speed, data.isPlain);
  const isComplex = TeluguTypography.needsClusterSafeAnimation(line.text);
  const font = TeluguTypography.fontFamily(kt.fontFamily, line.text);
  const monoFont = TeluguTypography.monoFamily(line.text);
  const weight = fontWeightNum(kt.fontWeight);
  const effGlow = glowInt * chorus.glow;
  const scaleBoost = 1 + sig.scaleBoost * chorus.motion;

  let cursor = 0;
  const rowStates: WordRevealState[][] = rows.map((r) => {
    const slice = states.slice(cursor, cursor + r.length);
    cursor += r.length;
    return slice;
  });

  const activeWordHtml = (ws: WordRevealState, underline = false, overrideGlow = effGlow, useFont = font, extraStyle = "", overrideActive?: boolean): string => {
    const emphasized = overrideActive !== undefined ? overrideActive : kt.wordHighlightEnabled && ws.isActive;
    const revOp = 0.24 + 0.76 * ws.revealProgress;
    const glowR = (emphasized ? 12 + sig.glowBoost * 10 : 3) * overrideGlow;
    const fg = emphasized
      ? `background:linear-gradient(180deg,#fff,${data.accentColor});-webkit-background-clip:text;background-clip:text;color:transparent;`
      : `color:${AnimationMath.rgba(data.textColor, ws.isPast ? 0.92 : revOp)};`;
    const shadow = emphasized
      ? `0 0 ${glowR.toFixed(1)}px ${AnimationMath.rgba(data.accentColor, Math.min(0.95, 0.55 * overrideGlow + sig.glowBoost * 0.25))}`
      : `0 4px ${Math.max(2, glowR).toFixed(1)}px rgba(0,0,0,0.45)`;
    const ul = underline && emphasized
      ? `<span style="position:absolute;left:0;right:0;bottom:-4px;height:2.5px;border-radius:999px;background:${data.accentColor};transform-origin:left;transform:scaleX(${Math.max(0.18, ws.revealProgress).toFixed(3)});box-shadow:0 0 6px ${AnimationMath.rgba(data.accentColor, 0.7)}"></span>`
      : "";
    return `<span style="position:relative;display:inline-block;font-family:${useFont};font-size:${fs.toFixed(1)}px;font-weight:${weight};letter-spacing:${TeluguTypography.safeTracking(kt.letterSpacing, line.text)}px;${fg}text-shadow:${shadow};transform:scale(${(emphasized ? 1.06 + Math.min(0.08, sig.glowBoost * 0.06) : 1).toFixed(3)});white-space:nowrap;${extraStyle}">${escapeHtml(ws.word.text)}${ul}</span>`;
  };

  const grid = (gap: number, fn: (ws: WordRevealState) => string) =>
    `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fs * 0.22).toFixed(1)}px">${rowStates
      .map((row) => `<div style="display:flex;align-items:center;justify-content:center;gap:${gap.toFixed(1)}px">${row.map(fn).join("")}</div>`)
      .join("")}</div>`;

  const plainGhost = (color: string, dx: number, scale = 1) =>
    `<div style="grid-area:1/1;transform:translateX(${dx.toFixed(1)}px) scale(${scale.toFixed(3)});pointer-events:none;display:flex;flex-direction:column;align-items:center;gap:${(fs * 0.22).toFixed(1)}px">${rowStates
      .map((row) => `<div style="display:flex;justify-content:center;gap:${wordGap.toFixed(1)}px">${row.map((ws) => `<span style="font-family:${font};font-size:${fs.toFixed(1)}px;font-weight:${weight};color:${color};white-space:nowrap">${escapeHtml(ws.word.text)}</span>`).join("")}</div>`)
      .join("")}</div>`;

  let html = "";
  let drawCanvas: StyleRenderResult["drawCanvas"];

  switch (preset) {
    case "Cinematic Reveal":
      html = `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fs * 0.16).toFixed(1)}px;transform:scale(${((1.08 - 0.08 * MotionEasing.easeOutExpo(enterP)) * scaleBoost).toFixed(3)})">
        <div style="font-family:${monoFont};font-size:${Math.max(9, fs * 0.16).toFixed(1)}px;font-weight:700;letter-spacing:3.6px;color:${AnimationMath.rgba(data.accentColor, 0.85)}">${escapeHtml(data.meta.section.toUpperCase())}</div>
        ${grid(wordGap, (ws) => `<span style="display:inline-block;transform:translateY(${((1 - ws.revealProgress) * 24 - exitP * 18).toFixed(1)}px);filter:blur(${focusBlur(ws.revealProgress, exitP, blurInt, 8).toFixed(1)}px);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`)}
        <div style="width:${(data.size.width * 0.24 * enterP).toFixed(0)}px;height:1.5px;border-radius:999px;background:${AnimationMath.rgba(data.accentColor, 0.7)}"></div>
      </div>`;
      break;

    case "Blur Emergence":
      html = `<div style="transform:scale(${scaleBoost.toFixed(3)})">${grid(wordGap, (ws) => `<span style="display:inline-block;filter:blur(${focusBlur(ws.revealProgress, exitP, blurInt, 16).toFixed(1)}px);transform:scale(${(1.12 - 0.12 * ws.revealProgress + exitP * 0.08).toFixed(3)});opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws, true)}</span>`)}</div>`;
      break;

    case "Kinetic Flow":
      html = `<div style="transform:scale(${scaleBoost.toFixed(3)})">${grid(wordGap + (1 - enterP) * 18, (ws) => `<span style="display:inline-block;transform:translateX(${((1 - ws.revealProgress) * -42 - exitP * 36).toFixed(1)}px);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`)}</div>`;
      break;

    case "Word Explosion": {
      const blast = Math.max(1 - MotionEasing.easeOutExpo(enterP), MotionEasing.easeInExpo(exitP) * 1.4);
      html = `<div style="opacity:${lineOp.toFixed(3)}">${grid(wordGap * 1.15, (ws) => {
        const ang = AnimationMath.seeded(line.index * 37 + ws.index, 1) * Math.PI * 2;
        const dist = (45 + 75 * AnimationMath.seeded(ws.index, 2)) * blast;
        const rot = (AnimationMath.seeded(ws.index, 3) - 0.5) * 32 * blast;
        return `<span style="display:inline-block;transform:translate(${(Math.cos(ang) * dist).toFixed(1)}px, ${(Math.sin(ang) * dist * 0.72).toFixed(1)}px) rotate(${rot.toFixed(1)}deg)">${activeWordHtml(ws)}</span>`;
      })}</div>`;
      break;
    }

    case "Liquid Typography":
      html = grid(wordGap, (ws) => {
        const w = Math.sin(data.clock * 2.1 * speed + ws.index * 0.9);
        return `<span style="display:inline-block;transform:translateY(${(w * 7 + (1 - ws.revealProgress) * 22).toFixed(1)}px) scale(${(1 + w * 0.065 * chorus.motion).toFixed(3)}, ${(1 - w * 0.055 * chorus.motion).toFixed(3)});opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`;
      });
      break;

    case "Elastic Letters":
      html = grid(wordGap, (ws) => {
        if (isComplex) {
          const sp = MotionEasing.springSettle(ws.age, 18, 0.17);
          return `<span style="display:inline-block;transform:scale(${Math.max(0.15, sp).toFixed(3)});opacity:${(MotionEasing.clamp01(sp * 2) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`;
        }
        const chars = Array.from(ws.word.text);
        return `<span style="display:inline-flex">${chars.map((ch, ci) => {
          const sp = MotionEasing.springSettle(Math.max(0, ws.age - ci * 0.025), 20, 0.16);
          const stretch = 1 + (1 - sp) * 0.45;
          return `<span style="display:inline-block;font-family:${font};font-size:${fs.toFixed(1)}px;font-weight:${weight};color:${ws.isActive && kt.wordHighlightEnabled ? data.accentColor : data.textColor};transform-origin:bottom center;transform:scale(${(1 / Math.max(0.7, stretch)).toFixed(3)}, ${stretch.toFixed(3)});opacity:${(MotionEasing.clamp01(sp * 2) * (1 - exitP)).toFixed(3)}">${escapeHtml(ch)}</span>`;
        }).join("")}</span>`;
      });
      break;

    case "Neon Pulse": {
      const pulse = 0.85 + 0.15 * Math.sin(data.clock * 8) + sig.glowBoost * 0.25;
      html = `<div style="padding:18px 28px;border-radius:16px;border:1.5px solid ${AnimationMath.rgba(data.accentColor, Math.min(0.85, 0.35 + pulse * 0.35))};box-shadow:0 0 18px ${AnimationMath.rgba(data.accentColor, 0.55)};opacity:${lineOp.toFixed(3)}">${grid(wordGap, (ws) => activeWordHtml(ws, false, effGlow * 1.5 * pulse))}</div>`;
      break;
    }

    case "Typewriter Pro": {
      const cursorOn = Math.floor(data.clock * 2.8) % 2 === 0;
      const revealed = enterP >= 0.995
        ? line.text
        : isComplex
          ? line.words.slice(0, Math.max(1, Math.ceil(line.words.length * enterP))).map((w) => w.text).join(" ")
          : Array.from(line.text).slice(0, Math.max(1, Math.ceil(Array.from(line.text).length * enterP))).join("");
      html = `<div style="display:flex;align-items:center;justify-content:center;gap:6px;opacity:${lineOp.toFixed(3)}">
        <span style="font-family:${monoFont};font-size:${(fs * 0.9).toFixed(1)}px;font-weight:${weight};background:linear-gradient(180deg,#fff,${data.accentColor});-webkit-background-clip:text;background-clip:text;color:transparent;text-shadow:0 0 ${(10 * effGlow).toFixed(0)}px ${AnimationMath.rgba(data.accentColor, 0.45)};text-align:center">${escapeHtml(revealed)}</span>
        <span style="width:${Math.max(5, fs * 0.13).toFixed(1)}px;height:${(fs * 1.05).toFixed(1)}px;border-radius:2px;background:${data.accentColor};opacity:${cursorOn ? 0.95 : 0.15};flex-shrink:0"></span>
      </div>`;
      break;
    }

    case "Floating Words":
      html = grid(wordGap * 1.08, (ws) => {
        const drift = Math.sin(data.clock * 0.9 + ws.index * 1.2) * (10 + sig.displacement);
        const b = ws.isActive ? 0 : (1 - ws.revealProgress) * 6 * blurInt;
        return `<span style="display:inline-block;transform:translateY(${drift.toFixed(1)}px);filter:blur(${b.toFixed(1)}px);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`;
      });
      break;

    case "Particle Typography":
      html = grid(wordGap, (ws) => `<span style="display:inline-block;transform:scale(${(0.8 + 0.2 * ws.revealProgress).toFixed(3)});filter:blur(${focusBlur(ws.revealProgress, exitP, blurInt, 10).toFixed(1)}px);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`);
      drawCanvas = (ctx, w, h) => drawMotionParticles(ctx, w, h, { clock: data.clock * speed, lineIndex: line.index, progress: enterP, exitProgress: exitP, accent: data.accentColor, primary: data.textColor, count: 58, energy: sig.particleEnergy, behavior: "attraction", opacity: 0.78 });
      break;

    case "Wave Typography":
      html = grid(wordGap, (ws) => {
        const amp = (9 + sig.displacement * 1.4) * chorus.motion;
        const phase = data.clock * 2.9 * speed + ws.index * 0.72;
        return `<span style="display:inline-block;transform:translateY(${(Math.sin(phase) * amp).toFixed(1)}px) rotate(${(Math.cos(phase) * 4.2).toFixed(1)}deg);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`;
      });
      break;

    case "Glitch Reveal": {
      const tick = Math.floor(data.clock * 14);
      const split = (AnimationMath.seeded(tick + line.index, 1) > 0.55 || enterP < 0.35 ? 6.5 : 2) * (1 + sig.distortion);
      html = `<div style="display:grid;place-items:center;opacity:${lineOp.toFixed(3)}">${plainGhost("rgb(255,56,82)", -split)}${plainGhost("rgb(36,230,255)", split)}<div style="grid-area:1/1">${grid(wordGap, (ws) => activeWordHtml(ws, false, effGlow, monoFont))}</div></div>`;
      break;
    }

    case "Magnetic Words": {
      const activeIdx = Math.max(0, states.findIndex((s) => s.isActive));
      html = grid(wordGap * 1.12, (ws) => `<span style="display:inline-block;transform:translateX(${((1 - ws.revealProgress) * (ws.index - activeIdx) * 26).toFixed(1)}px);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`);
      break;
    }

    case "Rotating Characters":
      html = grid(wordGap, (ws) => {
        if (isComplex) {
          return `<span style="display:inline-block;transform:perspective(600px) rotateX(${((1 - ws.revealProgress) * -82).toFixed(1)}deg);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`;
        }
        const chars = Array.from(ws.word.text);
        return `<span style="display:inline-flex">${chars.map((ch, ci) => {
          const delay = chars.length > 1 ? (0.45 / (chars.length - 1)) * ci : 0;
          const cp = MotionEasing.clamp01((ws.revealProgress - delay) / Math.max(0.25, 1 - delay));
          return `<span style="display:inline-block;font-family:${font};font-size:${fs.toFixed(1)}px;font-weight:${weight};color:${ws.isActive && kt.wordHighlightEnabled ? data.accentColor : data.textColor};transform:perspective(600px) rotateY(${((1 - cp) * 90).toFixed(1)}deg);opacity:${(cp * (1 - exitP)).toFixed(3)}">${escapeHtml(ch)}</span>`;
        }).join("")}</span>`;
      });
      break;

    case "Depth Typography":
      html = `<div style="display:grid;place-items:center;transform:scale(${scaleBoost.toFixed(3)});opacity:${lineOp.toFixed(3)}">${plainGhost(AnimationMath.rgba(data.accentColor, 0.18), Math.sin(data.clock * 0.5) * 18, 1.18)}${plainGhost(AnimationMath.rgba(data.secondaryColor, 0.2), -Math.sin(data.clock * 0.5) * 14, 0.88)}<div style="grid-area:1/1">${grid(wordGap, (ws) => activeWordHtml(ws))}</div></div>`;
      break;

    case "Smoke Reveal":
      html = grid(wordGap, (ws) => `<span style="display:inline-block;transform:translateY(${((1 - ws.revealProgress) * 28 - exitP * 36).toFixed(1)}px);filter:blur(${focusBlur(ws.revealProgress, exitP, Math.max(0.8, blurInt), 20).toFixed(1)}px);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws)}</span>`);
      drawCanvas = (ctx, w, h) => drawMotionParticles(ctx, w, h, { clock: data.clock * speed, lineIndex: line.index, progress: enterP, exitProgress: exitP, accent: data.accentColor, primary: data.textColor, count: 34, energy: sig.particleEnergy, behavior: "dissolve", opacity: 0.45 });
      break;

    case "Light Sweep": {
      const beamU = -0.15 + AnimationMath.msFmod(data.clock * 0.34 * speed, 1.3);
      html = `<div style="opacity:${lineOp.toFixed(3)}">${grid(wordGap, (ws) => {
        const norm = states.length <= 1 ? 0.5 : ws.index / (states.length - 1);
        const lit = Math.max(0, 1 - Math.abs(norm - beamU) * 2.4);
        return activeWordHtml(ws, false, effGlow * (0.8 + lit * 0.9), font, "", ws.isActive || lit > 0.35);
      })}</div>`;
      drawCanvas = (ctx, w, h) => {
        const sx = w * (-0.25 + AnimationMath.msFmod(data.clock * 0.34 * speed, 1.5));
        ctx.beginPath(); ctx.moveTo(sx, 0); ctx.lineTo(sx + w * 0.32, h); ctx.lineTo(sx - w * 0.12, h); ctx.closePath();
        const g = ctx.createLinearGradient(sx, 0, sx, h);
        g.addColorStop(0, "rgba(255,255,255,0.2)"); g.addColorStop(0.5, AnimationMath.rgba(data.accentColor, 0.12)); g.addColorStop(1, "rgba(0,0,0,0)");
        ctx.fillStyle = g; ctx.fill();
      };
      break;
    }

    case "Chromatic Motion": {
      const sep = 3.5 + sig.distortion * 5;
      html = `<div style="display:grid;place-items:center;opacity:${lineOp.toFixed(3)}">${plainGhost("rgba(64,217,255,0.65)", -sep)}${plainGhost("rgba(255,82,184,0.65)", sep)}<div style="grid-area:1/1">${grid(wordGap, (ws) => activeWordHtml(ws))}</div></div>`;
      break;
    }

    case "Frequency Typography":
      html = grid(wordGap, (ws) => {
        const bVal = sig.bands[ws.index % Math.max(1, sig.bands.length)] ?? 0;
        return `<span style="display:inline-block;transform:translateY(${(-bVal * 16 * audioReact).toFixed(1)}px);opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws, true, effGlow + bVal * 0.6)}</span>`;
      });
      drawCanvas = (ctx, w, h) => {
        const cnt = sig.bands.length;
        const bw = (w * 0.8) / Math.max(1, cnt);
        const x0 = w * 0.1;
        const baseY = h * 0.9;
        for (let i = 0; i < cnt; i++) {
          const bh = h * (0.03 + (sig.bands[i] ?? 0) * 0.18);
          ctx.fillStyle = AnimationMath.rgba(data.accentColor, 0.34);
          ctx.fillRect(x0 + i * bw, baseY - bh, Math.max(3, bw * 0.62), bh);
        }
      };
      break;

    default: {
      // Dynamic Chorus
      html = `<div style="display:flex;flex-direction:column;align-items:center;gap:${(fs * 0.2).toFixed(1)}px;transform:scale(${scaleBoost.toFixed(3)})">
        ${isChorus ? `<div style="font-family:${monoFont};font-size:${Math.max(9, fs * 0.16).toFixed(1)}px;font-weight:900;letter-spacing:4.2px;color:${data.accentColor}">CHORUS</div>` : ""}
        ${grid(wordGap * chorus.spread, (ws) => `<span style="display:inline-block;transform:scale(${isChorus ? 1.06 : 1});opacity:${((0.18 + 0.82 * ws.revealProgress) * (1 - exitP)).toFixed(3)}">${activeWordHtml(ws, isChorus, effGlow * (isChorus ? 1.55 : 0.9))}</span>`)}
      </div>`;
      if (isChorus) {
        drawCanvas = (ctx, w, h) => {
          const r = Math.min(w, h) * (0.32 + sig.scaleBoost * 1.4);
          ctx.strokeStyle = AnimationMath.rgba(data.accentColor, 0.32);
          ctx.lineWidth = 1.6;
          ctx.beginPath(); ctx.arc(w / 2, h / 2, r, 0, Math.PI * 2); ctx.stroke();
          ctx.strokeStyle = "rgba(255,255,255,0.18)";
          ctx.lineWidth = 1;
          ctx.beginPath(); ctx.arc(w / 2, h / 2, r * 0.725, 0, Math.PI * 2); ctx.stroke();
        };
      }
      break;
    }
  }

  return {
    html,
    drawCanvas,
    transitionKey: `kt-${preset}-${line.index}`,
  };
}
