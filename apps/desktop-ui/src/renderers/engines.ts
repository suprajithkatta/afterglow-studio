// Independent lyric engines from IndependentEngines.swift and Presentation.swift:
// Flow (7-line river), Cinema (5-line widescreen), Float (3D drifting depth),
// Pulse (shockwave rings + spring word kick), Minimal (editorial single-line + progress bar).

import { AnimationMath, MotionEasing, TeluguTypography } from "./math";
import { escapeHtml, type RenderStageData, type StyleRenderResult } from "./types";

export function renderFlowEngine(data: RenderStageData, radius = 3): StyleRenderResult {
  const index = data.currentLineIndex ?? 0;
  const start = Math.max(0, index - radius);
  const end = Math.min(data.lines.length - 1, index + radius);
  const baseActive = data.fullscreen ? 52 : data.compact ? 26 : 32;
  const baseDim = data.fullscreen ? 28 : data.compact ? 16 : 19;

  const rows: string[] = [];
  for (let i = start; i <= end; i++) {
    const ln = data.lines[i];
    if (!ln) continue;
    const dist = i - index;
    const mag = Math.abs(dist);
    const active = dist === 0;
    const fs = (active ? baseActive : baseDim) * data.textScale;
    const op = active ? 1 : Math.max(0.3, 0.76 - Math.max(0, mag - 1) * 0.14) * (dist < 0 ? 0.9 : 1);
    const font = TeluguTypography.fontFamily(data.fontName, ln.text);
    const content = ln.words.length
      ? ln.words
          .map((w) => {
            const lit = active && !data.isPlain && data.position >= w.start && data.position < w.end;
            return `<span style="color:${lit ? data.accentColor : active ? data.textColor : data.secondaryColor}">${escapeHtml(w.text)}</span>`;
          })
          .join(" ")
      : escapeHtml(ln.text);
    rows.push(`<div style="font-family:${font};font-size:${fs.toFixed(1)}px;font-weight:${active ? 600 : 500};line-height:${TeluguTypography.lineHeight(ln.text)};opacity:${op.toFixed(3)};transform:scale(${active ? 1 : 0.97});text-align:center;${active ? `text-shadow:0 0 22px ${AnimationMath.rgba(data.accentColor, 0.22)}` : ""}">${content}</div>`);
  }

  return {
    html: `<div style="width:90%;max-width:1160px;display:flex;flex-direction:column;align-items:center;gap:${data.fullscreen ? 18 : 11}px">${rows.join("")}</div>`,
    transitionKey: `engine-flow-${index}`,
  };
}

export function renderCinemaEngine(data: RenderStageData): StyleRenderResult {
  const index = data.currentLineIndex ?? 0;
  const start = Math.max(0, index - 2);
  const end = Math.min(data.lines.length - 1, index + 2);
  const baseFont = Math.max(18, Math.min(data.size.width * 0.052, 42)) * data.textScale;

  const rows: string[] = [];
  for (let i = start; i <= end; i++) {
    const ln = data.lines[i];
    if (!ln) continue;
    const isCurrent = i === index;
    const dist = Math.abs(i - index);
    const fs = isCurrent ? baseFont : baseFont * 0.56;
    const op = isCurrent ? 1 : Math.max(0.22, 0.56 - dist * 0.16);
    const blur = isCurrent ? 0 : dist * 0.8;
    const font = TeluguTypography.fontFamily(data.fontName, ln.text);
    const words = ln.words
      .map((w) => {
        const lit = isCurrent && !data.isPlain && data.position >= w.start && data.position < w.end;
        return `<span style="color:${lit ? data.accentColor : isCurrent ? data.textColor : data.secondaryColor}">${escapeHtml(w.text)}</span>`;
      })
      .join(" ");
    rows.push(`<div style="font-family:${font};font-size:${fs.toFixed(1)}px;font-weight:${isCurrent ? 700 : 500};line-height:${TeluguTypography.lineHeight(ln.text)};opacity:${op.toFixed(3)};filter:blur(${blur.toFixed(1)}px);transform:scale(${isCurrent ? 1.02 : 0.94});text-align:center;${isCurrent ? `text-shadow:0 0 22px ${AnimationMath.rgba(data.accentColor, 0.28)}` : ""}">${words}</div>`);
  }

  return {
    html: `<div style="width:90%;display:flex;flex-direction:column;align-items:center;gap:14px">${rows.join("")}</div>`,
    transitionKey: `engine-cinema-${index}`,
  };
}

export function renderFloatEngine(data: RenderStageData): StyleRenderResult {
  const index = data.currentLineIndex ?? 0;
  const start = Math.max(0, index - 1);
  const end = Math.min(data.lines.length - 1, index + 1);
  const rows: string[] = [];

  for (let i = start; i <= end; i++) {
    const ln = data.lines[i];
    if (!ln) continue;
    const delta = i - index;
    const active = delta === 0;
    const dx = Math.sin(data.clock * 0.42 + i * 1.7) * (active ? 10 : 20);
    const dy = delta * data.size.height * 0.19 + Math.cos(data.clock * 0.36 + i) * 6;
    const fs = Math.max(18, Math.min(data.size.width * (active ? 0.064 : 0.036), active ? 42 : 24)) * data.textScale;
    const tilt = delta * -12 + Math.sin(data.clock * 0.28) * 3.5;
    const font = TeluguTypography.fontFamily(data.fontName, ln.text);

    const wordsHtml = ln.words
      .map((w, wi) => {
        const age = data.isPlain ? 0.6 : data.position - w.start;
        const wordActive = active && !data.isPlain && data.position >= w.start && data.position < w.end;
        const arrived = active && !data.isPlain ? MotionEasing.easeOutCubic(age / 0.32) : 1;
        const blur = active && !data.isPlain ? (1 - arrived) * 7 : active ? 0 : 2.2;
        const lift = (1 - arrived) * 14 + Math.sin(data.clock * 0.8 + wi * 0.6) * 2.5;
        return `<span style="display:inline-block;font-family:${font};font-size:${fs.toFixed(1)}px;font-weight:${active ? 700 : 500};color:${wordActive ? data.accentColor : active ? data.textColor : data.secondaryColor};filter:blur(${blur.toFixed(1)}px);transform:translateY(${lift.toFixed(1)}px) scale(${wordActive ? 1.08 : 1});white-space:nowrap">${escapeHtml(w.text)}</span>`;
      })
      .join("");

    rows.push(`<div style="position:absolute;left:50%;top:50%;display:flex;align-items:center;justify-content:center;gap:${(fs * 0.25).toFixed(1)}px;padding:${active ? "12px 24px" : "6px 14px"};border-radius:999px;background:${active ? "rgba(255,255,255,0.055)" : "transparent"};border:${active ? "1px solid " + AnimationMath.rgba(data.accentColor, 0.24) : "none"};opacity:${active ? 1 : 0.34};transform:translate(-50%,-50%) translate(${dx.toFixed(1)}px, ${dy.toFixed(1)}px) perspective(800px) rotateX(${tilt.toFixed(1)}deg) scale(${active ? 1 : 0.88});box-shadow:${active ? `0 0 24px ${AnimationMath.rgba(data.accentColor, 0.22)}` : "none"}">${wordsHtml}</div>`);
  }

  return {
    html: `<div style="position:relative;width:100%;height:100%">${rows.join("")}</div>`,
    transitionKey: `engine-float-${index}`,
  };
}

export function renderPulseEngine(data: RenderStageData): StyleRenderResult {
  const line = data.currentLine ?? data.lines[0];
  let activeWord = line?.words[0];
  if (line && !data.isPlain) {
    for (const w of line.words) if (w.start <= data.position) activeWord = w;
  }
  const age = data.isPlain ? 0.5 : Math.max(0, data.position - (activeWord?.start ?? 0));
  const kick = data.isPlain ? 0 : Math.exp(-age / 0.16);
  const ringProg = data.isPlain ? 0 : MotionEasing.clamp01(age / 0.72);
  const wordText = activeWord?.text ?? line?.text ?? "";
  const fs = Math.max(28, Math.min(data.size.width * 0.095, 68)) * data.textScale;

  return {
    html: `<div style="display:flex;flex-direction:column;align-items:center;gap:12px;text-align:center;padding:0 36px">
      <div style="font-family:${TeluguTypography.fontFamily(data.fontName, wordText)};font-size:${fs.toFixed(1)}px;font-weight:900;color:${data.textColor};transform:scale(${(1 + kick * 0.16).toFixed(3)});text-shadow:0 0 26px ${AnimationMath.rgba(data.accentColor, 0.28 + kick * 0.38)}">${escapeHtml(wordText)}</div>
      ${line ? `<div style="font-family:${TeluguTypography.fontFamily(data.fontName, line.text)};font-size:${Math.max(13, Math.min(data.size.width * 0.024, 18) * data.textScale).toFixed(1)}px;color:${AnimationMath.rgba(data.secondaryColor, 0.76)};max-width:80%">${escapeHtml(line.text)}</div>` : ""}
    </div>`,
    drawCanvas(ctx, w, h) {
      const cx = w / 2;
      const cy = h / 2;
      const baseR = Math.min(w, h) * 0.16;
      for (let ring = 0; ring < 3; ring++) {
        const phase = MotionEasing.clamp01(ringProg - ring * 0.16);
        if (phase <= 0.01 || phase >= 0.99) continue;
        const r = baseR + phase * Math.min(w, h) * 0.34;
        ctx.strokeStyle = AnimationMath.rgba(data.accentColor, (1 - phase) * (0.55 - ring * 0.12));
        ctx.lineWidth = Math.max(0.8, 2.4 - ring * 0.6);
        ctx.beginPath(); ctx.arc(cx, cy, r, 0, Math.PI * 2); ctx.stroke();
      }
      const glowR = baseR * (1.25 + kick * 0.55);
      const g = ctx.createRadialGradient(cx, cy, 8, cx, cy, glowR);
      g.addColorStop(0, AnimationMath.rgba(data.accentColor, 0.24 * (0.5 + kick * 0.8)));
      g.addColorStop(1, "rgba(0,0,0,0)");
      ctx.fillStyle = g;
      ctx.beginPath(); ctx.arc(cx, cy, glowR, 0, Math.PI * 2); ctx.fill();
    },
    transitionKey: `engine-pulse-${line?.index ?? 0}`,
  };
}

export function renderMinimalEngine(data: RenderStageData): StyleRenderResult {
  const index = data.currentLineIndex ?? 0;
  const curr = data.currentLine ?? data.lines[0];
  const next = data.lines[index + 1];
  const fs = Math.max(20, Math.min(data.size.width * 0.056, 38)) * data.textScale;
  const barW = Math.min(data.size.width * 0.52, 320);

  return {
    html: `<div style="width:100%;height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:14px;padding:0 48px;position:relative">
      <div style="font-family:${TeluguTypography.fontFamily(data.fontName, curr?.text ?? "")};font-size:${fs.toFixed(1)}px;font-weight:600;color:${data.textColor};text-align:center;line-height:${TeluguTypography.lineHeight(curr?.text ?? "")}">${escapeHtml(curr?.text ?? "")}</div>
      ${next && !data.isPlain ? `<div style="font-family:${TeluguTypography.fontFamily(data.fontName, next.text)};font-size:${(fs * 0.56).toFixed(1)}px;color:${AnimationMath.rgba(data.secondaryColor, 0.46)};text-align:center;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:90%">${escapeHtml(next.text)}</div>` : ""}
      <div style="position:absolute;bottom:26px;width:${barW.toFixed(0)}px;height:2px;border-radius:2px;background:rgba(255,255,255,0.1);overflow:hidden">
        <div style="height:100%;width:${(MotionEasing.clamp01(data.progress) * 100).toFixed(2)}%;background:${AnimationMath.rgba(data.accentColor, 0.85)}"></div>
      </div>
    </div>`,
    transitionKey: `engine-minimal-${index}`,
  };
}
