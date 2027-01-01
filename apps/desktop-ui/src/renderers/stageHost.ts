// Unified modular AfterglowStageHost coordinating:
// - Optional WebGL2 GPU shader backdrop (reusing Stage 7 AfterglowWebGL2Engine)
// - DPI-aware 2D HTML5 Canvas effect layer (particles, ribbons, constellations, vinyl, maps)
// - Smoothly transitioning DOM/3D lyric typography layer
// - Notification Flow dismiss/restore lifecycle
// - Strict rAF/GPU lifecycle & idle pause when hidden/inactive

import { AfterglowWebGL2Engine, NEUTRAL_AUDIO_FRAME } from "../shaders/webgl2Engine";
import { CinemaShaderWorker, type ShaderDiagnostic } from "../shaders/cinemaShaderWorker";
import type { AudioFrame, LyricDocument, PersistedState } from "../types";
import { renderCinemaEngine, renderFlowEngine, renderFloatEngine, renderMinimalEngine, renderPulseEngine } from "./engines";
import { renderKineticProScene } from "./kineticPro";
import { parseColorToRgb, TeluguTypography } from "./math";
import { analyzeMusicStructure, beatPulseAt, chooseAutomaticPreset, type SectionAnalysis } from "./musicStructure";
import type { PresentationMode } from "./lyricPresentation";
import { decideMotion } from "./motionDirector";
import { ArtworkBackground } from "./artworkBackground";
import { referenceStyleColors } from "./referencePalette";
import { SceneDomReconciler } from "./sceneDomReconciler";
import { renderMotionSystemScene } from "./motionSystems";
import { NotificationLifecycleState, renderNotificationFlowScene } from "./notificationFlow";
import { drawAmbientParticles, drawFilmGrain } from "./particles";
import { renderPresetScene } from "./presets";
import { renderStyleScene } from "./styles";
import {
  buildRenderLines,
  escapeHtml,
  findActiveLineIndex,
  findActiveMoment,
  type RenderLine,
  type RenderStageData,
  type StyleRenderResult,
} from "./types";

let globalActiveStageLoops = 0;

export function getActiveStageLoopCount(): number {
  return globalActiveStageLoops;
}

export interface StageHostOptions {
  enableWebGL2: boolean;
  transparentBackground?: boolean;
  compact?: boolean;
  fullscreen?: boolean;
  adaptiveDpr?: boolean;
  shaderModeOverride?: number | null;
  /** Keep potentially blocking WebGL2 driver calls out of the UI thread. */
  workerWebGL2?: boolean;
  onDiagnostic?: ShaderDiagnostic;
}

export interface StageFrameInput {
  settings: PersistedState;
  document: LyricDocument;
  positionSecs: number;
  durationSecs: number;
  isPlaying: boolean;
  isSample: boolean;
  sourceLabel: string;
  trackTitle: string;
  trackArtist: string;
  artworkDataUrl: string | null;
  audio: AudioFrame;
  clockSecs?: number;
  presentationMode?: PresentationMode;
  presentationMessage?: string;
  trackKey?: string;
  trackGenre?: string;
}

/** Equivalent to the Swift unsynchronized/unavailable views, outside the timed engines. */
export function resolveSpecialLyricScene(input: StageFrameInput, data: RenderStageData): StyleRenderResult | null {
  if (input.isSample) return null;
  const mode = input.presentationMode;
  if (mode === "unavailable") {
    return {
      html: `<div style="width:86%;text-align:center;color:${data.textColor};padding:20px"><div style="font-size:clamp(16px,3vw,29px);font-weight:600">${escapeHtml(input.presentationMessage ?? "Lyrics unavailable for this track")}</div><div style="margin-top:8px;color:${data.secondaryColor}">${escapeHtml(data.trackTitle)} · ${escapeHtml(data.trackArtist)}</div></div>`,
      transitionKey: "lyrics-unavailable",
      shaderModeId: null,
    };
  }
  if (mode === "plain" || input.document.timing === "plain") {
    const size = Math.max(15, Math.min((data.fullscreen ? 34 : data.compact ? 18 : 24) * data.textScale, data.fullscreen ? 52 : 38));
    const rows = input.document.lines.map(line =>
      `<div style="font-family:${TeluguTypography.fontFamily(data.fontName, line.text)};font-size:${size}px;line-height:${TeluguTypography.lineHeight(line.text)};white-space:pre-wrap;overflow-wrap:anywhere;text-align:center;margin:10px 0;color:${data.textColor}">${escapeHtml(line.text)}</div>`
    ).join("");
    return {
      html: `<div style="width:90%;height:94%;min-height:0;display:flex;flex-direction:column;gap:8px;padding:12px;box-sizing:border-box"><div style="text-align:center;color:${data.accentColor};font-size:12px;font-weight:600">${escapeHtml(input.presentationMessage ?? "Unsynchronized lyrics · No timestamps")}</div><div tabindex="0" aria-label="Unsynchronized lyrics" style="flex:1;min-height:0;overflow-y:auto;pointer-events:${data.transparentBackground ? "none" : "auto"}">${rows}</div></div>`,
      transitionKey: "lyrics-plain",
      shaderModeId: null,
    };
  }
  if (mode === "timed" && data.currentLineIndex === null) {
    return { html: "", transitionKey: "lyrics-before-first-line" };
  }
  return null;
}

export function resolveSceneForSettings(data: RenderStageData, lifecycle?: NotificationLifecycleState, motion?: ReturnType<typeof decideMotion>): StyleRenderResult {
  const exp = data.settings.activeExperience ?? "Engines";
  if (exp === "Kinetic Pro") return renderKineticProScene(data);
  if (exp === "Notification Flow") return renderNotificationFlowScene(data, lifecycle);
  if (data.settings.flowLyricsEnabled) return renderFlowEngine(data, 3);

  switch (data.settings.selectedEngine ?? "Kinetic") {
    case "Motion 30": {
      const decision = motion ?? decideMotion(data);
      return renderMotionSystemScene(decision.system, { ...data, motionDirectorIntensity: decision.intensity });
    }
    case "Presets":
      return renderPresetScene(chooseAutomaticPreset(
        data.meta, data.trackKey ?? data.trackTitle, data.settings.selectedPreset ?? "Word Slam",
        data.settings.autoDirectorEnabled ?? true, data.hasConfidentSections,
      ), data);
    case "Flow":
      return renderFlowEngine(data, 3);
    case "Cinema":
      return renderCinemaEngine(data);
    case "Float":
      return renderFloatEngine(data);
    case "Pulse":
      return renderPulseEngine(data);
    case "Minimal":
      return renderMinimalEngine(data);
    default:
      return renderStyleScene(data.settings.selectedStyle ?? "Ship", data);
  }
}

/** Cinema defaults to the reference-style CPU/artwork backdrop. GPU shader
 * effects are created only for a scene that explicitly requests one or a user
 * shader override. Worker-backed Studio uses the same CPU-first routing. */
export function resolveStageShaderTarget(
  special: StyleRenderResult | null,
  result: StyleRenderResult,
  override: number | null | undefined,
  artworkVisible: boolean,
  cpuFirstCinema: boolean,
): number | null {
  if (special?.shaderModeId === null) return null;
  if (override !== undefined) return override;
  if (result.shaderModeId !== undefined) return result.shaderModeId;
  return cpuFirstCinema || artworkVisible ? null : 0;
}

export class AfterglowStageHost {
  readonly element: HTMLDivElement;
  readonly canvas2d: HTMLCanvasElement;
  readonly domLayer: HTMLDivElement;
  readonly notifLifecycle = new NotificationLifecycleState();
  readonly shaderEngine: AfterglowWebGL2Engine | null = null;
  private shaderCanvas: HTMLCanvasElement | null = null;
  private shaderWorker: CinemaShaderWorker | null = null;
  private firstFrameReported = false;
  private noShaderReported = false;
  private artworkBackground: ArtworkBackground;
  private ctx2d: CanvasRenderingContext2D | null;
  private canvasHasContent = false;
  private lastGrainOnlyTick: number | null = null;
  private resizeObserver: ResizeObserver;
  private opts: StageHostOptions;
  private lastDoc: LyricDocument | null = null;
  private cachedLines: RenderLine[] = [];
  private sectionAnalysis: SectionAnalysis = { lines: [], hasConfidentSections: false, estimatedBeatInterval: 0.55 };
  private recentMotionSystems: string[] = [];
  private lastMotionDecisionKey = "";
  private motionDecision: ReturnType<typeof decideMotion> | undefined;
  private lastTransitionKey = "";
  private lastRenderedHtml = "";
  private readonly sceneDom = new SceneDomReconciler();
  private lastWidth = 960;
  private lastHeight = 540;
  private disposed = false;
  private lastShaderMode: number | null = null;
  private shaderOverride: number | null | undefined = undefined;
  private rafId: number | null = null;
  private retryTimer: number | null = null;
  private consecutiveFrameErrors = 0;
  private loopRunning = false;
  private lastTickMs = 0;
  private internalClock = 0;
  private renderProvider: (() => StageFrameInput) | null = null;
  private lastFrameInput: StageFrameInput | null = null;
  private onVisibilityBound: () => void;
  private pointer: {x:number;y:number}|null = null;
  private pendingPointer: {x:number;y:number}|null = null;
  private pointerDirty = false;
  private onPointerBound: (event:PointerEvent) => void;
  private onPointerExitBound: () => void;
  private dprMediaQuery: MediaQueryList | null = null;
  private onDprChangeBound: () => void;

  constructor(opts: StageHostOptions) {
    this.opts = opts;
    this.shaderOverride = opts.shaderModeOverride;

    opts.onDiagnostic?.("stage-host-elements-start", {});
    this.element = document.createElement("div");
    this.element.className = "ag-stage-host";
    this.element.style.cssText = "position:absolute;inset:0;overflow:hidden;display:grid;place-items:center;pointer-events:none;";
    this.artworkBackground = new ArtworkBackground();
    this.element.appendChild(this.artworkBackground.element);

    if (opts.enableWebGL2 && !opts.transparentBackground && !opts.workerWebGL2) {
      this.shaderCanvas = this.createShaderCanvas();
      this.shaderEngine = new AfterglowWebGL2Engine(this.shaderCanvas, {
        adaptiveDpr: opts.adaptiveDpr ?? true,
        dprCap: window.devicePixelRatio || 1.0,
      });
    }
    // Cinema creates neither a GPU canvas nor a worker until the selected
    // scene explicitly requests a shader or the user chooses Shader.

    this.canvas2d = document.createElement("canvas");
    this.canvas2d.className = "ag-stage-canvas2d";
    this.canvas2d.style.cssText = "position:absolute;inset:0;width:100%;height:100%;display:block;pointer-events:none;visibility:hidden;";
    this.element.appendChild(this.canvas2d);
    opts.onDiagnostic?.("stage-host-2d-context-start", {});
    this.ctx2d = opts.workerWebGL2
      ? this.canvas2d.getContext("2d", { willReadFrequently: true })
      : this.canvas2d.getContext("2d");
    opts.onDiagnostic?.("stage-host-2d-context-ready", { available: this.ctx2d !== null });

    this.domLayer = document.createElement("div");
    this.domLayer.className = "ag-stage-dom";
    this.domLayer.style.cssText = "position:relative;width:100%;height:100%;display:grid;place-items:center;pointer-events:none;transition:opacity 180ms ease;";
    this.element.appendChild(this.domLayer);

    this.domLayer.addEventListener("click", (ev) => {
      const target = ev.target as HTMLElement | null;
      const dismissBtn = target?.closest<HTMLElement>("[data-nf-dismiss]");
      if (dismissBtn) {
        const idx = parseInt(dismissBtn.dataset.nfDismiss ?? "-1", 10);
        if (idx >= 0) this.notifLifecycle.dismiss(idx);
        ev.stopPropagation();
        return;
      }
      if (target?.closest("[data-nf-restore]")) {
        this.notifLifecycle.restoreAll();
        ev.stopPropagation();
      }
    });

    // Observe pointer coordinates without capturing clicks, and never change the
    // native Windows overlay's click-through behavior.
    this.onPointerBound = event => {
      // Pointer devices can deliver multiple events between rendered frames.
      // Store only the latest position; sample geometry once before frame writes.
      this.pendingPointer = { x: event.clientX, y: event.clientY };
      this.pointerDirty = true;
    };
    this.onPointerExitBound = () => {
      this.pendingPointer = null;
      this.pointer = null;
      this.pointerDirty = false;
    };
    if (!opts.transparentBackground) {
      window.addEventListener("pointermove", this.onPointerBound, {passive:true});
      window.addEventListener("pointerleave", this.onPointerExitBound);
      window.addEventListener("blur", this.onPointerExitBound);
    }
    this.resizeObserver = new ResizeObserver(() => this.syncSize());
    this.resizeObserver.observe(this.element);
    this.syncSize();

    this.onVisibilityBound = () => {
      if (document.hidden) {
        this.pauseLoop();
      } else if (this.renderProvider && !this.disposed) {
        this.resumeLoop();
      }
    };
    document.addEventListener("visibilitychange", this.onVisibilityBound);

    this.onDprChangeBound = () => {
      this.watchDpr();
      this.syncSize();
    };
    this.watchDpr();
    opts.onDiagnostic?.("stage-host-ready", {});
  }

  private createShaderCanvas(): HTMLCanvasElement {
    const canvas = document.createElement("canvas");
    canvas.className = "ag-stage-webgl";
    canvas.style.cssText = "position:absolute;inset:0;width:100%;height:100%;display:block;pointer-events:none;transition:opacity 240ms ease;";
    if (this.opts.workerWebGL2) canvas.style.opacity = "0";
    this.element.insertBefore(canvas, this.element.querySelector(".ag-stage-canvas2d"));
    return canvas;
  }

  private resetWorkerShader(): void {
    this.shaderWorker?.dispose();
    this.shaderWorker = null;
    if (this.opts.workerWebGL2) {
      this.shaderCanvas?.remove();
      this.shaderCanvas = null;
    }
  }

  /** Quiesce GPU/context work before a normal native fullscreen close. */
  prepareForClose(): void {
    this.stopLoop();
    this.resetWorkerShader();
  }

  private watchDpr(): void {
    if (this.dprMediaQuery) {
      this.dprMediaQuery.removeEventListener("change", this.onDprChangeBound);
      this.dprMediaQuery = null;
    }
    if (this.disposed || typeof window.matchMedia !== "function") return;
    const dpr = window.devicePixelRatio || 1;
    const mq = window.matchMedia(`(resolution: ${dpr}dppx)`);
    mq.addEventListener("change", this.onDprChangeBound);
    this.dprMediaQuery = mq;
  }

  attachTo(container: HTMLElement): void {
    if (this.element.parentElement !== container) {
      container.prepend(this.element);
    }
    this.syncSize();
  }

  setShaderOverride(modeId: number | null | undefined): void {
    const previous = this.shaderOverride;
    this.shaderOverride = modeId;
    if (this.opts.workerWebGL2 && previous !== modeId) {
      // Off and a return to Auto release an explicitly requested GPU context.
      if (modeId === null || (typeof previous === "number" && modeId === undefined)) {
        this.resetWorkerShader();
      } else if (typeof modeId === "number" && this.shaderWorker?.failed) {
        // Only a changed selection retries a failed GPU, not every UI redraw.
        this.resetWorkerShader();
      }
    }
    if (this.shaderCanvas) {
      this.shaderCanvas.style.opacity = modeId === null || (this.opts.workerWebGL2 && !this.shaderWorker?.hasFrame) ? "0" : "1";
    }
  }

  setRenderProvider(provider: () => StageFrameInput): void {
    this.renderProvider = provider;
  }

  startLoop(): void {
    if (this.disposed) return;
    if (this.loopRunning) {
      if (!document.hidden && this.rafId === null && this.retryTimer === null) this.resumeLoop();
      return;
    }
    this.loopRunning = true;
    this.consecutiveFrameErrors = 0;
    globalActiveStageLoops++;
    this.lastTickMs = performance.now();
    if (!document.hidden) this.scheduleTick();
  }

  private pauseLoop(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    if (this.retryTimer !== null) {
      window.clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
    this.shaderEngine?.stop();
    this.shaderWorker?.pause();
  }

  private resumeLoop(): void {
    if (this.disposed || !this.loopRunning) return;
    this.lastTickMs = performance.now();
    if (this.rafId === null && this.retryTimer === null) this.scheduleTick();
  }

  stopLoop(): void {
    if (this.loopRunning) {
      this.loopRunning = false;
      globalActiveStageLoops = Math.max(0, globalActiveStageLoops - 1);
    }
    this.pauseLoop();
  }

  private scheduleTick(): void {
    if (this.disposed || !this.loopRunning || document.hidden ||
        this.rafId !== null || this.retryTimer !== null) return;
    this.rafId = requestAnimationFrame((now) => {
      this.rafId = null;
      if (this.disposed || !this.loopRunning || document.hidden) return;
      const dtMs = now - this.lastTickMs;
      this.lastTickMs = now;
      this.internalClock += Math.min(0.1, Math.max(0, dtMs * 0.001));
      try {
        if (this.renderProvider) {
          const input = this.renderProvider();
          this.renderFrame({ ...input, clockSecs: input.clockSecs ?? this.internalClock });
        }
        this.consecutiveFrameErrors = 0;
      } catch (error) {
        // A temporary renderer, document or context failure must not kill
        // the rAF chain forever. Keep the last successful scene on screen;
        // persistent faults retry slowly so the controls remain responsive.
        const failure = ++this.consecutiveFrameErrors;
        if (failure === 1) {
          const kind = error instanceof Error ? error.name : "unknown";
          console.warn("Afterglow stage frame interrupted", kind);
          try { this.opts.onDiagnostic?.("stage-frame-error", { kind }); } catch { /* diagnostics are non-critical */ }
        }
        if (failure >= 2 && !this.disposed && this.loopRunning && !document.hidden) {
          this.retryTimer = window.setTimeout(() => {
            this.retryTimer = null;
            this.lastTickMs = performance.now();
            this.scheduleTick();
          }, 250);
          return;
        }
      }
      this.scheduleTick();
    });
  }

  syncSize(explicitW?: number, explicitH?: number): void {
    const dpr = Math.min(2.0, window.devicePixelRatio || 1.0);
    const rect = explicitW === undefined || explicitH === undefined
      ? this.element.getBoundingClientRect() : null;
    const lw = explicitW ?? Math.max(2, Math.floor(rect?.width || this.lastWidth));
    const lh = explicitH ?? Math.max(2, Math.floor(rect?.height || this.lastHeight));
    this.lastWidth = lw;
    this.lastHeight = lh;
    const pw = Math.max(2, Math.floor(lw * dpr));
    const ph = Math.max(2, Math.floor(lh * dpr));
    if (this.canvas2d.width !== pw || this.canvas2d.height !== ph) {
      this.canvas2d.width = pw;
      this.canvas2d.height = ph;
      this.canvasHasContent = false;
      this.lastGrainOnlyTick = null;
      // Assigning canvas width/height clears the 2D buffer; re-render immediately if static.
      if (!this.loopRunning && this.lastFrameInput && !this.disposed) {
        this.renderFrame(this.lastFrameInput);
      }
    }
    if (this.shaderEngine) {
      this.shaderEngine.resizeToDisplay(explicitW, explicitH);
    }
  }

  renderFrame(input: StageFrameInput): StyleRenderResult {
    this.lastFrameInput = input;
    if (this.pointerDirty && this.pendingPointer) {
      this.pointerDirty = false;
      const rect = this.element.getBoundingClientRect();
      const x = this.pendingPointer.x - rect.left, y = this.pendingPointer.y - rect.top;
      this.pointer = rect.width > 0 && rect.height > 0 && x >= 0 && y >= 0 &&
        x <= rect.width && y <= rect.height ? { x, y } : null;
    }
    const { settings, document: doc } = input;
    if (this.lastDoc !== doc) {
      // Commit the document cache only after both computations succeeded.
      const cachedLines = buildRenderLines(doc, Math.max(10, input.durationSecs));
      const analysis = analyzeMusicStructure(doc);
      this.lastDoc = doc;
      this.cachedLines = cachedLines;
      this.sectionAnalysis = analysis;
      this.recentMotionSystems = [];
      this.lastMotionDecisionKey = "";
      this.motionDecision = undefined;
      this.notifLifecycle.restoreAll();
    }

    const isPlain = doc.timing === "plain";
    const lines = this.cachedLines;
    const currentIdx = findActiveLineIndex(lines, input.positionSecs, isPlain);
    const currentLine = currentIdx !== null ? lines[currentIdx] : null;
    const activeMoment = findActiveMoment(lines, currentIdx, input.positionSecs, isPlain);
    const meta = this.sectionAnalysis.lines[currentIdx ?? 0] ?? {
      index: currentIdx ?? 0, section: "Standard", intensity: 0.55, hasExplicitTag: false, wordDensity: 2, isRepeated: false,
    };
    const clock = input.clockSecs ?? this.internalClock;
    const beatPulse = beatPulseAt(input.positionSecs, this.sectionAnalysis.estimatedBeatInterval, input.isPlaying);
    const audio = input.audio ?? NEUTRAL_AUDIO_FRAME;
    const progress = input.durationSecs > 0 ? Math.min(1, Math.max(0, input.positionSecs / input.durationSecs)) : 0;

    const { textColor, accentColor, secondaryColor } = referenceStyleColors(settings);
    const bgColor = "#0b0d10";

    const data: RenderStageData = {
      lines,
      currentLineIndex: currentIdx,
      currentLine,
      activeMoment,
      position: input.positionSecs,
      clock,
      size: { width: this.lastWidth, height: this.lastHeight },
      fontSize: this.opts.compact
        ? Math.max(16, Math.min(this.lastWidth * 0.044, this.lastHeight * 0.145))
        : Math.max(20, this.lastWidth * 0.058),
      textScale: Math.max(0.65, Math.min(1.65, settings.textScale ?? 1.0)),
      fontName: settings.fontName || "SF Pro Rounded",
      textColor,
      accentColor,
      secondaryColor,
      backgroundColor: bgColor,
      isSample: input.isSample,
      isPlain,
      sourceLabel: input.sourceLabel,
      trackTitle: input.trackTitle,
      trackArtist: input.trackArtist,
      trackKey: input.trackKey,
      trackGenre: input.trackGenre,
      pointer: this.pointer,
      artworkDataUrl: input.artworkDataUrl,
      progress,
      isPlaying: input.isPlaying,
      audio,
      beatPulse,
      fullscreen: Boolean(this.opts.fullscreen),
      compact: Boolean(this.opts.compact),
      transparentBackground: Boolean(this.opts.transparentBackground),
      settings,
      meta,
      hasConfidentSections: this.sectionAnalysis.hasConfidentSections,
    };

    const special = resolveSpecialLyricScene(input, data);
    const motionActive = !special && (settings.activeExperience ?? "Engines") === "Engines" &&
      !settings.flowLyricsEnabled && settings.selectedEngine === "Motion 30";
    if (motionActive) {
      // Choose once per line/settings combination; never oscillate on repeated animation frames.
      const key = JSON.stringify([currentIdx, settings.selectedMotionSystem, settings.autoMotionDirector,
        settings.semanticMotionEnabled, settings.activeSequenceName, settings.artDirectionProfile, input.trackGenre]);
      if (key !== this.lastMotionDecisionKey) {
        const previousKey = this.lastMotionDecisionKey;
        const previousIndex = previousKey ? JSON.parse(previousKey)[0] as number | null : null;
        if (previousIndex !== null && currentIdx !== null && currentIdx < previousIndex) this.recentMotionSystems = [];
        this.motionDecision = decideMotion(data, this.recentMotionSystems);
        this.lastMotionDecisionKey = key;
        if (currentIdx !== null && currentIdx !== previousIndex) {
          this.recentMotionSystems = [...this.recentMotionSystems, this.motionDecision.system].slice(-3);
        }
      }
    } else {
      this.lastMotionDecisionKey = "";
      this.motionDecision = undefined;
      this.recentMotionSystems = [];
    }
    const result = special ?? resolveSceneForSettings(data, this.notifLifecycle, this.motionDecision);
    const artworkVisible = this.artworkBackground.update(settings, input.artworkDataUrl, clock, beatPulse,
      this.lastWidth, this.lastHeight, !this.opts.transparentBackground &&
      (Boolean(special) || (settings.activeExperience ?? "Engines") !== "Notification Flow"));
    this.artworkBackground.element.style.opacity = String((settings.activeExperience === "Kinetic Pro" && !special)
      ? Math.min(1, Math.max(0, settings.kineticTypography?.backgroundOpacity ?? 1)) : 1);

    // WebGL2 backdrop coordination. Interactive views use a worker; all shader
    // IDs, automatic routing, manual overrides and uniforms are preserved.
    const workerShaderEnabled = this.opts.workerWebGL2 && this.opts.enableWebGL2 && !this.opts.transparentBackground;
    if ((this.shaderEngine && this.shaderCanvas) || workerShaderEnabled) {
      const targetShader = resolveStageShaderTarget(
        special, result, this.shaderOverride, artworkVisible, Boolean(workerShaderEnabled),
      );
      if (targetShader === null) {
        if (this.shaderCanvas) this.shaderCanvas.style.opacity = "0";
        this.shaderWorker?.pause();
        if (workerShaderEnabled && !this.noShaderReported) {
          this.noShaderReported = true;
          this.opts.onDiagnostic?.("shader-not-requested", {});
        }
      } else {
        if (workerShaderEnabled) this.noShaderReported = false;
        const opacity = result.overlayOpacity !== undefined ? String(Math.max(0.35, result.overlayOpacity)) : "1";
        const uniforms = {
          accent: parseColorToRgb(accentColor),
          secondary: parseColorToRgb(secondaryColor),
          background: parseColorToRgb(bgColor),
          intensity: settings.presetIntensity ?? 1.0,
          complexity: settings.motionComplexity ?? 1.0,
          lineProgress: progress,
        };
        if (workerShaderEnabled) {
          if (!this.shaderCanvas) this.shaderCanvas = this.createShaderCanvas();
          if (!this.shaderWorker) {
            this.shaderWorker = new CinemaShaderWorker(
              this.shaderCanvas, this.opts.adaptiveDpr ?? true, this.opts.onDiagnostic,
            );
          }
          const dpr = window.devicePixelRatio || 1;
          this.shaderWorker.render({
            modeId: targetShader,
            clock,
            width: Math.max(2, Math.round(this.lastWidth * dpr)),
            height: Math.max(2, Math.round(this.lastHeight * dpr)),
            audio,
            uniforms,
          });
          this.shaderCanvas.style.opacity = this.shaderWorker.hasFrame ? opacity : "0";
          this.shaderCanvas.style.mixBlendMode = artworkVisible && this.shaderOverride === undefined ? "screen" : "normal";
        } else if (this.shaderEngine && this.shaderCanvas) {
          this.shaderCanvas.style.opacity = opacity;
          this.shaderCanvas.style.mixBlendMode = artworkVisible && this.shaderOverride === undefined ? "screen" : "normal";
          if (this.lastShaderMode !== targetShader) {
            this.lastShaderMode = targetShader;
            this.shaderEngine.setMode(targetShader);
          }
          this.shaderEngine.setAudioFrame(audio);
          this.shaderEngine.setUniforms(uniforms);
          this.shaderEngine.renderAt(clock, targetShader, false);
        }
      }
    }

    // 2D Canvas layer (DPI-scaled)
    const ctx = this.ctx2d;
    if (ctx) {
      const ambient = Boolean(settings.ambientParticlesEnabled && (settings.selectedEngine ?? "") === "Presets" &&
        (settings.activeExperience ?? "Engines") === "Engines");
      const grain = Boolean(settings.filmGrainEnabled && !this.opts.transparentBackground &&
        !this.artworkBackground.hasReferenceGrain);
      const animated = ambient || Boolean(result.drawCanvas);
      const needsCanvas = animated || grain;
      // Most lyric scenes use only DOM/CSS. Never dirty the large, often
      // software-backed HiDPI canvas or upload a transparent texture for them.
      // Grain alone is deterministic per existing 24 Hz tick, so keep its
      // exact pixels between ticks without changing lyric or visual clocks.
      const grainTick = grain && !animated ? Math.floor(clock * 24) : null;
      const mustDraw = needsCanvas && (animated || !this.canvasHasContent ||
        grainTick !== this.lastGrainOnlyTick);
      if (mustDraw || (!needsCanvas && this.canvasHasContent)) {
        const dpr = this.canvas2d.width / Math.max(1, this.lastWidth);
        ctx.save();
        try {
          ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
          ctx.clearRect(0, 0, this.lastWidth, this.lastHeight);
          if (ambient) {
            drawAmbientParticles(ctx, this.lastWidth, this.lastHeight, clock, accentColor, meta.intensity, beatPulse, 34);
          }
          result.drawCanvas?.(ctx, this.lastWidth, this.lastHeight);
          if (grain) drawFilmGrain(ctx, this.lastWidth, this.lastHeight, clock, 0.035);
        } finally {
          ctx.restore();
        }
      }
      this.canvasHasContent = needsCanvas;
      this.lastGrainOnlyTick = grainTick;
      const visibility = needsCanvas ? "visible" : "hidden";
      if (this.canvas2d.style.visibility !== visibility) this.canvas2d.style.visibility = visibility;
    }

    // Keep the actual visual nodes alive while their timed styles evolve.
    // Only a new scene or structural change replaces the DOM tree.
    if (result.transitionKey !== this.lastTransitionKey || result.html !== this.lastRenderedHtml) {
      this.sceneDom.commit(this.domLayer, result.html, result.transitionKey === this.lastTransitionKey);
      this.lastTransitionKey = result.transitionKey;
      this.lastRenderedHtml = result.html;
    }

    if (!this.firstFrameReported) {
      this.firstFrameReported = true;
      this.opts.onDiagnostic?.("first-frame", {
        canvas2dAvailable: ctx !== null,
        domMarkupLength: result.html.length,
      });
    }
    return result;
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.stopLoop();
    document.removeEventListener("visibilitychange", this.onVisibilityBound);
    if (this.dprMediaQuery) {
      this.dprMediaQuery.removeEventListener("change", this.onDprChangeBound);
      this.dprMediaQuery = null;
    }
    this.resizeObserver.disconnect();
    window.removeEventListener("pointermove",this.onPointerBound);
    window.removeEventListener("pointerleave",this.onPointerExitBound);
    window.removeEventListener("blur",this.onPointerExitBound);
    this.shaderEngine?.dispose();
    this.resetWorkerShader();
    this.element.remove();
  }
}
