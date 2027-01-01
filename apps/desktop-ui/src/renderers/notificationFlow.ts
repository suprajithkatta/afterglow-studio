import { validEmbeddedArtwork } from "./artworkPalette";
// Faithful port of Notification Flow from NotificationLyricsEngine.swift:
// Liquid Glass stacked lyric cards (3 or 5 cards), 3 background styles
// (Ambient Violet / Artwork Glow / Original Artwork), ArtworkColorExtractor,
// NotificationStackManager, CardTransitionEngine, MusicReactiveCardEngine,
// plus non-focus-stealing dismiss/restore lifecycle.

import type { NotificationFlowSettings } from "../types";
import {
  AnimationMath,
  fitFontSize,
  MotionEasing,
  TeluguTypography,
} from "./math";
import { escapeHtml, formatMmSs, type RenderStageData, type StyleRenderResult } from "./types";

const DEFAULT_NF: NotificationFlowSettings = {
  cardWidthScale: 0.72,
  cardHeightScale: 1.0,
  cornerRadius: 28.0,
  cardSpacing: 22.0,
  visibleCards: 3,
  glassTransparency: 0.2,
  backgroundBlur: 18.0,
  borderIntensity: 0.52,
  glowIntensity: 0.65,
  animationSpeed: 1.0,
  typographyScale: 1.0,
  fontFamily: "SF Pro Rounded",
  backgroundStyle: "Ambient Violet",
  audioReactivity: 0.75,
};

interface NotificationCardTheme {
  deepBg: string;
  violetPrimary: string;
  pinkSecondary: string;
  edgeAccent: string;
  textPrimary: string;
}

function cardThemeForStyle(style: string, accent: string, secondary: string): NotificationCardTheme {
  if (style === "Ambient Violet") {
    return {
      deepBg: "rgb(10,6,20)",
      violetPrimary: "rgb(107,41,173)",
      pinkSecondary: "rgb(219,77,163)",
      edgeAccent: "rgb(209,153,255)",
      textPrimary: "#ffffff",
    };
  }
  return {
    deepBg: "rgb(12,13,18)",
    violetPrimary: secondary,
    pinkSecondary: accent,
    edgeAccent: accent,
    textPrimary: "#f8f9fa",
  };
}

export class NotificationLifecycleState {
  dismissedLineIndices = new Set<number>();

  dismiss(lineIndex: number): void {
    this.dismissedLineIndices.add(lineIndex);
  }

  restoreAll(): void {
    this.dismissedLineIndices.clear();
  }

  isDismissed(lineIndex: number): boolean {
    return this.dismissedLineIndices.has(lineIndex);
  }
}

export function renderNotificationFlowScene(
  data: RenderStageData,
  lifecycle?: NotificationLifecycleState,
): StyleRenderResult {
  const lines = data.lines;
  if (lines.length === 0) return { html: "", transitionKey: "nf-empty" };

  const nf: NotificationFlowSettings = { ...DEFAULT_NF, ...(data.settings.notificationFlow ?? {}) };
  const clampedW = MotionEasing.clamp(nf.cardWidthScale, 0.45, 0.94);
  const clampedH = MotionEasing.clamp(nf.cardHeightScale, 0.7, 1.45);
  const radius = MotionEasing.clamp(nf.cornerRadius, 12, 44);
  const rawSpacing = MotionEasing.clamp(nf.cardSpacing, 8, 48);
  const visible = nf.visibleCards >= 5 ? 5 : 3;
  const transparency = MotionEasing.clamp(nf.glassTransparency, 0.06, 0.55);
  const blur = MotionEasing.clamp(nf.backgroundBlur, 0, 40);
  const border = MotionEasing.clamp(nf.borderIntensity, 0.08, 1);
  const glow = MotionEasing.clamp(nf.glowIntensity, 0, 1.5);
  const speed = MotionEasing.clamp(nf.animationSpeed, 0.4, 2);
  const typeScale = MotionEasing.clamp(nf.typographyScale, 0.7, 1.55);
  const reactivity = MotionEasing.clamp(nf.audioReactivity, 0, 2);

  const theme = cardThemeForStyle(nf.backgroundStyle, data.accentColor, data.secondaryColor);
  const isChorus = data.hasConfidentSections && data.meta.section === "Chorus";
  const chorusMul = isChorus ? 1.35 : 1.0;

  const isLive = data.audio.isLiveSignal && !data.audio.isSilent;
  const scaleBoost = isLive
    ? (data.audio.bass * 0.025 + data.audio.beatIntensity * 0.02) * reactivity * chorusMul
    : data.beatPulse * 0.018 * reactivity * chorusMul;
  const rimGlow = isLive
    ? (data.audio.rms * 0.45 + data.audio.beatIntensity * 0.48) * reactivity * chorusMul
    : data.beatPulse * 0.36 * reactivity * chorusMul;
  const audioEnergy = isLive ? data.audio.rms : data.beatPulse * 0.5;

  const currentIdx = data.currentLineIndex ?? 0;
  const activeLine = lines[currentIdx] ?? lines[0];
  const cardRadiusCount = visible >= 5 ? 2 : 1;
  const enterDur = Math.max(0.22, 0.46 / speed);
  const transP = data.isPlain ? 1 : MotionEasing.easeOutQuart(MotionEasing.clamp01((data.position - activeLine.start) / enterDur));

  const cardW = Math.min(data.fullscreen ? 1060 : 780, data.size.width * clampedW);
  const baseCardH = (visible >= 5 ? (data.fullscreen ? 104 : 82) : data.fullscreen ? 146 : 106) * clampedH;
  const cardH = Math.min(data.size.height * (visible >= 5 ? 0.21 : 0.34), baseCardH);
  const spacing = rawSpacing * (visible >= 5 ? 0.62 : data.fullscreen ? 1.12 : 0.88);
  const baseFont = (visible >= 5 ? (data.fullscreen ? 30 : 21) : data.fullscreen ? 39 : 26) * typeScale * data.textScale;

  const slots: Array<{ line: typeof activeLine; delta: number; isCurrent: boolean }> = [];
  for (let delta = -cardRadiusCount; delta <= cardRadiusCount; delta++) {
    const idx = currentIdx + delta;
    if (idx < 0 || idx >= lines.length) continue;
    if (lifecycle?.isDismissed(idx)) continue;
    slots.push({ line: lines[idx], delta, isCurrent: delta === 0 });
  }
  slots.sort((a, b) => Math.abs(b.delta) - Math.abs(a.delta));

  const cardsHtml = slots
    .map(({ line: ln, delta, isCurrent }) => {
      const animOffset = delta + (1 - transP) * 0.42;
      const absD = Math.abs(animOffset);
      const yOff = animOffset * (cardH + spacing);
      const xOff = (1 - transP) * (delta === 0 ? 18 : delta > 0 ? 28 : -14);
      const baseScale = Math.max(0.76, 1 - absD * 0.125);
      const sc = isCurrent ? baseScale * (1 + scaleBoost) : baseScale;
      const op = Math.max(0.16, 1 - absD * 0.42);
      const cardBlur = Math.max(0, absD * 2.1);
      const tilt = animOffset * -5.5;
      const ch = isCurrent ? cardH * 1.08 : cardH * 0.9;
      const fontTarget = isCurrent ? baseFont : baseFont * 0.72;
      const fitted = fitFontSize(fontTarget, ln.words, cardW - 48, ch - (isCurrent ? 44 : 20), 0.56);
      const font = TeluguTypography.fontFamily(nf.fontFamily, ln.text);
      const activeGlow = isCurrent ? (0.3 + rimGlow * 0.36) * glow : 0.05 * glow;
      const bg = isCurrent ? "rgba(23,17,37,0.66)" : "rgba(17,13,27,0.48)";
      const borderCol = isCurrent
        ? AnimationMath.rgba(theme.edgeAccent, Math.min(1, border * (0.78 + rimGlow * 0.25)))
        : AnimationMath.rgba("#ffffff", border * 0.32);

      const wordsHtml = ln.words
        .map((w) => {
          const wEnd = w.end > w.start ? w.end : w.start + 0.4;
          const active = isCurrent && !data.isPlain && data.position >= w.start && data.position < wEnd + 0.05;
          const past = isCurrent && !data.isPlain && data.position >= wEnd + 0.05;
          const fg = active
            ? `background:linear-gradient(180deg,#fff,${theme.edgeAccent});-webkit-background-clip:text;background-clip:text;color:transparent;`
            : `color:${AnimationMath.rgba(theme.textPrimary, isCurrent ? (past ? 0.95 : 0.78) : 0.84)};`;
          const sh = active
            ? `0 0 ${(12 * glow).toFixed(0)}px ${AnimationMath.rgba(theme.edgeAccent, 0.75 * glow)}`
            : `0 2px 4px rgba(0,0,0,0.45)`;
          return `<span style="display:inline-block;font-family:${font};font-size:${fitted.toFixed(1)}px;font-weight:${active ? 700 : isCurrent ? 600 : 500};${fg}text-shadow:${sh};transform:scale(${active ? 1.05 : 1});white-space:nowrap">${escapeHtml(w.text)}</span>`;
        })
        .join("");

      return `<div class="nf-card" data-nf-index="${ln.index}" style="position:absolute;left:50%;top:50%;width:${cardW.toFixed(0)}px;height:${ch.toFixed(0)}px;border-radius:${radius.toFixed(0)}px;background:linear-gradient(135deg, ${AnimationMath.rgba("#ffffff", transparency * (isCurrent ? 0.24 : 0.1))}, ${AnimationMath.rgba(theme.edgeAccent, transparency * (isCurrent ? 0.14 : 0.06))}, ${bg});backdrop-filter:blur(${Math.round(Math.max(4, blur * 0.65))}px);-webkit-backdrop-filter:blur(${Math.round(Math.max(4, blur * 0.65))}px);border:${isCurrent ? 1.4 : 0.9}px solid ${borderCol};box-shadow:0 ${isCurrent ? 6 : 3}px ${isCurrent ? 30 : 12}px ${AnimationMath.rgba(theme.edgeAccent, Math.min(0.68, activeGlow))}, 0 ${isCurrent ? 14 : 6}px ${isCurrent ? 26 : 14}px rgba(0,0,0,${isCurrent ? 0.58 : 0.34});transform:translate(-50%,-50%) translate(${xOff.toFixed(1)}px, ${yOff.toFixed(1)}px) perspective(900px) rotateX(${tilt.toFixed(1)}deg) scale(${sc.toFixed(3)});filter:blur(${cardBlur.toFixed(1)}px);opacity:${op.toFixed(3)};z-index:${isCurrent ? 10 : 5 - Math.abs(delta)};display:flex;flex-direction:column;justify-content:center;padding:${isCurrent ? "12px 22px" : "8px 20px"};overflow:hidden;pointer-events:${isCurrent && !data.transparentBackground ? "auto" : "none"}">
        ${isCurrent ? `<div style="display:flex;align-items:center;gap:6px;margin-bottom:6px;font-family:monospace;font-size:8px;letter-spacing:1.8px;color:rgba(255,255,255,0.62)">
          <span style="width:5.5px;height:5.5px;border-radius:50%;background:${theme.edgeAccent};box-shadow:0 0 6px ${theme.edgeAccent}"></span>
          <span style="font-weight:700">NOW PLAYING</span>
          <span style="flex:1"></span>
          <span style="opacity:0.65">${formatMmSs(ln.start)}</span>
          ${!data.transparentBackground ? `<button class="nf-dismiss-btn" data-nf-dismiss="${ln.index}" title="Dismiss card" aria-label="Dismiss card">×</button>` : ""}
        </div>` : ""}
        <div style="flex:1;display:flex;flex-wrap:wrap;align-items:center;justify-content:center;gap:${(fitted * 0.24).toFixed(1)}px;line-height:${TeluguTypography.lineHeight(ln.text)}">${wordsHtml}</div>
      </div>`;
    })
    .join("");

  const bgArtworkHtml =
    nf.backgroundStyle === "Original Artwork" && validEmbeddedArtwork(data.artworkDataUrl) && !data.transparentBackground
      ? `<img src="${escapeHtml(data.artworkDataUrl)}" alt="" style="position:absolute;inset:-8%;width:116%;height:116%;object-fit:cover;filter:blur(${Math.round(blur)}px) brightness(0.58);pointer-events:none" />`
      : "";

  const glowBoost = 0.22 + data.beatPulse * 0.16 * reactivity + audioEnergy * 0.12 * reactivity;
  const restoredNote = slots.length === 0
    ? `<button class="nf-restore-btn" data-nf-restore="1">All cards dismissed · Restore</button>`
    : "";

  return {
    html: `<div style="position:relative;width:100%;height:100%;overflow:hidden;${data.transparentBackground ? "" : `background:linear-gradient(135deg, ${theme.deepBg}, #000);`}">
      ${bgArtworkHtml}
      ${cardsHtml}
      ${restoredNote}
    </div>`,
    drawCanvas(ctx, w, h) {
      if (data.transparentBackground) return;
      const mul = nf.backgroundStyle === "Original Artwork" ? 0.65 : 1;
      const cx1 = w * (0.28 + 0.12 * Math.sin(data.clock * 0.16));
      const cy1 = h * (0.26 + 0.1 * Math.cos(data.clock * 0.13));
      const r1 = Math.max(w, h) * 0.64;
      const g1 = ctx.createRadialGradient(cx1, cy1, 20, cx1, cy1, r1);
      g1.addColorStop(0, AnimationMath.rgba(theme.violetPrimary, (glowBoost + 0.18) * mul));
      g1.addColorStop(1, "rgba(0,0,0,0)");
      ctx.fillStyle = g1; ctx.fillRect(0, 0, w, h);

      const cx2 = w * (0.74 + 0.12 * Math.cos(data.clock * 0.14));
      const cy2 = h * (0.72 + 0.1 * Math.sin(data.clock * 0.18));
      const r2 = Math.max(w, h) * 0.58;
      const g2 = ctx.createRadialGradient(cx2, cy2, 24, cx2, cy2, r2);
      g2.addColorStop(0, AnimationMath.rgba(theme.pinkSecondary, (glowBoost + 0.12) * mul));
      g2.addColorStop(1, "rgba(0,0,0,0)");
      ctx.fillStyle = g2; ctx.fillRect(0, 0, w, h);
    },
    transitionKey: `nf-${currentIdx}-${visible}-${nf.backgroundStyle}`,
  };
}
