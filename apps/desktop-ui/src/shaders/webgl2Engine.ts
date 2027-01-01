import type { AudioFrame } from "../types";
import { buildFragmentSource, FULLSCREEN_VERT_SRC, METAL_SHADER_MODES } from "./metalShaders";

export interface CompiledModeStatus {
  id: number;
  key: string;
  name: string;
  ok: boolean;
  error: string | null;
}

export interface EngineUniforms {
  accent: [number, number, number];
  secondary: [number, number, number];
  background: [number, number, number];
  intensity: number;
  complexity: number;
  lineProgress: number;
}

interface ModeProgram {
  program: WebGLProgram;
  locs: {
    time: WebGLUniformLocation | null;
    res: WebGLUniformLocation | null;
    rms: WebGLUniformLocation | null;
    bass: WebGLUniformLocation | null;
    mid: WebGLUniformLocation | null;
    high: WebGLUniformLocation | null;
    beat: WebGLUniformLocation | null;
    transient: WebGLUniformLocation | null;
    spectrum: WebGLUniformLocation | null;
    intensity: WebGLUniformLocation | null;
    complexity: WebGLUniformLocation | null;
    lineProgress: WebGLUniformLocation | null;
    accent: WebGLUniformLocation | null;
    secondary: WebGLUniformLocation | null;
    bg: WebGLUniformLocation | null;
  };
}

export const NEUTRAL_AUDIO_FRAME: AudioFrame = {
  rms: 0,
  peak: 0,
  bass: 0,
  mid: 0,
  high: 0,
  spectralFlux: 0,
  transient: 0,
  beatIntensity: 0,
  vocalPresence: 0,
  isSilent: true,
  isLiveSignal: false,
  spectrum: new Array(16).fill(0),
};

export interface FrameStats {
  count: number;
  avgMs: number;
  p50Ms: number;
  p95Ms: number;
  maxMs: number;
  avgFps: number;
  p95Fps: number;
}

export interface AdaptiveScaleEvent {
  frameIndex: number;
  prevScale: number;
  nextScale: number;
  windowAvgMs: number;
  reason: "sustained-slow" | "sustained-fast" | "reset" | "disabled";
}

export interface RenderMetrics {
  logicalWidth: number;
  logicalHeight: number;
  drawingWidth: number;
  drawingHeight: number;
  baseDpr: number;
  dprScale: number;
  effectiveDpr: number;
  adaptiveDprEnabled: boolean;
}

export interface ContextLossResult {
  ok: boolean;
  failureReason: string | null;
  lostSupported: boolean;
  wasRunningBeforeLoss: boolean;
  lostFired: boolean;
  restoredFired: boolean;
  eventOrder: string[];
  lostAtMs: number | null;
  restoredAtMs: number | null;
  contextLostDuringLoss: boolean;
  rafPausedDuringLoss: boolean;
  contextLostAfterRestore: boolean;
  programsAfterRestore: number;
  expectedPrograms: number;
  loopResumed: boolean;
  postRestoreRafTicks: number;
  renderAfterRestoreOk: boolean;
  glErrorAfterRestore: number;
  samplePixelRgba: [number, number, number, number] | null;
}

export interface UploadedUniformState {
  time: number;
  res: [number, number];
  rms: number;
  bass: number;
  mid: number;
  high: number;
  beat: number;
  transient: number;
  spectrum: number[];
  intensity: number;
  complexity: number;
  lineProgress: number;
  accent: [number, number, number];
  secondary: [number, number, number];
  bg: [number, number, number];
}

export const ADAPTIVE_DPR_CONFIG = {
  minScale: 0.75,
  maxScale: 1.0,
  step: 0.125,
  windowFrames: 30,
  slowFrameMs: 18.5,
  fastFrameMs: 11.5,
  fastWindowsToRecover: 2,
  cooldownFrames: 45,
} as const;

function runtimeDeviceDpr(): number {
  return typeof window === "undefined" ? 1 : window.devicePixelRatio || 1;
}

export class AfterglowWebGL2Engine<T extends HTMLCanvasElement | OffscreenCanvas = HTMLCanvasElement> {
  readonly canvas: T;
  private gl: WebGL2RenderingContext | null = null;
  private programs = new Map<number, ModeProgram>();
  private compileStatuses: CompiledModeStatus[] = [];
  private activeMode = 0;
  private rafId: number | null = null;
  private running = false;
  private disposed = false;
  private contextLost = false;
  private resizeObserver: ResizeObserver | null = null;
  private audio: AudioFrame = NEUTRAL_AUDIO_FRAME;
  private spectrumBuf = new Float32Array(16);
  private uniforms: EngineUniforms = {
    accent: [0.73, 0.95, 0.42],
    secondary: [0.45, 0.5, 0.58],
    background: [0.04, 0.044, 0.05],
    intensity: 1.0,
    complexity: 1.0,
    lineProgress: 0.5,
  };
  private dprCap = 1.0;
  private adaptiveDprEnabled = false;
  private currentDprScale = 1.0;
  private logicalWidth: number | null = null;
  private logicalHeight: number | null = null;
  private recentFrameMs: number[] = [];
  private consecutiveFastWindows = 0;
  private adaptiveCooldownFrames = 0;
  private adaptiveFrameIndex = 0;
  private scaleEvents: AdaptiveScaleEvent[] = [];
  private lastTickMs = 0;
  private elapsedSecs = 0;
  private loopFrameCounter = 0;
  private wasRunningBeforeContextLoss = false;
  private lastUniformState: UploadedUniformState | null = null;
  private onContextLostBound: (ev: Event) => void;
  private onContextRestoredBound: () => void;
  vendor = "unknown";
  renderer = "unknown";
  onStatusChange?: (msg: string) => void;

  constructor(
    canvas: T,
    options?: {
      preserveDrawingBuffer?: boolean;
      adaptiveDpr?: boolean;
      dprCap?: number;
    },
  ) {
    this.canvas = canvas;
    this.adaptiveDprEnabled = options?.adaptiveDpr ?? false;
    this.dprCap = options?.dprCap ?? runtimeDeviceDpr();

    this.onContextLostBound = (ev: Event) => {
      ev.preventDefault();
      if (this.disposed) return;
      this.contextLost = true;
      this.wasRunningBeforeContextLoss = this.running;
      if (this.rafId !== null) {
        cancelAnimationFrame(this.rafId);
        this.rafId = null;
      }
      this.onStatusChange?.("WebGL2 context lost");
    };
    this.onContextRestoredBound = () => {
      if (this.disposed) return;
      this.contextLost = false;
      // Do NOT call gl.deleteProgram on invalidated pre-loss handles; clear map first.
      this.programs.clear();
      this.compileAllPrograms();
      this.resizeToDisplay();
      this.onStatusChange?.("WebGL2 context restored");
      if (this.wasRunningBeforeContextLoss && this.running) {
        this.wasRunningBeforeContextLoss = false;
        this.lastTickMs = performance.now();
        this.scheduleLoop();
      }
    };

    canvas.addEventListener("webglcontextlost", this.onContextLostBound);
    canvas.addEventListener("webglcontextrestored", this.onContextRestoredBound);

    // Both HTMLCanvasElement and OffscreenCanvas expose this exact overload.
    // Use an explicit structural signature so worker builds preserve its type.
    const target = canvas as {
      getContext(type: "webgl2", options: WebGLContextAttributes): WebGL2RenderingContext | null;
    };
    const gl = target.getContext("webgl2", {
      antialias: false,
      alpha: false,
      depth: false,
      stencil: false,
      powerPreference: "high-performance",
      preserveDrawingBuffer: options?.preserveDrawingBuffer ?? false,
    });
    if (!gl) {
      this.compileStatuses = METAL_SHADER_MODES.map((m) => ({
        id: m.id,
        key: m.key,
        name: m.name,
        ok: false,
        error: "WebGL2 context unavailable",
      }));
      return;
    }

    this.gl = gl;
    const dbg = gl.getExtension("WEBGL_debug_renderer_info");
    this.vendor = dbg ? String(gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL)) : String(gl.getParameter(gl.VENDOR));
    this.renderer = dbg ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL)) : String(gl.getParameter(gl.RENDERER));

    this.compileAllPrograms();
    this.resizeToDisplay();

    if (typeof ResizeObserver !== "undefined" && "getBoundingClientRect" in canvas) {
      this.resizeObserver = new ResizeObserver(() => this.resizeToDisplay());
      this.resizeObserver.observe(canvas as HTMLCanvasElement);
    }
  }

  get isReady(): boolean {
    return this.gl !== null && !this.contextLost && !this.gl.isContextLost() && this.programs.size > 0;
  }

  getCompileStatuses(): CompiledModeStatus[] {
    return [...this.compileStatuses];
  }

  getMode(): number {
    return this.activeMode;
  }

  getDprScale(): number {
    return this.currentDprScale;
  }

  getScaleEvents(): AdaptiveScaleEvent[] {
    return [...this.scaleEvents];
  }

  getLastUniformState(): UploadedUniformState | null {
    return this.lastUniformState
      ? {
          ...this.lastUniformState,
          res: [...this.lastUniformState.res] as [number, number],
          spectrum: [...this.lastUniformState.spectrum],
          accent: [...this.lastUniformState.accent] as [number, number, number],
          secondary: [...this.lastUniformState.secondary] as [number, number, number],
          bg: [...this.lastUniformState.bg] as [number, number, number],
        }
      : null;
  }

  private displayRect(): { width: number; height: number } {
    return "getBoundingClientRect" in this.canvas
      ? (this.canvas as HTMLCanvasElement).getBoundingClientRect()
      : { width: this.canvas.width, height: this.canvas.height };
  }

  getRenderMetrics(): RenderMetrics {
    const baseDpr = Math.min(this.dprCap, runtimeDeviceDpr());
    const rect = this.displayRect();
    const lw = this.logicalWidth ?? Math.max(1, rect.width || this.canvas.width);
    const lh = this.logicalHeight ?? Math.max(1, rect.height || this.canvas.height);
    return {
      logicalWidth: lw,
      logicalHeight: lh,
      drawingWidth: this.canvas.width,
      drawingHeight: this.canvas.height,
      baseDpr: +baseDpr.toFixed(3),
      dprScale: +this.currentDprScale.toFixed(3),
      effectiveDpr: +(baseDpr * this.currentDprScale).toFixed(3),
      adaptiveDprEnabled: this.adaptiveDprEnabled,
    };
  }

  setMode(modeId: number): void {
    if (this.programs.has(modeId)) {
      this.activeMode = modeId;
    }
  }

  setAudioFrame(frame: AudioFrame): void {
    this.audio = frame;
    for (let i = 0; i < 16; i++) {
      const v = frame.spectrum[i] ?? 0;
      this.spectrumBuf[i] = Number.isFinite(v) ? v : 0;
    }
  }

  setUniforms(patch: Partial<EngineUniforms>): void {
    this.uniforms = { ...this.uniforms, ...patch };
  }

  resetAdaptiveDpr(targetScale: number = ADAPTIVE_DPR_CONFIG.maxScale, clearEvents = true): void {
    const prev = this.currentDprScale;
    this.currentDprScale = Math.max(
      ADAPTIVE_DPR_CONFIG.minScale,
      Math.min(ADAPTIVE_DPR_CONFIG.maxScale, targetScale),
    );
    this.recentFrameMs.length = 0;
    this.consecutiveFastWindows = 0;
    this.adaptiveCooldownFrames = 0;
    if (clearEvents) {
      this.adaptiveFrameIndex = 0;
      this.scaleEvents.length = 0;
    } else if (prev !== this.currentDprScale) {
      this.recordScaleEvent(prev, this.currentDprScale, 0, "reset");
    }
    this.resizeToDisplay(this.logicalWidth ?? undefined, this.logicalHeight ?? undefined);
  }

  setAdaptiveDpr(enabled: boolean): void {
    this.adaptiveDprEnabled = enabled;
    this.recentFrameMs.length = 0;
    this.consecutiveFastWindows = 0;
    this.adaptiveCooldownFrames = 0;
    if (!enabled) {
      const prev = this.currentDprScale;
      this.currentDprScale = ADAPTIVE_DPR_CONFIG.maxScale;
      if (prev !== this.currentDprScale) {
        this.recordScaleEvent(prev, this.currentDprScale, 0, "disabled");
      }
      this.resizeToDisplay(this.logicalWidth ?? undefined, this.logicalHeight ?? undefined);
    }
  }

  private recordScaleEvent(
    prevScale: number,
    nextScale: number,
    windowAvgMs: number,
    reason: AdaptiveScaleEvent["reason"],
  ): void {
    this.scaleEvents.push({
      frameIndex: this.adaptiveFrameIndex,
      prevScale: +prevScale.toFixed(3),
      nextScale: +nextScale.toFixed(3),
      windowAvgMs: +windowAvgMs.toFixed(3),
      reason,
    });
    if (this.scaleEvents.length > 64) {
      this.scaleEvents.shift();
    }
  }

  /** Evaluates one frame interval against the sustained-load + hysteresis DPR controller. */
  stepAdaptiveDpr(dtMs: number): boolean {
    if (!this.adaptiveDprEnabled || !Number.isFinite(dtMs) || dtMs <= 0) return false;
    this.adaptiveFrameIndex++;
    if (this.adaptiveCooldownFrames > 0) {
      this.adaptiveCooldownFrames--;
      return false;
    }
    this.recentFrameMs.push(dtMs);
    if (this.recentFrameMs.length < ADAPTIVE_DPR_CONFIG.windowFrames) return false;

    const avg = this.recentFrameMs.reduce((a, b) => a + b, 0) / this.recentFrameMs.length;
    this.recentFrameMs.length = 0;

    if (avg > ADAPTIVE_DPR_CONFIG.slowFrameMs) {
      this.consecutiveFastWindows = 0;
      if (this.currentDprScale > ADAPTIVE_DPR_CONFIG.minScale) {
        const prev = this.currentDprScale;
        this.currentDprScale = Math.max(
          ADAPTIVE_DPR_CONFIG.minScale,
          +(this.currentDprScale - ADAPTIVE_DPR_CONFIG.step).toFixed(3),
        );
        this.adaptiveCooldownFrames = ADAPTIVE_DPR_CONFIG.cooldownFrames;
        this.recordScaleEvent(prev, this.currentDprScale, avg, "sustained-slow");
        this.resizeToDisplay(this.logicalWidth ?? undefined, this.logicalHeight ?? undefined);
        this.onStatusChange?.(`Adaptive DPR -> ${this.currentDprScale.toFixed(2)}x`);
        return true;
      }
      return false;
    }

    if (avg < ADAPTIVE_DPR_CONFIG.fastFrameMs) {
      if (this.currentDprScale < ADAPTIVE_DPR_CONFIG.maxScale) {
        this.consecutiveFastWindows++;
        if (this.consecutiveFastWindows >= ADAPTIVE_DPR_CONFIG.fastWindowsToRecover) {
          this.consecutiveFastWindows = 0;
          const prev = this.currentDprScale;
          this.currentDprScale = Math.min(
            ADAPTIVE_DPR_CONFIG.maxScale,
            +(this.currentDprScale + ADAPTIVE_DPR_CONFIG.step).toFixed(3),
          );
          this.adaptiveCooldownFrames = ADAPTIVE_DPR_CONFIG.cooldownFrames;
          this.recordScaleEvent(prev, this.currentDprScale, avg, "sustained-fast");
          this.resizeToDisplay(this.logicalWidth ?? undefined, this.logicalHeight ?? undefined);
          this.onStatusChange?.(`Adaptive DPR -> ${this.currentDprScale.toFixed(2)}x`);
          return true;
        }
      }
      return false;
    }

    // Deadband between fastFrameMs and slowFrameMs prevents oscillation.
    this.consecutiveFastWindows = 0;
    return false;
  }

  private compileShader(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader {
    const sh = gl.createShader(type);
    if (!sh) throw new Error("createShader returned null");
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      const log = gl.getShaderInfoLog(sh) || "Unknown shader compile error";
      gl.deleteShader(sh);
      throw new Error(log);
    }
    return sh;
  }

  private compileAllPrograms(): void {
    const gl = this.gl;
    if (!gl) return;
    this.disposePrograms();
    this.compileStatuses = [];

    let vert: WebGLShader;
    try {
      vert = this.compileShader(gl, gl.VERTEX_SHADER, FULLSCREEN_VERT_SRC);
    } catch (err) {
      const msg = `Vertex shader compile error: ${String(err)}`;
      this.compileStatuses = METAL_SHADER_MODES.map((m) => ({
        id: m.id,
        key: m.key,
        name: m.name,
        ok: false,
        error: msg,
      }));
      return;
    }

    for (const mode of METAL_SHADER_MODES) {
      try {
        const frag = this.compileShader(gl, gl.FRAGMENT_SHADER, buildFragmentSource(mode.fragmentBody));
        const program = gl.createProgram();
        if (!program) throw new Error("createProgram returned null");
        gl.attachShader(program, vert);
        gl.attachShader(program, frag);
        gl.linkProgram(program);
        gl.deleteShader(frag);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
          const log = gl.getProgramInfoLog(program) || "Unknown program link error";
          gl.deleteProgram(program);
          throw new Error(log);
        }
        this.programs.set(mode.id, {
          program,
          locs: {
            time: gl.getUniformLocation(program, "uTime"),
            res: gl.getUniformLocation(program, "uRes"),
            rms: gl.getUniformLocation(program, "uRms"),
            bass: gl.getUniformLocation(program, "uBass"),
            mid: gl.getUniformLocation(program, "uMid"),
            high: gl.getUniformLocation(program, "uHigh"),
            beat: gl.getUniformLocation(program, "uBeat"),
            transient: gl.getUniformLocation(program, "uTransient"),
            spectrum: gl.getUniformLocation(program, "uSpectrum[0]"),
            intensity: gl.getUniformLocation(program, "uIntensity"),
            complexity: gl.getUniformLocation(program, "uComplexity"),
            lineProgress: gl.getUniformLocation(program, "uLineProgress"),
            accent: gl.getUniformLocation(program, "uAccent"),
            secondary: gl.getUniformLocation(program, "uSecondary"),
            bg: gl.getUniformLocation(program, "uBg"),
          },
        });
        this.compileStatuses.push({
          id: mode.id,
          key: mode.key,
          name: mode.name,
          ok: true,
          error: null,
        });
      } catch (err) {
        this.compileStatuses.push({
          id: mode.id,
          key: mode.key,
          name: mode.name,
          ok: false,
          error: String(err),
        });
      }
    }

    gl.deleteShader(vert);
  }

  resizeToDisplay(explicitWidth?: number, explicitHeight?: number, applyAdaptiveScale = true): void {
    const gl = this.gl;
    if (!gl) return;
    if (explicitWidth !== undefined && explicitHeight !== undefined) {
      this.logicalWidth = Math.max(2, Math.floor(explicitWidth));
      this.logicalHeight = Math.max(2, Math.floor(explicitHeight));
      const scale = applyAdaptiveScale && this.adaptiveDprEnabled ? this.currentDprScale : 1.0;
      const w = Math.max(2, Math.floor(this.logicalWidth * scale));
      const h = Math.max(2, Math.floor(this.logicalHeight * scale));
      if (this.canvas.width !== w || this.canvas.height !== h) {
        this.canvas.width = w;
        this.canvas.height = h;
      }
      gl.viewport(0, 0, w, h);
      return;
    }

    if (this.logicalWidth !== null && this.logicalHeight !== null) {
      const scale = applyAdaptiveScale && this.adaptiveDprEnabled ? this.currentDprScale : 1.0;
      const w = Math.max(2, Math.floor(this.logicalWidth * scale));
      const h = Math.max(2, Math.floor(this.logicalHeight * scale));
      if (this.canvas.width !== w || this.canvas.height !== h) {
        this.canvas.width = w;
        this.canvas.height = h;
      }
      gl.viewport(0, 0, w, h);
      return;
    }

    const rect = this.displayRect();
    const dpr = Math.min(this.dprCap, runtimeDeviceDpr()) * this.currentDprScale;
    const w = Math.max(2, Math.floor(rect.width * dpr));
    const h = Math.max(2, Math.floor(rect.height * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
  }

  clearPinnedLogicalSize(): void {
    this.logicalWidth = null;
    this.logicalHeight = null;
    this.resizeToDisplay();
  }

  renderAt(timeSecs: number, modeId = this.activeMode, forceFinish = false): void {
    const gl = this.gl;
    if (!gl || this.contextLost) return;
    const mp = this.programs.get(modeId) ?? this.programs.get(0);
    if (!mp) return;

    const w = Math.max(1, this.canvas.width);
    const h = Math.max(1, this.canvas.height);
    gl.viewport(0, 0, w, h);
    gl.useProgram(mp.program);

    const { locs } = mp;
    const t = ((timeSecs % 3600) + 3600) % 3600;
    gl.uniform1f(locs.time, t);
    gl.uniform2f(locs.res, w, h);
    gl.uniform1f(locs.rms, this.audio.rms);
    gl.uniform1f(locs.bass, this.audio.bass);
    gl.uniform1f(locs.mid, this.audio.mid);
    gl.uniform1f(locs.high, this.audio.high);
    gl.uniform1f(locs.beat, this.audio.beatIntensity);
    gl.uniform1f(locs.transient, this.audio.transient);
    if (locs.spectrum) gl.uniform1fv(locs.spectrum, this.spectrumBuf);
    gl.uniform1f(locs.intensity, this.uniforms.intensity);
    gl.uniform1f(locs.complexity, this.uniforms.complexity);
    gl.uniform1f(locs.lineProgress, this.uniforms.lineProgress);
    gl.uniform3f(locs.accent, this.uniforms.accent[0], this.uniforms.accent[1], this.uniforms.accent[2]);
    gl.uniform3f(locs.secondary, this.uniforms.secondary[0], this.uniforms.secondary[1], this.uniforms.secondary[2]);
    gl.uniform3f(locs.bg, this.uniforms.background[0], this.uniforms.background[1], this.uniforms.background[2]);

    this.lastUniformState = {
      time: t,
      res: [w, h],
      rms: this.audio.rms,
      bass: this.audio.bass,
      mid: this.audio.mid,
      high: this.audio.high,
      beat: this.audio.beatIntensity,
      transient: this.audio.transient,
      spectrum: Array.from(this.spectrumBuf),
      intensity: this.uniforms.intensity,
      complexity: this.uniforms.complexity,
      lineProgress: this.uniforms.lineProgress,
      accent: [...this.uniforms.accent] as [number, number, number],
      secondary: [...this.uniforms.secondary] as [number, number, number],
      bg: [...this.uniforms.background] as [number, number, number],
    };

    gl.drawArrays(gl.TRIANGLES, 0, 3);
    if (forceFinish) gl.finish();
  }

  readCenterPixel(): [number, number, number, number] | null {
    const gl = this.gl;
    if (!gl || this.contextLost) return null;
    const px = new Uint8Array(4);
    const x = Math.floor(this.canvas.width / 2);
    const y = Math.floor(this.canvas.height / 2);
    gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
    return [px[0], px[1], px[2], px[3]];
  }

  readFrameRgba(): Uint8Array | null {
    const gl = this.gl;
    if (!gl || this.contextLost) return null;
    const w = this.canvas.width;
    const h = this.canvas.height;
    const buf = new Uint8Array(w * h * 4);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, buf);
    return buf;
  }

  start(): void {
    if (this.disposed || this.running) return;
    this.running = true;
    this.lastTickMs = performance.now();
    this.scheduleLoop();
  }

  private scheduleLoop(): void {
    if (this.disposed || !this.running || this.contextLost) return;
    this.rafId = requestAnimationFrame((now) => {
      if (!this.running || this.disposed || this.contextLost) return;
      const dtMs = now - this.lastTickMs;
      this.lastTickMs = now;
      this.elapsedSecs += Math.min(0.1, Math.max(0.0, dtMs * 0.001));
      this.renderAt(this.elapsedSecs, this.activeMode, false);
      this.loopFrameCounter++;
      this.stepAdaptiveDpr(dtMs);
      this.scheduleLoop();
    });
  }

  stop(): void {
    this.running = false;
    this.wasRunningBeforeContextLoss = false;
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  async benchmarkMode(
    modeId: number,
    width: number,
    height: number,
    frames = 45,
    options?: {
      applyAdaptiveDpr?: boolean;
      adaptWarmupFrames?: number;
    },
  ): Promise<FrameStats & { metrics: RenderMetrics; scaleEvents: AdaptiveScaleEvent[] }> {
    const applyAdaptive = options?.applyAdaptiveDpr ?? false;
    this.resizeToDisplay(width, height, applyAdaptive);
    // Warmup 4 frames
    for (let i = 0; i < 4; i++) {
      this.renderAt(2.5 + i * 0.016, modeId, true);
    }

    const startEventCount = this.scaleEvents.length;
    if (applyAdaptive && (options?.adaptWarmupFrames ?? 0) > 0) {
      const warmupLimit = options?.adaptWarmupFrames ?? 0;
      let lastWarm = performance.now();
      await new Promise<void>((resolve) => {
        let i = 0;
        const warmStep = (now: number) => {
          this.renderAt(2.5 + i * 0.016, modeId, true);
          const dt = now - lastWarm;
          lastWarm = now;
          this.stepAdaptiveDpr(dt);
          i++;
          if (i < warmupLimit) {
            requestAnimationFrame(warmStep);
          } else {
            resolve();
          }
        };
        requestAnimationFrame(warmStep);
      });
    }

    const samples: number[] = [];
    let last = performance.now();
    await new Promise<void>((resolve) => {
      let i = 0;
      const step = (now: number) => {
        this.renderAt(2.5 + i * 0.016, modeId, true);
        const dt = now - last;
        samples.push(dt);
        last = now;
        if (applyAdaptive) this.stepAdaptiveDpr(dt);
        i++;
        if (i < frames) {
          requestAnimationFrame(step);
        } else {
          resolve();
        }
      };
      requestAnimationFrame(step);
    });
    const sorted = [...samples].sort((a, b) => a - b);
    const avgMs = samples.reduce((a, b) => a + b, 0) / samples.length;
    const p = (q: number) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
    const p50Ms = p(0.5);
    const p95Ms = p(0.95);
    return {
      count: samples.length,
      avgMs: +avgMs.toFixed(3),
      p50Ms: +p50Ms.toFixed(3),
      p95Ms: +p95Ms.toFixed(3),
      maxMs: +sorted[sorted.length - 1].toFixed(3),
      avgFps: +(1000 / Math.max(0.01, avgMs)).toFixed(2),
      p95Fps: +(1000 / Math.max(0.01, p95Ms)).toFixed(2),
      metrics: this.getRenderMetrics(),
      scaleEvents: this.scaleEvents.slice(startEventCount),
    };
  }

  async testContextLossCycle(timeoutMs = 4000): Promise<ContextLossResult> {
    const gl = this.gl;
    const expectedPrograms = METAL_SHADER_MODES.length;
    const baseFail = (reason: string, lostSupported: boolean): ContextLossResult => ({
      ok: false,
      failureReason: reason,
      lostSupported,
      wasRunningBeforeLoss: this.running,
      lostFired: false,
      restoredFired: false,
      eventOrder: [],
      lostAtMs: null,
      restoredAtMs: null,
      contextLostDuringLoss: false,
      rafPausedDuringLoss: false,
      contextLostAfterRestore: this.contextLost,
      programsAfterRestore: this.compileStatuses.filter((s) => s.ok).length,
      expectedPrograms,
      loopResumed: false,
      postRestoreRafTicks: 0,
      renderAfterRestoreOk: false,
      glErrorAfterRestore: -1,
      samplePixelRgba: null,
    });

    if (!gl) return baseFail("WebGL2 context unavailable", false);
    const ext = gl.getExtension("WEBGL_lose_context");
    if (!ext) return baseFail("WEBGL_lose_context extension unavailable", false);

    const wasRunningBeforeLoss = this.running;
    const eventOrder: string[] = [];
    let lostFired = false;
    let restoredFired = false;
    let lostAtMs: number | null = null;
    let restoredAtMs: number | null = null;
    const t0 = performance.now();

    const waitForEvent = (eventName: "webglcontextlost" | "webglcontextrestored"): Promise<boolean> =>
      new Promise((resolve) => {
        let settled = false;
        const timer = globalThis.setTimeout(() => {
          if (settled) return;
          settled = true;
          this.canvas.removeEventListener(eventName, handler);
          resolve(false);
        }, timeoutMs);
        const handler = () => {
          if (settled) return;
          settled = true;
          globalThis.clearTimeout(timer);
          eventOrder.push(eventName);
          const rel = +(performance.now() - t0).toFixed(2);
          if (eventName === "webglcontextlost") {
            lostFired = true;
            lostAtMs = rel;
          } else {
            restoredFired = true;
            restoredAtMs = rel;
          }
          resolve(true);
        };
        this.canvas.addEventListener(eventName, handler, { once: true });
      });

    // 1. Trigger loss and await real async webglcontextlost event.
    const lostPromise = waitForEvent("webglcontextlost");
    ext.loseContext();
    const gotLost = await lostPromise;
    await new Promise((r) => globalThis.setTimeout(r, 0));

    const contextLostDuringLoss = this.contextLost && gl.isContextLost();
    const rafPausedDuringLoss = this.rafId === null;

    if (!gotLost) {
      return {
        ...baseFail(`Timed out after ${timeoutMs} ms waiting for webglcontextlost`, true),
        wasRunningBeforeLoss,
        eventOrder,
        lostFired,
        lostAtMs,
        contextLostDuringLoss,
        rafPausedDuringLoss,
      };
    }

    // 2. Trigger restore and await real async webglcontextrestored event.
    const ticksBeforeRestore = this.loopFrameCounter;
    const restoredPromise = waitForEvent("webglcontextrestored");
    ext.restoreContext();
    const gotRestored = await restoredPromise;
    await new Promise((r) => globalThis.setTimeout(r, 0));

    const programsAfterRestore = this.compileStatuses.filter((s) => s.ok).length;
    const contextLostAfterRestore = this.contextLost || gl.isContextLost();

    if (!gotRestored) {
      return {
        ...baseFail(`Timed out after ${timeoutMs} ms waiting for webglcontextrestored`, true),
        wasRunningBeforeLoss,
        eventOrder,
        lostFired,
        restoredFired,
        lostAtMs,
        restoredAtMs,
        contextLostDuringLoss,
        rafPausedDuringLoss,
        contextLostAfterRestore,
        programsAfterRestore,
      };
    }

    // 3. Verify rendering loop actually resumes if it was running before loss.
    let postRestoreRafTicks = 0;
    if (wasRunningBeforeLoss) {
      const deadline = performance.now() + timeoutMs;
      while (performance.now() < deadline) {
        postRestoreRafTicks = this.loopFrameCounter - ticksBeforeRestore;
        if (postRestoreRafTicks >= 2) break;
        await new Promise((r) => globalThis.setTimeout(r, 25));
      }
    }
    const loopResumed = !wasRunningBeforeLoss || postRestoreRafTicks >= 2;

    // 4. Verify explicit frame draw + pixel readback succeeds cleanly after restore.
    const preDrawGlError = gl.getError();
    this.renderAt(2.5, 0, true);
    const glErrorAfterRestore = preDrawGlError !== gl.NO_ERROR ? preDrawGlError : gl.getError();
    const samplePixelRgba = this.readCenterPixel();
    const renderAfterRestoreOk =
      !contextLostAfterRestore &&
      glErrorAfterRestore === gl.NO_ERROR &&
      samplePixelRgba !== null &&
      samplePixelRgba[3] === 255;

    const orderOk =
      eventOrder.length === 2 &&
      eventOrder[0] === "webglcontextlost" &&
      eventOrder[1] === "webglcontextrestored";

    const ok =
      lostFired &&
      restoredFired &&
      orderOk &&
      contextLostDuringLoss &&
      rafPausedDuringLoss &&
      !contextLostAfterRestore &&
      programsAfterRestore === expectedPrograms &&
      loopResumed &&
      renderAfterRestoreOk;

    let failureReason: string | null = null;
    if (!ok) {
      const issues: string[] = [];
      if (!orderOk) issues.push(`unexpected event order: ${JSON.stringify(eventOrder)}`);
      if (!contextLostDuringLoss) issues.push("context did not report lost during loss phase");
      if (!rafPausedDuringLoss) issues.push("rAF loop did not pause during loss phase");
      if (contextLostAfterRestore) issues.push("context still lost after restore");
      if (programsAfterRestore !== expectedPrograms) {
        issues.push(`recompiled ${programsAfterRestore}/${expectedPrograms} programs`);
      }
      if (!loopResumed) issues.push(`rAF loop did not resume (ticks=${postRestoreRafTicks})`);
      if (!renderAfterRestoreOk) {
        issues.push(`post-restore render failed (glError=${glErrorAfterRestore})`);
      }
      failureReason = issues.join("; ");
    }

    return {
      ok,
      failureReason,
      lostSupported: true,
      wasRunningBeforeLoss,
      lostFired,
      restoredFired,
      eventOrder,
      lostAtMs,
      restoredAtMs,
      contextLostDuringLoss,
      rafPausedDuringLoss,
      contextLostAfterRestore,
      programsAfterRestore,
      expectedPrograms,
      loopResumed,
      postRestoreRafTicks,
      renderAfterRestoreOk,
      glErrorAfterRestore,
      samplePixelRgba,
    };
  }

  capturePngDataUrl(): string {
    if ("toDataURL" in this.canvas) {
      return (this.canvas as HTMLCanvasElement).toDataURL("image/png");
    }
    throw new Error("Synchronous PNG capture requires an HTML canvas");
  }

  private disposePrograms(): void {
    const gl = this.gl;
    if (!gl) return;
    for (const mp of this.programs.values()) {
      gl.deleteProgram(mp.program);
    }
    this.programs.clear();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.stop();
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    this.canvas.removeEventListener("webglcontextlost", this.onContextLostBound);
    this.canvas.removeEventListener("webglcontextrestored", this.onContextRestoredBound);
    this.disposePrograms();
    this.gl = null;
  }
}
