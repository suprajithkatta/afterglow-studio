// Exact port of MotionParticleLayer (all 8 ParticleBehavior modes),
// AmbientParticleField, and FilmGrainOverlay from MotionPrimitives.swift.

import { AnimationMath, MotionEasing } from "./math";

export type ParticleBehavior =
  | "attraction"
  | "repulsion"
  | "gravity"
  | "turbulence"
  | "orbital"
  | "trails"
  | "collisionBounce"
  | "dissolve";

export function drawMotionParticles(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  opts: {
    clock: number;
    lineIndex: number;
    progress: number;
    exitProgress: number;
    accent: string;
    primary: string;
    count: number;
    energy: number;
    behavior: ParticleBehavior;
    opacity?: number;
  },
): void {
  const safeCount = Math.max(12, Math.min(opts.count, 180));
  const cx = width * 0.5;
  const cy = height * 0.5;
  const minDim = Math.min(width, height);
  const globalAlpha = opts.opacity ?? 1.0;

  ctx.save();
  ctx.globalAlpha = MotionEasing.clamp01(globalAlpha);

  for (let i = 0; i < safeCount; i++) {
    const s1 = AnimationMath.seeded(opts.lineIndex * 73 + i, 1);
    const s2 = AnimationMath.seeded(opts.lineIndex * 73 + i, 2);
    const s3 = AnimationMath.seeded(opts.lineIndex * 73 + i, 3);
    const s4 = AnimationMath.seeded(opts.lineIndex * 73 + i, 4);

    let x = cx;
    let y = cy;
    let radius = 1.4 + s4 * 3.0 * (0.75 + opts.energy * 0.55);
    let alpha = (0.18 + 0.45 * s3) * (1 - opts.exitProgress * 0.72);
    const color = i % 3 === 0 ? opts.accent : opts.primary;

    switch (opts.behavior) {
      case "attraction": {
        const angle = s1 * Math.PI * 2 + opts.clock * (0.15 + s2 * 0.25);
        const startR = minDim * (0.34 + s3 * 0.34);
        const targetR = minDim * (0.04 + s2 * 0.16);
        const pull = MotionEasing.easeOutExpo(opts.progress);
        const r = startR + (targetR - startR) * pull + opts.exitProgress * startR * 0.65;
        x = cx + Math.cos(angle) * r * 1.4;
        y = cy + Math.sin(angle) * r * 0.72;
        break;
      }
      case "repulsion": {
        const angle = s1 * Math.PI * 2;
        const r = minDim * (0.08 + MotionEasing.easeOutCubic(opts.progress) * (0.28 + s2 * 0.36) * (0.8 + opts.energy * 0.4));
        x = cx + Math.cos(angle) * r * 1.3;
        y = cy + Math.sin(angle) * r * 0.85;
        break;
      }
      case "gravity": {
        const t = ((opts.clock * (0.12 + s2 * 0.14) + s1) % 1 + 1) % 1;
        x = width * (0.08 + 0.84 * s3) + Math.sin(opts.clock * 0.7 + i) * 12;
        y = height * (t * t);
        alpha *= 1 - Math.abs(t - 0.5) * 1.6;
        break;
      }
      case "turbulence": {
        const bx = width * (0.06 + 0.88 * s1);
        const by = height * (0.08 + 0.84 * s2);
        x = bx + Math.sin(opts.clock * (0.45 + s3 * 0.4) + by * 0.012) * 34 * (0.6 + opts.energy);
        y = by + Math.cos(opts.clock * (0.38 + s4 * 0.35) + bx * 0.01) * 28 * (0.6 + opts.energy);
        break;
      }
      case "orbital": {
        const orbitR = minDim * (0.14 + s2 * 0.38);
        const speed = (s1 > 0.5 ? 1 : -1) * (0.18 + s3 * 0.35);
        const angle = s4 * Math.PI * 2 + opts.clock * speed;
        x = cx + Math.cos(angle) * orbitR * 1.48;
        y = cy + Math.sin(angle) * orbitR * 0.62;
        break;
      }
      case "trails": {
        const t = ((opts.clock * (0.16 + s2 * 0.18) + s1) % 1 + 1) % 1;
        const startY = height * (0.10 + 0.80 * s3);
        x = width * (t * 1.15 - 0.08);
        y = startY + Math.sin(t * Math.PI * 2 + s4 * 6) * 26;
        ctx.strokeStyle = AnimationMath.rgba(color, alpha * 0.55);
        ctx.lineWidth = Math.max(0.8, radius * 0.45);
        ctx.beginPath();
        ctx.moveTo(x - (18 + 30 * s4), y);
        ctx.lineTo(x, y);
        ctx.stroke();
        break;
      }
      case "collisionBounce": {
        const t = ((opts.clock * (0.35 + s2 * 0.35) + s1) % 1 + 1) % 1;
        x = width * (0.10 + 0.80 * s3);
        const bounce = Math.abs(Math.sin(t * Math.PI * 2.5));
        y = height * (0.88 - bounce * (0.28 + s4 * 0.34));
        break;
      }
      case "dissolve": {
        const lift = (opts.progress * 0.25 + opts.exitProgress * 0.85) * (0.6 + s3 * 0.7);
        x = width * (0.18 + 0.64 * s1) + Math.sin(opts.clock * 0.9 + i) * 22 * lift + lift * 60 * (s2 - 0.35);
        y = height * (0.38 + 0.26 * s2) - lift * height * 0.36;
        radius *= Math.max(0.35, 1 - lift * 0.45);
        alpha = (0.25 + 0.55 * s4) * Math.max(0, 1 - opts.exitProgress * 0.65);
        break;
      }
    }

    ctx.fillStyle = AnimationMath.rgba(color, alpha);
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();
  }

  ctx.restore();
}

export function drawAmbientParticles(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  clock: number,
  accent: string,
  intensity: number,
  beatPulse: number,
  count = 34,
): void {
  drawMotionParticles(ctx, width, height, {
    clock: clock * 0.5,
    lineIndex: 99,
    progress: 0.5,
    exitProgress: 0,
    accent,
    primary: "#ffffff",
    count,
    energy: intensity * 0.6 + beatPulse * 0.4,
    behavior: "turbulence",
    opacity: 0.45,
  });
}

export function drawFilmGrain(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  clock: number,
  opacity = 0.035,
): void {
  const step = Math.max(20, Math.floor(Math.min(width, height) / 18));
  const tick = Math.floor(clock * 24);
  ctx.save();
  ctx.globalAlpha = opacity;
  for (let i = 0; i < 160; i++) {
    const x = AnimationMath.seeded(tick + i * 17, 1) * width;
    const y = AnimationMath.seeded(tick + i * 17, 2) * height;
    const sz = 1 + (i % 3) * (step / 28);
    ctx.fillStyle = i % 2 === 0 ? "#ffffff" : "#000000";
    ctx.fillRect(x, y, sz, sz);
  }
  ctx.restore();
}
